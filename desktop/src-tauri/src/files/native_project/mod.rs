//! 从同一份已验证的 V4 写入计划构建全新 AI Canvas 本地工程。
//! 只在隔离暂存目录创建 SQLite，绝不打开既有工程或改写 AI Canvas 的注册表。
mod database;
mod projection;

use super::archive_v4::BuiltV4Package;
use crate::response::{AppError, AppResult};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

fn error(reason: impl std::fmt::Display) -> AppError {
    AppError::archive(format!("AI Canvas 本地工程：{reason}"))
}

fn field<'a>(value: &'a Value, key: &str) -> AppResult<&'a str> {
    value[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| error(format!("缺少 {key}")))
}

fn array<'a>(value: &'a Value, key: &str) -> AppResult<&'a [Value]> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| error(format!("缺少列表 {key}")))
}

fn document(pkg: &BuiltV4Package, name: &str) -> AppResult<Value> {
    let entry = pkg
        .json_entries
        .iter()
        .find(|e| e.path == name)
        .ok_or_else(|| error(format!("缺少 {name}")))?;
    serde_json::from_slice(&entry.bytes).map_err(error)
}

/// 仅在归档和数据库均校验通过后发布，失败或取消则清理本次暂存。
pub(super) struct Pending {
    temp: tempfile::TempDir,
    target: PathBuf,
}

impl Pending {
    pub(super) fn publish(self) -> AppResult<String> {
        if self.target.try_exists().map_err(error)? {
            return Err(error("目标工程已存在，已保留原工程"));
        }
        fs::rename(self.temp.path(), &self.target).map_err(error)?;
        Ok(self.target.join("project.aicproj").to_string_lossy().into_owned())
    }
}

fn attach_editor(
    tx: &rusqlite::Transaction<'_>,
    pkg: &BuiltV4Package,
    ids: &projection::Bindings,
) -> AppResult<()> {
    if !pkg.json_entries.iter().any(|e| e.path == "video-editor.json") {
        return Ok(());
    }
    let editor = document(pkg, "video-editor.json")?;
    for row in array(&editor, "records")? {
        let mut row = row.clone();
        let cid = ids.lookup("canvas", field(&row, "projectId")?)?;
        let nid = field(&row, "nodeId")?.to_owned();
        let id = format!("{cid}::{nid}");
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM canvas_nodes WHERE canvas_id=? AND node_id=?)",
                params![cid, nid],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Err(error("剪辑锚点缺失"));
        }
        row["projectId"] = json!(cid);
        row["id"] = json!(id);
        ids.editor_clips(&mut row)?;
        tx.execute(
            "INSERT INTO video_editor_projects(id,canvas_id,node_id,updated_at,payload_json) VALUES(?,?,?,?,?)",
            params![
                id,
                cid,
                nid,
                row["updatedAt"].as_u64().ok_or_else(|| error("剪辑时间缺失"))?,
                database::row_json(&row)?
            ],
        )
        .map_err(error)?;
    }
    Ok(())
}

/// 仅接收 NovelWriter 自行构造的包，拒绝从第三方归档解包或打开外部数据库。
pub(super) fn prepare(parent: &Path, pkg: &BuiltV4Package, now: u64) -> AppResult<Pending> {
    if parent
        .ancestors()
        .any(|p| p.join("project.aicproj").exists() || p.join(".aicanvas/project.db").exists())
    {
        return Err(error("不能在已有 AI Canvas 工程内嵌套创建新工程"));
    }
    let temp = tempfile::Builder::new()
        .prefix(".nw-stage-")
        .tempdir_in(parent)
        .map_err(error)?;
    let meta = temp.path().join(".aicanvas");
    fs::create_dir(&meta).map_err(error)?;
    let mut project = document(pkg, "project.json")?;
    let mut episodes: Vec<Value> = serde_json::from_value(document(pkg, "episodes.json")?).map_err(error)?;
    let mut canvases: Vec<Value> = serde_json::from_value(document(pkg, "canvases.json")?).map_err(error)?;
    let mut contents = document(pkg, "contents.json")?;
    let title = field(&project, "name")?.trim().to_owned();
    if title.is_empty()
        || title.chars().count() > 256
        || title.chars().any(char::is_control)
        || project["kind"] != "series"
        || project["storageRoots"] != json!([{"id":"shared","role":"shared"}])
    {
        return Err(error("项目名无效或工程结构不受支持"));
    }
    project["name"] = json!(title);
    let ids = projection::Bindings::build(temp.path(), pkg, &project, &episodes, &canvases)?;
    ids.remap(&mut project, &mut episodes, &mut canvases, &mut contents)?;
    let pid = field(&project, "id")?;
    let folder = format!("project-{pid}");
    let mut conn = Connection::open(meta.join("project.db")).map_err(error)?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")
        .map_err(error)?;
    let tx = conn.transaction().map_err(error)?;
    database::populate(&tx, &project, &episodes, &canvases, &contents, &folder, now)?;
    let payload = ids.exchange(pid, &pkg.exchange);
    tx.execute(
        "INSERT INTO exchange_records(record_key,kind,payload_json) VALUES(?,'native-project-exchange',?)",
        params![pid, database::row_json(&payload)?],
    )
    .map_err(error)?;
    attach_editor(&tx, pkg, &ids)?;
    tx.commit().map_err(error)?;
    let check: String = conn
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(error)?;
    if check != "ok"
        || conn
            .prepare("PRAGMA foreign_key_check")
            .map_err(error)?
            .exists([])
            .map_err(error)?
    {
        return Err(error("工程库一致性校验失败"));
    }
    conn.close().map_err(|(_, e)| error(e))?;
    let entry = json!({"format":"ai-canvas-project","schemaVersion":1,"projectId":pid,
        "name":title,"kind":"series","db":".aicanvas/project.db","updatedAt":now});
    let mut file = fs::File::create_new(temp.path().join("project.aicproj")).map_err(error)?;
    file.write_all(entry.to_string().as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(error)?;
    let name = format!("AI-Canvas-{}-{}", now, &Uuid::new_v4().simple().to_string()[..8]);
    Ok(Pending {
        temp,
        target: parent.join(name),
    })
}

/// 在用户重新进入导出页时定位最近的独立工程。仅检查入口和库文件，不连接活跃数据库。
pub(crate) fn latest(parent: &Path) -> Option<String> {
    let plain = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if !plain(parent) || !plain(parent.parent()?) {
        return None;
    }
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (date, nonce) = name.strip_prefix("AI-Canvas-")?.split_once('-')?;
            if nonce.len() != 8 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) || !e.file_type().ok()?.is_dir() {
                return None;
            }
            let entry = e.path().join("project.aicproj");
            let meta = e.path().join(".aicanvas");
            if !plain(&meta)
                || !fs::symlink_metadata(&entry).ok()?.is_file()
                || !fs::symlink_metadata(meta.join("project.db")).ok()?.is_file()
            {
                return None;
            }
            Some((date.parse::<u64>().ok()?, entry))
        })
        .max()
        .map(|(_, p)| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuse_overwrite_and_skip_incomplete_projects() {
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join("AI-Canvas-100-0123abcd");
        fs::create_dir_all(folder.join(".aicanvas")).unwrap();
        let entry = folder.join("project.aicproj");
        fs::write(&entry, "user data").unwrap();
        assert!(latest(parent.path()).is_none());
        fs::write(folder.join(".aicanvas/project.db"), "existing").unwrap();
        let temp = tempfile::tempdir_in(parent.path()).unwrap();
        let stage = temp.path().to_owned();
        assert!(Pending { temp, target: folder }.publish().is_err());
        assert!(!stage.exists());
        assert_eq!(fs::read_to_string(&entry).unwrap(), "user data");
        assert_eq!(latest(parent.path()).unwrap(), entry.to_string_lossy());
    }
}
