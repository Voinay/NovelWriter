//! 把已重映射的 V4 剧集快照写入全新 AI Canvas SQLite v1 工程。
//! 只在外层的暂存库事务中建表和插入。任何异常均由调用方放弃整次事务。

use crate::response::{AppError, AppResult};
use rusqlite::{params, Transaction};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn sql_error(e: rusqlite::Error) -> AppError {
    AppError::archive(format!("AI Canvas 工程库写入失败（{:?}）", e.sqlite_error_code()))
}

fn field<'a>(row: &'a Value, key: &str) -> AppResult<&'a str> {
    row[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| AppError::archive(format!("工程缺少有效字段 {key}")))
}

fn list<'a>(row: &'a Value, key: &str) -> AppResult<&'a [Value]> {
    row[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| AppError::archive(format!("工程缺少列表 {key}")))
}

pub(super) fn row_json(value: &Value) -> AppResult<String> {
    // 保持与 AI Canvas 的 MAX_ROW_PAYLOAD_BYTES 一致，避免能读却无法再次保存的行。
    let data = value.to_string();
    if data.len() > 32 * 1024 * 1024 {
        return Err(AppError::archive("AI Canvas 工程库单行数据超过 32 MiB"));
    }
    Ok(data)
}

fn optional_json(value: &Value) -> AppResult<Option<String>> {
    (!value.is_null()).then(|| row_json(value)).transpose()
}

/// 将一份已重映射项目写入空库，保留原画布渲染顺序和分集绑定。
pub(super) fn populate(
    tx: &Transaction<'_>,
    project: &Value,
    episodes: &[Value],
    canvases: &[Value],
    contents: &Value,
    folder: &str,
    now: u64,
) -> AppResult<()> {
    let pid = field(project, "id")?;
    let root = field(project, "storageRootRef")?;
    let bindings = json!([{
        "rootRef": root, "folderName": folder, "sourceRecordIds": [], "source": "project-managed"
    }]);
    let first = canvases.first().and_then(|c| c["id"].as_str());
    let last = project["lastOpenedCanvasId"].as_str().or(first);
    if last.is_some_and(|id| !canvases.iter().any(|c| c["id"] == id)) {
        return Err(AppError::archive("直开工程的默认画布不存在"));
    }

    tx.execute_batch(include_str!("schema.sql")).map_err(sql_error)?;
    tx.execute(
        "INSERT INTO meta(key,value) VALUES ('schema_version','1'),('project_id',?1),
        ('change_revision','0'),('epoch','1'),('app_version',?2)",
        params![pid, concat!("NovelWriter/", env!("CARGO_PKG_VERSION"))],
    )
    .map_err(sql_error)?;
    tx.execute(
        "INSERT INTO project_root(id,name,kind,created_at,updated_at,epoch,data_folder,
            storage_root_ref,storage_bindings_json,default_settings_json,last_opened_canvas_id)
         VALUES (?1,?2,?3,?4,?4,1,?5,?6,?7,?8,?9)",
        params![
            pid,
            field(project, "name")?,
            field(project, "kind")?,
            now,
            folder,
            root,
            bindings.to_string(),
            optional_json(&project["defaultSettings"])?,
            last
        ],
    )
    .map_err(sql_error)?;
    let data = &contents["project"]["data"];
    if !data.is_object() {
        return Err(AppError::archive("直开工程缺少项目正文"));
    }
    tx.execute(
        "INSERT INTO project_content(project_id,original_work_json,script,story_graph_json,
            drama_assets_json,standalone_creative_json) VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            pid,
            optional_json(&data["originalWork"])?,
            data["script"].as_str(),
            optional_json(&data["storyGraph"])?,
            optional_json(&data["dramaAssets"])?,
            optional_json(&data["standaloneCreative"])?
        ],
    )
    .map_err(sql_error)?;

    let mut by_episode = HashMap::new();
    for entry in list(contents, "episodes")? {
        let id = field(entry, "episodeId")?;
        if !entry["data"].is_object() || by_episode.insert(id, &entry["data"]).is_some() {
            return Err(AppError::archive("直开工程分集正文重复或无效"));
        }
    }
    let mut by_canvas = HashMap::new();
    for episode in episodes {
        let eid = field(episode, "id")?;
        let cid = field(episode, "canvasId")?;
        let body = by_episode
            .remove(eid)
            .ok_or_else(|| AppError::archive("直开工程分集正文缺失"))?;
        if by_canvas.insert(cid, eid).is_some() {
            return Err(AppError::archive("多个分集引用同一画布"));
        }
        let rank = episode["orderRank"]
            .as_i64()
            .ok_or_else(|| AppError::archive("分集排序缺失"))?;
        tx.execute(
            "INSERT INTO episodes(id,project_id,canvas_id,name,order_rank,display_no,
             created_at,updated_at,epoch,revision,settings_policy_json,creation_profile_json,
             team_profile_override_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?7,1,0,?8,?9,?10)",
            params![
                eid,
                pid,
                cid,
                field(episode, "name")?,
                rank,
                episode["displayNo"].as_i64(),
                now,
                optional_json(&episode["settingsPolicy"])?,
                optional_json(&episode["creationProfile"])?,
                optional_json(&episode["teamProfileOverride"])?
            ],
        )
        .map_err(sql_error)?;
        tx.execute(
            "INSERT INTO episode_contents(episode_id,outline,script,script_file_json,
                creative_json,asset_roster_json,storage_root_ref) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                eid,
                body["outline"].as_str(),
                body["script"].as_str(),
                optional_json(&body["scriptFile"])?,
                optional_json(&body["creative"])?,
                optional_json(&body["assetRoster"])?,
                root
            ],
        )
        .map_err(sql_error)?;
    }
    for canvas in canvases {
        crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        let cid = field(canvas, "id")?;
        let eid = field(canvas, "episodeId")?;
        if by_canvas.remove(cid) != Some(eid) {
            return Err(AppError::archive("分集与画布的双向绑定不一致"));
        }
        insert_canvas(tx, canvas, pid, root, now)?;
    }
    if !by_canvas.is_empty() || !by_episode.is_empty() {
        return Err(AppError::archive("工程缺少分集或画布"));
    }
    Ok(())
}

fn ordered_ids(items: &[Value]) -> AppResult<Vec<&str>> {
    items
        .iter()
        .map(|item| {
            let id = field(item, "id")?;
            if id.len() > 256 {
                return Err(AppError::archive("画布对象标识过长"));
            }
            Ok(id)
        })
        .collect()
}

fn insert_canvas(tx: &Transaction<'_>, canvas: &Value, pid: &str, root: &str, now: u64) -> AppResult<()> {
    let id = field(canvas, "id")?;
    let nodes = list(canvas, "nodes")?;
    let edges = list(canvas, "edges")?;
    let groups = list(canvas, "groups")?;
    let node_ids = ordered_ids(nodes)?;
    let edge_ids = ordered_ids(edges)?;
    let group_ids = ordered_ids(groups)?;
    let known: HashSet<_> = node_ids.iter().copied().collect();
    for group in groups {
        for member in list(group, "nodeIds")? {
            if !member.as_str().is_some_and(|node| known.contains(node)) {
                return Err(AppError::archive("画布分组引用了不存在的节点"));
            }
        }
    }
    for edge in edges {
        if !known.contains(field(edge, "source")?) || !known.contains(field(edge, "target")?) {
            return Err(AppError::archive("画布连线引用了不存在的节点"));
        }
    }
    tx.execute(
        "INSERT INTO canvases(id,project_id,episode_id,storage_root_ref,epoch,revision,
         revision_scope,node_order_json,edge_order_json,group_order_json)
         VALUES (?1,?2,?3,?4,1,0,?5,?6,?7,?8)",
        params![
            id,
            pid,
            field(canvas, "episodeId")?,
            root,
            field(canvas, "revisionScope")?,
            json!(node_ids).to_string(),
            json!(edge_ids).to_string(),
            json!(group_ids).to_string()
        ],
    )
    .map_err(sql_error)?;
    let mut add_node = tx
        .prepare("INSERT INTO canvas_nodes(canvas_id,node_id,payload_json,updated_at) VALUES (?,?,?,?)")
        .map_err(sql_error)?;
    for (row, key) in nodes.iter().zip(node_ids) {
        add_node
            .execute(params![id, key, row_json(row)?, now])
            .map_err(sql_error)?;
    }
    for (sql, items, ids) in [
        (
            "INSERT INTO canvas_edges(canvas_id,edge_id,payload_json) VALUES (?,?,?)",
            edges,
            edge_ids,
        ),
        (
            "INSERT INTO canvas_groups(canvas_id,group_id,payload_json) VALUES (?,?,?)",
            groups,
            group_ids,
        ),
    ] {
        let mut insert = tx.prepare(sql).map_err(sql_error)?;
        for (row, key) in items.iter().zip(ids) {
            insert
                .execute(params![id, key, row_json(row)?])
                .map_err(sql_error)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn write(tx: &Transaction<'_>, edge_target: &str) -> AppResult<()> {
        let project = json!({
            "id":"p", "name":"测试", "kind":"series", "storageRootRef":"r",
            "defaultSettings":{"modelAutoRouting":true}
        });
        let ep = json!({"id":"e","name":"开场","canvasId":"c","settingsPolicy":{},"orderRank":0});
        let canvas = json!({
            "id":"c","episodeId":"e","revisionScope":"project",
            "nodes":[{"id":"z"},{"id":"a"}],
            "edges":[{"id":"line","source":"z","target":edge_target}],
            "groups":[{"id":"z","nodeIds":["a"]}]
        });
        let contents = json!({
            "project":{"data":{"script":"原作"}},
            "episodes":[{"episodeId":"e","data":{"script":"试读","storageRootRef":"shared"}}]
        });
        populate(tx, &project, &[ep], &[canvas], &contents, "project-p", 1)
    }

    #[test]
    fn fresh_database_preserves_order_and_rejects_reinitialization() {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        write(&tx, "a").unwrap();
        tx.commit().unwrap();
        assert!(write(&db.transaction().unwrap(), "a").is_err());
        let read = |sql| db.query_row(sql, [], |row| row.get::<_, String>(0)).unwrap();
        assert_eq!(read("SELECT node_order_json FROM canvases"), r#"["z","a"]"#);
        assert_eq!(read("SELECT storage_root_ref FROM episode_contents"), "r");
        assert_eq!(read("SELECT script FROM episode_contents"), "试读");
        assert_eq!(read("SELECT last_opened_canvas_id FROM project_root"), "c");
        assert_eq!(read("PRAGMA integrity_check"), "ok");
    }

    #[test]
    fn broken_canvas_rolls_back_schema_with_its_transaction() {
        let mut db = Connection::open_in_memory().unwrap();
        assert!(write(&db.transaction().unwrap(), "missing").is_err());
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM sqlite_schema", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
