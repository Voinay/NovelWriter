//! 桌面有声任务按次独占执行。阻塞线程持有任务直到所有同步子进程已退出。
use crate::response::{AppError, AppResult};
use std::{
    future::Future,
    io::{self, Read},
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Default)]
struct Token {
    flag: Arc<AtomicBool>,
    wake: Arc<Notify>,
    committing: Mutex<bool>,
}
#[derive(Default)]
pub(crate) struct Slot(Mutex<Weak<Token>>);
tokio::task_local! { static CURRENT: Arc<Token>; }

fn stopped() -> AppError {
    AppError::invalid("已停止有声任务，未提交成品")
}
impl Slot {
    fn begin(&self) -> AppResult<Arc<Token>> {
        let mut slot = self.0.lock().map_err(|_| stopped())?;
        if slot.upgrade().is_some() {
            return Err(AppError::invalid("上一项配音任务尚未结束，请稍后重试"));
        }
        let t = Arc::new(Token::default());
        *slot = Arc::downgrade(&t);
        Ok(t)
    }
    // 目录切换和手动保存要么独占执行，要么向调用者报告任务忙。
    pub(crate) fn exclusive<T>(&self, work: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
        let guard = self.begin()?;
        *guard.committing.lock().map_err(|_| stopped())? = true;
        work()
    }
    pub(crate) fn stop(&self) -> bool {
        let Some(t) = self.0.lock().ok().and_then(|s| s.upgrade()) else {
            return false;
        };
        let Ok(commit) = t.committing.lock() else {
            return false;
        };
        if *commit {
            return false;
        }
        t.flag.store(true, Ordering::SeqCst);
        t.wake.notify_one();
        true
    }
    pub(crate) async fn run<T, F, Work>(&self, work: Work) -> AppResult<T>
    where
        T: Send + 'static,
        F: Future<Output = AppResult<T>>,
        Work: FnOnce(Arc<AtomicBool>, Arc<Notify>) -> F + Send + 'static,
    {
        let t = self.begin()?;
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            handle.block_on(CURRENT.scope(t.clone(), async move {
                check()?;
                let result = tokio::select! {
                    biased;
                    _ = t.wake.notified() => Err(stopped()),
                    value = work(t.flag.clone(), t.wake.clone()) => value,
                };
                check()?;
                result
            }))
        })
        .await
        .map_err(|_| AppError::io("配音后台任务异常"))?
    }
}
pub(super) fn active() -> bool {
    CURRENT.try_with(|_| ()).is_ok()
}
pub(super) fn check() -> AppResult<()> {
    if CURRENT
        .try_with(|t| t.flag.load(Ordering::SeqCst))
        .unwrap_or(false)
    {
        return Err(stopped());
    }
    Ok(())
}
pub(super) fn commit() -> AppResult<()> {
    CURRENT
        .try_with(|t| {
            let mut stage = t.committing.lock().map_err(|_| stopped())?;
            if t.flag.load(Ordering::SeqCst) {
                return Err(stopped());
            }
            *stage = true;
            Ok(())
        })
        .unwrap_or(Ok(()))
}
fn drain(mut r: impl Read) -> Vec<u8> {
    let mut buf = [0; 8192];
    let mut bytes = Vec::new();
    while let Ok(n) = r.read(&mut buf) {
        if n == 0 {
            break;
        }
        if bytes.len() + n > 65536 {
            bytes.drain(..bytes.len() + n - 65536);
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    bytes
}

pub(super) trait CheckedCommand {
    fn checked_output(&mut self) -> io::Result<Output>;
}
impl CheckedCommand for Command {
    fn checked_output(&mut self) -> io::Result<Output> {
        if check().is_err() {
            return Err(io::Error::other("已停止配音"));
        }
        let mut child = self
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let stdout = std::thread::spawn(move || drain(out));
        let stderr = std::thread::spawn(move || drain(err));
        let start = Instant::now();
        let status = loop {
            if check().is_err() || start.elapsed() > Duration::from_secs(600) {
                break Err(io::Error::other("音频进程已取消或超时"));
            }
            match child.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                Ok(Some(s)) => break Ok(s),
                Err(e) => break Err(e),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let status = status?;
        Ok(Output {
            status,
            stdout: stdout.join().unwrap_or_default(),
            stderr: stderr.join().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_is_per_job_and_cannot_interrupt_commit() {
        let slot = Slot::default();
        let old = slot.begin().unwrap();
        assert!(slot.begin().is_err());
        assert!(slot.stop());
        assert!(old.flag.load(Ordering::SeqCst));
        drop(old);
        let new = slot.begin().unwrap();
        CURRENT.sync_scope(new, || {
            check().unwrap();
            commit().unwrap();
            assert!(!slot.stop());
        });
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn cancelled_process_is_reaped() {
        let slot = Arc::new(Slot::default());
        let a = slot.clone();
        let marker = std::env::temp_dir().join(format!("nw-render-pid-{}", std::process::id()));
        let p = marker.clone();
        let task = tokio::spawn(async move {
            a.run(move |_, _| async move {
                let _ = Command::new("sh")
                    .args(["-c", "echo $$ > \"$1\"; exec sleep 12", "sh"])
                    .arg(p)
                    .checked_output();
                Ok(())
            })
            .await
        });
        for _ in 0..150 {
            if fs_pid(&marker).is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let pid = fs_pid(&marker).unwrap();
        assert!(slot.stop());
        assert!(tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert!(!Command::new("kill")
            .args(["-0", &pid])
            .output()
            .unwrap()
            .status
            .success());
        std::fs::remove_file(marker).unwrap();
    }
    #[cfg(unix)]
    fn fs_pid(p: &std::path::Path) -> Option<String> {
        std::fs::read_to_string(p)
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
            .map(|n| n.to_string())
    }
}
