//! 项目域导出锁和最后一次成功发布的 AI Canvas v4 交换记录。

use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tar::Archive;
use super::super::archive_v4::history;
use crate::response::{AppError, AppResult};

const JOURNAL: &str = "ai_canvas_export_v4.json";
const PENDING_JOURNAL: &str = "ai_canvas_export_v4.pending.json";
const PENDING_SYNC: &str = "ai_canvas_export_v4.sync.pending.json";
const MANUAL_DIGEST: &str = "ai_canvas_export_v4.last_manual.sha256.json";
const MAX_BUNDLE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

fn io_error(error: io::Error) -> AppError {
    AppError::io(error.to_string())
}

fn is_regular_file(path: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(AppError::archive("AI Canvas 导出记录须为普通文件")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(error)),
    }
}

fn child_directory(parent: &Path, name: &str) -> AppResult<PathBuf> {
    let path = parent.join(name);
    match fs::create_dir(&path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(io_error(error)),
    }
    if fs::canonicalize(&path).map_err(io_error)? != path
        || !fs::symlink_metadata(&path).map_err(io_error)?.is_dir()
    {
        return Err(AppError::archive("AI Canvas 导出目录不属于当前项目"));
    }
    Ok(path)
}

fn read_json<T: serde::de::DeserializeOwned>(reader: impl Read, max: u64) -> AppResult<T> {
    let mut bytes = Vec::new();
    reader.take(max + 1).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() as u64 > max {
        return Err(AppError::archive("AI Canvas 导出记录超过大小限制"));
    }
    serde_json::from_slice(&bytes).map_err(|_| AppError::archive("AI Canvas 导出记录损坏"))
}

fn archive_error() -> AppError {
    AppError::archive("无法验证已发布的 AI Canvas v4 归档，请检查上一份导出包")
}

/// 只读取清单和交换记录，保留 v2 Python 导出的明确识别边界。
fn read_published(path: &Path, saved: Option<&Value>) -> AppResult<Option<(Value, String)>> {
    if !is_regular_file(path)? {
        return Ok(None);
    }
    let source = File::open(path).map_err(io_error)?.take(MAX_BUNDLE_BYTES);
    // 桌面发送端将六个 JSON 条目放在素材之前；限制解压预算，不读取素材。
    let decoder = GzDecoder::new(source).take(MAX_BUNDLE_BYTES + MAX_MANIFEST_BYTES);
    let mut archive = Archive::new(decoder);
    let mut entries = archive.entries().map_err(|_| archive_error())?.raw(true);
    let manifest_entry = entries.next().ok_or_else(archive_error)?.map_err(|_| archive_error())?;
    if !manifest_entry.header().entry_type().is_file() || manifest_entry.path_bytes().as_ref() != b"manifest.json" {
        return Err(archive_error());
    }
    let manifest: Value = read_json(manifest_entry, MAX_MANIFEST_BYTES)?;
    match manifest["formatVersion"].as_u64() {
        Some(2) => return Ok(None),
        Some(4) => (),
        _ => return Err(archive_error()),
    }
    let expected = manifest["entries"].as_array().ok_or_else(archive_error)?;
    let mut exchange_entries = expected.iter().filter(|entry| entry["path"] == "exchange.json");
    let expected_exchange = exchange_entries.next().ok_or_else(archive_error)?;
    if exchange_entries.next().is_some() {
        return Err(archive_error());
    }
    let size = expected_exchange["bytes"].as_u64().filter(|size| *size <= MAX_BUNDLE_BYTES)
        .ok_or_else(archive_error)?;
    let digest = expected_exchange["sha256"].as_str().ok_or_else(archive_error)?;
    // 自己已持久化的原记录可作为同一次发布的依据，不再解压大型画布正文。
    if saved.is_some_and(|exchange| manifest["packageId"] == exchange["packageId"]
        && history::validate(exchange).is_ok_and(|head| manifest["projectId"] == head["snapshot"]["rootProjectId"]))
    {
        return Ok(None);
    }
    for entry in entries.take(5) {
        let mut entry = entry.map_err(|_| archive_error())?;
        if !entry.header().entry_type().is_file() {
            return Err(archive_error());
        }
        if entry.path_bytes().as_ref() != b"exchange.json" {
            continue;
        }
        if entry.size() != size {
            return Err(archive_error());
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|_| archive_error())?;
        if bytes.len() as u64 != size || format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err(archive_error());
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| archive_error())?;
        let head = history::validate(&value)?;
        if manifest["packageId"] != value["packageId"]
            || manifest["projectId"] != head["snapshot"]["rootProjectId"]
        {
            return Err(archive_error());
        }
        return Ok(Some((value, digest.to_owned())));
    }
    Err(archive_error())
}

fn contains_head(bundle: &Value, head: &Value) -> bool {
    ["revisions", "ancestors"].into_iter().any(|key| bundle[key].as_array().is_some_and(|entries| {
        entries.iter().any(|entry| entry["canonicalVersion"] == head["canonicalVersion"]
            && entry["revisionId"] == head["revisionId"])
    }))
}

fn matches_pending(path: &Path, published: &Value) -> AppResult<bool> {
    if !is_regular_file(path)? {
        return Ok(false);
    }
    Ok(read_json::<Value>(File::open(path).map_err(io_error)?, MAX_BUNDLE_BYTES)? == *published)
}

fn reconcile(saved: Option<Value>, published: Option<Value>, slug: &str, pending: &Path, known_manual: bool) -> AppResult<Option<Value>> {
    match (saved, published) {
        (Some(saved), Some(published)) => {
            let old_head = history::validate(&saved)?;
            let head = history::validate(&published)?;
            if saved["lineageId"] != published["lineageId"]
                || old_head["snapshot"]["rootProjectId"] != head["snapshot"]["rootProjectId"]
            {
                return Err(archive_error());
            }
            if contains_head(&saved, &published["head"]) {
                return Ok(Some(saved));
            }
            // 只恢复本机确实暂存且发布的后继包，避免把画布端的编辑当作作者侧基线。
            if head["parents"].as_array().is_some_and(|parents| parents.len() == 1 && parents[0] == saved["head"])
                && contains_head(&published, &saved["head"])
                && matches_pending(pending, &published)?
            {
                return Ok(Some(published));
            }
            if known_manual {
                return Ok(Some(saved));
            }
            Err(archive_error())
        }
        (None, Some(published)) => {
            let head = history::validate(&published)?;
            let same_old_project = head["snapshot"]["rootProjectId"] == format!("series-{slug}")
                && published["lineageId"] == format!("lineage-{slug}");
            if same_old_project || matches_pending(pending, &published)? {
                return Ok(Some(published));
            }
            Err(archive_error())
        }
        (saved, None) => Ok(saved),
    }
}

struct PendingFile(PathBuf);

impl PendingFile {
    fn open(final_path: &Path) -> AppResult<(Self, File)> {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|error| AppError::io(error.to_string()))?;
        let path = final_path.with_extension(format!("{}-{}.publishing", std::process::id(), stamp.as_nanos()));
        let file = OpenOptions::new().write(true).create_new(true).open(&path).map_err(io_error)?;
        Ok((Self(path), file))
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Serialize, Deserialize)]
struct PendingSync {
    request_id: String,
    sha256: String,
    exchange: Value,
}

fn stage_json(path: &Path, value: &impl Serialize) -> AppResult<PendingFile> {
    let (pending, mut file) = PendingFile::open(path)?;
    serde_json::to_writer(&mut file, value).map_err(|error| AppError::archive(error.to_string()))?;
    file.flush().map_err(io_error)?;
    if file.metadata().map_err(io_error)?.len() > MAX_BUNDLE_BYTES {
        return Err(AppError::archive("AI Canvas 导出记录超过大小限制"));
    }
    file.sync_all().map_err(io_error)?;
    Ok(pending)
}

pub(super) struct Publication {
    _lock: File,
    journal: PathBuf,
    pending_journal: PathBuf,
    pending_sync: PathBuf,
    remember_manual: Option<(PathBuf, String)>,
    pub export_path: PathBuf,
    pub project_id: String,
    pub lineage_id: String,
    pub content_time: Option<u64>,
    pub previous: Option<Value>,
}

impl Publication {
    pub(super) fn open(project: &Path, slug: &str, data_dir: Option<&Path>) -> AppResult<Self> {
        Self::open_checked(project, slug, data_dir, false)
    }

    pub(super) fn open_for_sync(project: &Path, slug: &str, data_dir: &Path) -> AppResult<Self> {
        Self::open_checked(project, slug, Some(data_dir), true)
    }

    fn open_checked(project: &Path, slug: &str, data_dir: Option<&Path>, track_manual: bool) -> AppResult<Self> {
        let projects = fs::canonicalize(project.parent().ok_or_else(archive_error)?).map_err(io_error)?;
        let project = fs::canonicalize(project).map_err(io_error)?;
        if project != projects.join(slug) {
            return Err(AppError::archive("无法确认 AI Canvas 导出的项目目录"));
        }
        let state = child_directory(&project, "state")?;
        let export_dir = child_directory(&child_directory(&project, "exports")?, "ai_canvas")?;
        let lock_path = state.join("ai_canvas_export_v4.lock");
        is_regular_file(&lock_path)?;
        let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path).map_err(io_error)?;
        lock.lock().map_err(io_error)?;

        let mut identity = Sha256::new();
        identity.update(project.as_os_str().as_encoded_bytes());
        identity.update(RandomState::new().build_hasher().finish().to_be_bytes());
        identity.update(RandomState::new().build_hasher().finish().to_be_bytes());
        let identity = format!("{:x}", identity.finalize());
        let fresh_project_id = format!("series-{identity}");
        let fresh_lineage_id = format!("lineage-{identity}");
        let journal = state.join(JOURNAL);
        let pending_journal = state.join(PENDING_JOURNAL);
        let pending_sync = state.join(PENDING_SYNC);
        let export_path = export_dir.join(format!("{slug}.aicanvas"));
        let saved = if is_regular_file(&journal)? {
            let value = read_json(File::open(&journal).map_err(io_error)?, MAX_BUNDLE_BYTES)?;
            history::validate(&value)?;
            Some(value)
        } else {
            None
        };
        let manual_digest = state.join(MANUAL_DIGEST);
        let published = read_published(&export_path, saved.as_ref().filter(|_| !track_manual))?;
        let known_manual = if let Some((_, digest)) = &published {
            is_regular_file(&manual_digest)?
                && read_json::<String>(File::open(&manual_digest).map_err(io_error)?, 128)? == *digest
        } else { false };
        let (published, remember_manual) = match published {
            Some((value, digest)) => (Some(value), (track_manual && !known_manual).then_some((manual_digest, digest))),
            None => (None, None),
        };
        let mut previous = reconcile(saved, published, slug, &pending_journal, known_manual)?;
        if let Some(data_dir) = data_dir.filter(|_| previous.is_some()) {
            if is_regular_file(&pending_sync)? {
                let candidate: PendingSync = read_json(File::open(&pending_sync).map_err(io_error)?, MAX_BUNDLE_BYTES)?;
                let head = history::validate(&candidate.exchange)?;
                let extends_latest = previous.as_ref().is_some_and(|latest| {
                    candidate.exchange["lineageId"] == latest["lineageId"]
                        && head["parents"].as_array().is_some_and(|parents| parents.len() == 1 && parents[0] == latest["head"])
                });
                let lineage = candidate.exchange["lineageId"].as_str().ok_or_else(archive_error)?;
                if extends_latest && super::sync_delivery::has_request(data_dir, &candidate.request_id, lineage, &candidate.sha256)? {
                    let recovered = stage_json(&journal, &candidate.exchange)?;
                    fs::rename(&recovered.0, &journal).map_err(io_error)?;
                    previous = Some(candidate.exchange);
                }
                let _ = fs::remove_file(&pending_sync);
            }
        }
        let head = previous.as_ref().map(history::validate).transpose()?;
        let snapshot = head.map(|value| &value["snapshot"]);
        let project_id = snapshot.and_then(|value| value["rootProjectId"].as_str())
            .map(str::to_owned).unwrap_or(fresh_project_id);
        let lineage_id = snapshot.and_then(|value| value["lineageId"].as_str())
            .map(str::to_owned).unwrap_or(fresh_lineage_id);
        let content_time = snapshot.and_then(|value| value["entities"].as_array())
            .and_then(|entities| entities.iter().find(|entity| entity["kind"] == "project" && entity["id"] == project_id))
            .and_then(|entity| entity.pointer("/data/content/originalWork/addedAt"))
            .and_then(Value::as_u64);
        Ok(Self { _lock: lock, journal, pending_journal, pending_sync, remember_manual, export_path, project_id, lineage_id, content_time, previous })
    }

    pub(super) fn publish(
        &self,
        exchange: &Value,
        build_archive: impl FnOnce(File) -> AppResult<()>,
    ) -> AppResult<()> {
        let (archive, file) = PendingFile::open(&self.export_path)?;
        build_archive(file)?;
        let journal = stage_json(&self.journal, exchange)?;
        is_regular_file(&self.pending_journal)?;
        // 留下候选记录以跨进程恢复，只有与实存的已发布归档相同才可接续。
        fs::rename(&journal.0, &self.pending_journal).map_err(io_error)?;
        fs::rename(&archive.0, &self.export_path).map_err(io_error)?;
        fs::rename(&self.pending_journal, &self.journal).map_err(|error| {
            AppError::io(format!("项目包已发布，版本记录保存失败；请保留该包并重试导出：{error}"))
        })
    }

    pub(super) fn publish_sync(&self, request_id: &str, sha256: &str, exchange: &Value, publish: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
        // 记录已经验证的本地手动包，直到它被替换。正常历史裁剪不能阻塞新的发送。
        if let Some((path, digest)) = &self.remember_manual {
            let staged = stage_json(path, digest)?;
            fs::rename(&staged.0, path).map_err(io_error)?;
        }
        let journal = stage_json(&self.journal, exchange)?;
        let recovery = stage_json(&self.pending_sync, &PendingSync {
            request_id: request_id.to_string(),
            sha256: sha256.to_string(),
            exchange: exchange.clone(),
        })?;
        is_regular_file(&self.pending_sync)?;
        fs::rename(&recovery.0, &self.pending_sync).map_err(io_error)?;
        if let Err(error) = publish() {
            let _ = fs::remove_file(&self.pending_sync);
            return Err(error);
        }
        // 请求已可见；若版本记录暂时无法替换，下次打开项目时凭实际请求恢复。
        if fs::rename(&journal.0, &self.journal).is_ok() {
            let _ = fs::remove_file(&self.pending_sync);
        }
        Ok(())
    }
}
