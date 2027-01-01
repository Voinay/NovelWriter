//! 一次只监听一个用户显式配对的导出。断线、超时、切换工作区或新交付均停止，绝不自动重试写入。
use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// 可供前端展示的脱敏进度。
#[derive(Clone, Serialize)]
pub struct Status {
    running: bool,
    message: String,
    finished: bool,
}

struct Ticket {
    root: PathBuf,
    slug: String,
    digest: String,
    plan: Plan,
    stop: Arc<AtomicBool>,
    status: Status,
}

static LATEST: Mutex<Option<Ticket>> = Mutex::new(None);

pub(super) fn publish(root: &Path, slug: &str, digest: &str, plan: Option<Plan>) {
    let mut state = LATEST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = state.as_ref() {
        old.stop.store(true, Ordering::Release)
    }
    *state = plan.map(|plan| Ticket {
        root: root.into(),
        slug: slug.into(),
        digest: digest.into(),
        plan,
        stop: Arc::new(AtomicBool::new(false)),
        status: Status {
            running: false,
            message: "尚未连接".into(),
            finished: false,
        },
    });
}

fn run(mut client: bridge::Client, plan: Plan, stop: Arc<AtomicBool>, changed: impl Fn() -> bool) {
    let mut session = session::Session::default();
    let start = Instant::now();
    let cancelled = || stop.load(Ordering::Acquire) || changed();
    loop {
        let result = if cancelled() {
            Err(AppError::io("已停止监听，已提交的本地合成不会被取消"))
        } else if start.elapsed() > Duration::from_secs(7200) {
            Err(AppError::io("等待已超时，请检查画布"))
        } else {
            session.step(&mut client, &plan, cancelled)
        };
        {
            let mut state = LATEST.lock().unwrap_or_else(|e| e.into_inner());
            let Some(job) = state.as_mut().filter(|j| Arc::ptr_eq(&j.stop, &stop)) else {
                return;
            };
            let status = &mut job.status;
            match result {
                Ok((done, msg)) => {
                    status.message = msg;
                    status.finished = done;
                    status.running = !done
                }
                Err(e) => {
                    status.message = e.message;
                    status.running = false
                }
            }
            if !status.running {
                return;
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// 只接受当前工作区最近一次成功导出的回执。密钥不会出现在 IPC 或持久化状态。
pub(crate) fn control(
    root: &Path,
    slug: &str,
    digest: &str,
    action: &str,
    changed: impl Fn() -> bool + Send + 'static,
) -> AppResult<Status> {
    let mut state = LATEST.lock().map_err(|_| AppError::io("无法读取剪辑状态"))?;
    let ticket = state
        .as_mut()
        .filter(|s| s.root == root && s.slug == slug && s.digest == digest)
        .ok_or_else(|| AppError::invalid("请在本次会话重新打包后再连接"))?;
    match action {
        "connect" if !ticket.status.running && !ticket.status.finished => {
            let client = bridge::Client::pair()?;
            let plan = ticket.plan.clone();
            let base = root.to_owned();
            let scope = plan.film.as_ref().map(|f| f.input.clone());
            let changed = move || {
                changed()
                    || scope
                        .as_ref()
                        .is_some_and(|input| !crate::files::film_delivery::current(&base, input))
            };
            let stop = Arc::new(AtomicBool::new(false));
            ticket.stop = stop.clone();
            std::thread::Builder::new()
                .name("nw-post".into())
                .spawn(move || run(client, plan, stop, changed))
                .map_err(|_| AppError::io("无法启动本机剪辑监听"))?;
            ticket.status.running = true;
            ticket.status.message = "正在连接本机 AI Canvas…".into();
        }
        "status" => {}
        "stop" => {
            ticket.stop.store(true, Ordering::Release);
            ticket.status.message = "正在停止…".into()
        }
        _ => return Err(AppError::invalid("当前剪辑状态不支持该操作")),
    }
    Ok(ticket.status.clone())
}

#[cfg(test)]
pub(super) fn published_plan(digest: &str) -> Plan {
    let guard = LATEST.lock().unwrap();
    let ticket = guard.as_ref().unwrap();
    assert_eq!(ticket.digest, digest);
    ticket.plan.clone()
}
