//! 任务控制只接受受信主窗口。目录固定在应用本地数据区，前端不能传路径。
use super::{journal, Job, View, JOBS, LOCK};
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Runtime};

fn root<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map_err(|_| LOCK.into())
}

pub(crate) fn create<R: Runtime>(app: &AppHandle<R>, kind: &'static str) -> Arc<Job> {
    let handle = app.clone();
    Job::new(kind, Box::new(move || root(&handle)))
}

async fn request<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    id: Option<String>,
) -> Result<Vec<View>, String> {
    if action == "review" || action == "ack" {
        let ack = if action == "ack" {
            Some(id.ok_or(LOCK)?)
        } else {
            None
        };
        return tokio::task::spawn_blocking(move || journal::review(&root(&app)?, ack.as_deref()))
            .await
            .map_err(|_| LOCK)?;
    }
    let id = id.ok_or(LOCK)?;
    let job = JOBS
        .lock()
        .map_err(|_| LOCK)?
        .get(&id)
        .and_then(|j| j.upgrade())
        .ok_or("任务已经结束")?;
    job.change(&action)?;
    Ok(vec![])
}
use crate::response::{AppError, IpcResponse};
use tauri::Manager;
impl super::FromJobError for AppError {
    fn job_error(message: String) -> Self {
        Self::io(message)
    }
}

#[tauri::command]
pub async fn control_file_job(
    window: tauri::WebviewWindow,
    app: AppHandle,
    action: String,
    id: Option<String>,
) -> IpcResponse<Vec<View>> {
    if let Err(e) = crate::security::path_policy::ensure_trusted_window(&window) {
        return IpcResponse::err(e);
    }
    IpcResponse::from_result(request(app, action, id).await.map_err(AppError::io))
}

pub(crate) fn read_audio(path: impl AsRef<std::path::Path>) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    super::Meter(std::fs::File::open(path)?).read_to_end(&mut bytes)?;
    Ok(bytes)
}
