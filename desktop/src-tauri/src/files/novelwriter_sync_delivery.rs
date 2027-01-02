//! 通过当前用户的数据目录递交原生 AI Canvas 归档，只有完整请求才对接收端可见。

use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{load_ai_canvas_material, project_v4_bundle, publication::Publication, write_v4_bundle};
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{resolve_project_dir, validate_project_slug};

#[path = "novelwriter_sync_path.rs"]
mod security;

const MAX_ARCHIVE_BYTES: u64 = 22_011_707_392;
const MAX_BINDINGS_BYTES: u64 = 128 * 1024;
const MAX_MESSAGE_BYTES: u64 = 4 * 1024;

/// AI Canvas 已确认的同一作品关联。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyncTarget {
    lineage_id: String,
    project_id: String,
    project_name: String,
}

/// 已交付请求的可轮询编号。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTicket {
    request_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    request_id: String,
    lineage_id: String,
    project_id: String,
    sha256: String,
    bytes: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    NeedsReview,
    Applied,
    NoChanges,
    Rejected,
    Cancelled,
}

/// AI Canvas 写回的有限状态和提示。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyncReceipt {
    request_id: String,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

fn mailbox_error() -> AppError {
    AppError::archive("AI Canvas 本机同步目录不可用或内容无效")
}

fn request_id_is_valid(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_identity(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.as_bytes()[0].is_ascii_alphanumeric()
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

struct Directory {
    path: PathBuf,
    _pins: Vec<File>,
    _parent: Option<Arc<Directory>>,
}

fn child_dir(parent: &Arc<Directory>, name: &str, create: bool) -> AppResult<Option<Arc<Directory>>> {
    let path = parent.path.join(name);
    if create {
        match private_dir(&path) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err(mailbox_error()),
        }
    }
    match security::hold(&path, true, true) {
        Ok(pin) if fs::canonicalize(&path).is_ok_and(|real| real == path) => {
            Ok(Some(Arc::new(Directory { path, _pins: vec![pin], _parent: Some(parent.clone()) })))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(mailbox_error()),
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::create_dir(path)
}

fn mailbox(data_dir: &Path) -> AppResult<Option<Arc<Directory>>> {
    if !data_dir.is_absolute() {
        return Err(mailbox_error());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(data_dir.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
            return Err(mailbox_error());
        }
    }
    let ancestors: Vec<_> = data_dir.ancestors().filter(|path| path.is_absolute()).collect();
    let mut pins = Vec::with_capacity(ancestors.len());
    for path in ancestors.into_iter().rev() {
        match security::hold(path, true, false) {
            Ok(pin) => pins.push(pin),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(mailbox_error()),
        }
    }
    let data = match fs::canonicalize(data_dir) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(mailbox_error()),
    };
    let data = Arc::new(Directory { path: data, _pins: pins, _parent: None });
    child_dir(&data, "AI Canvas NovelWriter", false)
}

fn new_file(path: &Path) -> AppResult<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|_| mailbox_error())?;
    security::verify(&file, false, true).map_err(|_| mailbox_error())?;
    Ok(file)
}

fn read_json<T: serde::de::DeserializeOwned>(parent: &Path, name: &str, limit: u64) -> AppResult<Option<T>> {
    let path = parent.join(name);
    let file = match security::hold(&path, false, true) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(mailbox_error()),
    };
    if file.metadata().map_err(|_| mailbox_error())?.len() > limit {
        return Err(mailbox_error());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|_| mailbox_error())?;
    if bytes.len() as u64 > limit {
        return Err(mailbox_error());
    }
    serde_json::from_slice(&bytes).map(Some).map_err(|_| mailbox_error())
}

fn find_target(mailbox: &Path, lineage_id: &str) -> AppResult<Option<SyncTarget>> {
    let rows: Option<Vec<SyncTarget>> = read_json(mailbox, "bindings.json", MAX_BINDINGS_BYTES)?;
    let mut matches = rows.into_iter().flatten().filter(|row| row.lineage_id == lineage_id);
    let Some(target) = matches.next() else { return Ok(None) };
    if matches.next().is_some() {
        return Ok(None);
    }
    if !valid_identity(&target.project_id) || !valid_identity(&target.lineage_id)
        || target.project_name.trim().is_empty() || target.project_name.len() > 512 {
        return Err(mailbox_error());
    }
    Ok(Some(target))
}

fn request_dir(data_dir: &Path, request_id: &str) -> AppResult<Option<Arc<Directory>>> {
    if !request_id_is_valid(request_id) {
        return Err(AppError::invalid("AI Canvas 同步请求编号无效"));
    }
    let Some(root) = mailbox(data_dir)? else { return Ok(None) };
    let Some(deliveries) = child_dir(&root, "deliveries", false)? else { return Ok(None) };
    child_dir(&deliveries, request_id, false)
}

pub(super) fn has_request(data_dir: &Path, request_id: &str, lineage_id: &str, sha256: &str) -> AppResult<bool> {
    let Some(dir) = request_dir(data_dir, request_id)? else { return Ok(false) };
    let request: Option<Request> = read_json(&dir.path, "request.json", MAX_MESSAGE_BYTES)?;
    Ok(request.is_some_and(|request| request.request_id == request_id
        && request.lineage_id == lineage_id && request.sha256 == sha256
        && valid_identity(&request.project_id) && (1..=MAX_ARCHIVE_BYTES).contains(&request.bytes)))
}

/// 读取当前作品唯一对应的本机关联，不需要 AI Canvas 正在运行。
pub fn target(workspace: &Path, data_dir: &Path, slug: &str) -> AppResult<Option<SyncTarget>> {
    let Some(root) = mailbox(data_dir)? else { return Ok(None) };
    let slug = validate_project_slug(slug)?;
    let project = resolve_project_dir(workspace, &slug, true)?;
    let publication = Publication::open(&project, &slug, Some(data_dir))?;
    find_target(&root.path, &publication.lineage_id)
}

struct Delivery {
    path: PathBuf,
    request_id: String,
    published: bool,
    directory: Option<Arc<Directory>>,
}

impl Delivery {
    fn new(parent: &Arc<Directory>) -> AppResult<Self> {
        let mut hash = Sha256::new();
        for _ in 0..4 {
            hash.update(RandomState::new().build_hasher().finish().to_be_bytes());
        }
        let request_id = format!("{:x}", hash.finalize());
        let path = parent.path.join(&request_id);
        private_dir(&path).map_err(|_| mailbox_error())?;
        let mut delivery = Self { path, request_id, published: false, directory: None };
        delivery.directory = Some(child_dir(parent, &delivery.request_id, false)?.ok_or_else(mailbox_error)?);
        Ok(delivery)
    }

    fn publish(&mut self, request: &Request) -> AppResult<()> {
        let temp = self.path.join("request.pending.json");
        let mut file = new_file(&temp)?;
        serde_json::to_writer(&mut file, request).map_err(|_| mailbox_error())?;
        file.sync_all().map_err(|_| mailbox_error())?;
        drop(file);
        fs::rename(&temp, self.path.join("request.json")).map_err(|_| mailbox_error())?;
        self.published = true;
        Ok(())
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        let _ = fs::remove_file(self.path.join("request.pending.json"));
        let _ = fs::remove_file(self.path.join("archive.aicanvas"));
        self.directory.take();
        let _ = fs::remove_dir(&self.path);
    }
}

fn archive_digest(mut archive: File) -> AppResult<(u64, String)> {
    let bytes = archive.metadata().map_err(|_| mailbox_error())?.len();
    if !(1..=MAX_ARCHIVE_BYTES).contains(&bytes) {
        return Err(AppError::archive("AI Canvas 同步归档超过大小限制或没有内容"));
    }
    archive.seek(SeekFrom::Start(0)).map_err(|_| mailbox_error())?;
    let mut hash = Sha256::new();
    let mut reader = archive.take(bytes + 1);
    let mut copied = 0;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer).map_err(|_| mailbox_error())?;
        if count == 0 { break; }
        crate::file_job::checkpoint(count, 0).map_err(AppError::io)?;
        hash.update(&buffer[..count]);
        copied += count as u64;
    }
    if copied != bytes {
        return Err(mailbox_error());
    }
    Ok((bytes, format!("{:x}", hash.finalize())))
}

/// 构建下一份原生 v4 归档，以就绪描述符原子发布到已关联项目的收件箱。
pub fn start(
    workspace: &Path, data_dir: &Path, slug: &str, lineage_id: &str, project_id: &str,
    options: Option<AiCanvasExportOptions>,
) -> AppResult<SyncTicket> {
    let unbound = || AppError::not_found("当前作品没有唯一关联的 AI Canvas 项目");
    let changed = || AppError::not_found("AI Canvas 关联已变更，请确认新的同步目标后重试");
    let root = mailbox(data_dir)?.ok_or_else(unbound)?;
    let slug = validate_project_slug(slug)?;
    let project = resolve_project_dir(workspace, &slug, true)?;
    crate::novel::workspace_descriptor::ensure_workspace_action(&project, "export")?;
    let publication = Publication::open_for_sync(&project, &slug, data_dir)?;
    let target = find_target(&root.path, &publication.lineage_id)?.ok_or_else(unbound)?;
    if target.lineage_id != lineage_id || target.project_id != project_id {
        return Err(changed());
    }
    let options = options.unwrap_or_default();
    if options.native_project {
        return Err(AppError::invalid("独立工程只能另建副本，不能覆盖已关联的同步目标"));
    }
    if options.post_mode != crate::files::post::Mode::Off {
        return Err(AppError::invalid("自动剪辑须导入为新项目，禁止增量覆盖已有剪辑"));
    }
    let material = load_ai_canvas_material(&project, &slug, &options)?;
    let package = project_v4_bundle(&slug, &material, &options, &publication)?;

    let deliveries = child_dir(&root, "deliveries", true)?.ok_or_else(mailbox_error)?;
    let mut delivery = Delivery::new(&deliveries)?;
    let archive = new_file(&delivery.path.join("archive.aicanvas"))?;
    write_v4_bundle(archive.try_clone().map_err(|_| mailbox_error())?, &package)?;
    let (bytes, sha256) = archive_digest(archive)?;
    let request = Request {
        request_id: delivery.request_id.clone(),
        lineage_id: target.lineage_id,
        project_id: target.project_id,
        sha256,
        bytes,
    };
    crate::file_job::commit().map_err(AppError::io)?;
    publication.publish_sync(&request.request_id, &request.sha256, &package.exchange, || {
        crate::novel::workspace_descriptor::ensure_workspace_action(&project, "export")?;
        let unchanged = find_target(&root.path, lineage_id)?.is_some_and(|bound| bound.project_id == project_id);
        if !unchanged {
            return Err(changed());
        }
        delivery.publish(&request)
    })?;
    Ok(SyncTicket { request_id: request.request_id })
}

/// 检查指定已投递请求的状态。没有回执代表 AI Canvas 尚未处理。
pub fn receipt(data_dir: &Path, request_id: &str) -> AppResult<Option<SyncReceipt>> {
    let Some(dir) = request_dir(data_dir, request_id)? else { return Ok(None) };
    let result: Option<SyncReceipt> = read_json(&dir.path, "receipt.json", MAX_MESSAGE_BYTES)?;
    if result.as_ref().is_some_and(|receipt| receipt.request_id != request_id
        || receipt.message.as_ref().is_some_and(|message| message.len() > 512)) {
        return Err(mailbox_error());
    }
    Ok(result)
}
