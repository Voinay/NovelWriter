//! 将本地文件命令从 WebView 和异步执行器移出。不同用途独立限流，导出和根切换串行。

use crate::response::{AppError, AppResult, IpcResponse};
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{Manager, WebviewWindow};
use tokio::sync::Semaphore;

pub(super) static SHELF: Lane = Lane::new(1, 4);
pub(super) static READ: Lane = Lane::new(2, 16);
pub(super) static AUDIO: Lane = Lane::new(2, 8);
pub(super) static WRITE: Lane = Lane::new(1, 8);

// 目录切换与写入共用同一个串行通道。切换期间排队的旧项目写入必须重新确认。
static ROOT_REVISION: AtomicUsize = AtomicUsize::new(0);

pub(super) struct RootChange;

impl Drop for RootChange {
    fn drop(&mut self) {
        // 即使替换后同步目录失败或任务中断，也不能把旧任务投向新目录。
        ROOT_REVISION.fetch_add(1, Ordering::Release);
    }
}

/// 读取当前工作区根版本（供异步模型命令在落盘前核验目录未切换）。
pub(super) fn current_root_revision() -> usize {
    ROOT_REVISION.load(Ordering::Acquire)
}

/// 核验工作区根版本未发生切换。
pub(super) fn validate_root_revision(expected: usize) -> AppResult<()> {
    validate_revision(expected)
}

fn validate_revision(expected: usize) -> AppResult<()> {
    if expected != ROOT_REVISION.load(Ordering::Acquire) {
        return Err(AppError::io("项目目录发生切换，请确认当前作品后重试"));
    }
    Ok(())
}

pub(super) async fn project_write<T: serde::Serialize + Send + 'static>(
    window: WebviewWindow,
    work: impl FnOnce(&Path, &WebviewWindow) -> AppResult<T> + Send + 'static,
) -> IpcResponse<T> {
    let revision = ROOT_REVISION.load(Ordering::Acquire);
    WRITE
        .command(window, move |root, window| {
            validate_revision(revision)?;
            work(root, window)
        })
        .await
}

/// 准入上限包含运行中和排队中的任务。等待许可的任务不占阻塞线程。
pub(super) struct Lane {
    admission: Semaphore,
    workers: Semaphore,
}

struct AbortQueued(tokio::task::AbortHandle);

impl Drop for AbortQueued {
    fn drop(&mut self) {
        // 只能取消尚未启动的闭包，已开始的写入由闭包持有许可直至完成。
        self.0.abort();
    }
}

impl Lane {
    const fn new(parallel: usize, capacity: usize) -> Self {
        Self {
            admission: Semaphore::const_new(capacity),
            workers: Semaphore::const_new(parallel),
        }
    }

    /// 仅排队前通过受信窗口校验的命令可读取工作区。锁内不做文件操作。
    pub(super) async fn command<T: serde::Serialize + Send + 'static>(
        &'static self,
        window: WebviewWindow,
        work: impl FnOnce(&Path, &WebviewWindow) -> AppResult<T> + Send + 'static,
    ) -> IpcResponse<T> {
        self.dispatch(window, None, work).await
    }

    pub(super) async fn tracked<T: serde::Serialize + Send + 'static>(
        &'static self,
        window: WebviewWindow,
        kind: &'static str,
        work: impl FnOnce(&Path, &WebviewWindow) -> AppResult<T> + Send + 'static,
    ) -> IpcResponse<T> {
        let revision = ROOT_REVISION.load(Ordering::Acquire);
        self.dispatch(window, Some(kind), move |root, window| {
            validate_revision(revision)?;
            if kind == "scan" {
                if let Some(path) = crate::security::path_policy::configured_projects_root(root)? {
                    crate::storage_probe::check(&path).map_err(AppError::io)?;
                    crate::file_job::checkpoint(0, 0).map_err(AppError::io)?;
                    validate_revision(revision)?;
                }
            }
            let value = work(root, window)?;
            if kind == "scan" {
                validate_revision(revision)?;
            }
            Ok(value)
        })
        .await
    }

    async fn dispatch<T: serde::Serialize + Send + 'static>(
        &'static self,
        window: WebviewWindow,
        kind: Option<&'static str>,
        work: impl FnOnce(&Path, &WebviewWindow) -> AppResult<T> + Send + 'static,
    ) -> IpcResponse<T> {
        if let Err(error) = ensure_trusted_window(&window) {
            return IpcResponse::err(error);
        }
        let app = window.app_handle().clone();
        let job = kind.map(|kind| crate::file_job::create(&app, kind));
        let future = self.run_job(job.clone(), move || {
            let state = window.state::<StudioAppState>();
            let root = state
                .workspace_root
                .lock()
                .map_err(|_| AppError::io("无法获取当前工作区"))?
                .clone();
            work(&root, &window)
        });
        let result = match job {
            Some(job) => job.watch(app, future).await,
            None => future.await,
        };
        IpcResponse::from_result(result)
    }

    /// 已完成窗口校验的组合任务可将本地读写分开提交，不在网络等待时占用磁盘通道。
    pub(super) async fn run<T: Send + 'static>(
        &'static self,
        work: impl FnOnce() -> AppResult<T> + Send + 'static,
    ) -> AppResult<T> {
        self.run_job(None, work).await
    }

    async fn run_job<T: Send + 'static>(
        &'static self,
        job: Option<std::sync::Arc<crate::file_job::Job>>,
        work: impl FnOnce() -> AppResult<T> + Send + 'static,
    ) -> AppResult<T> {
        let admitted = self
            .admission
            .try_acquire()
            .map_err(|_| AppError::io("文件任务队列已满，请稍后重试"))?;
        let worker = loop {
            let worker = self
                .workers
                .acquire()
                .await
                .map_err(|_| AppError::io("文件任务队列不可用"))?;
            if let Some(job) = &job {
                if !job.start().map_err(AppError::io)? {
                    drop(worker);
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    continue;
                }
            }
            break worker;
        };
        let handle = tokio::task::spawn_blocking(move || {
            let _permits = (admitted, worker);
            match job {
                Some(job) => job.execute(work),
                None => work(),
            }
        });
        let _abort = AbortQueued(handle.abort_handle());
        handle
            .await
            .map_err(|_| AppError::io("文件任务中断，请核对结果"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn abandoned_write_keeps_its_slot_but_does_not_block_a_read() {
        static WRITES: Lane = Lane::new(1, 2);
        static READS: Lane = Lane::new(1, 1);
        let (started, wait) = tokio::sync::oneshot::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let running = tokio::spawn(WRITES.run(move || {
            started.send(()).unwrap();
            gate.recv_timeout(Duration::from_secs(35)).unwrap();
            Ok(())
        }));
        wait.await.unwrap();
        running.abort();
        let _ = running.await;
        let queued = tokio::spawn(WRITES.run(|| Ok(2)));
        tokio::time::timeout(Duration::from_secs(3), async {
            while WRITES.admission.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!queued.is_finished());
        assert_eq!(WRITES.run(|| Ok(3)).await.unwrap_err().code, "io_error");
        assert_eq!(READS.run(|| Ok(4)).await.unwrap(), 4);
        queued.abort();
        let _ = queued.await;
        assert_eq!(WRITES.admission.available_permits(), 1);
        release.send(()).unwrap();
        assert_eq!(WRITES.run(|| Ok(5)).await.unwrap(), 5);
    }

    #[tokio::test]
    async fn panicking_worker_returns_an_ipc_error_and_releases_both_permits() {
        static LANE: Lane = Lane::new(1, 1);
        let result = LANE
            .run(|| -> AppResult<()> { panic!("private diagnostic") })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.code, "io_error");
        assert!(!error.message.contains("private diagnostic"));
        LANE.run(|| Ok(())).await.unwrap();
    }

    #[test]
    fn queued_project_write_cannot_follow_a_root_switch() {
        let revision = ROOT_REVISION.load(Ordering::Acquire);
        validate_revision(revision).unwrap();
        drop(RootChange);
        assert!(validate_revision(revision).is_err());
        validate_revision(ROOT_REVISION.load(Ordering::Acquire)).unwrap();
    }
}
