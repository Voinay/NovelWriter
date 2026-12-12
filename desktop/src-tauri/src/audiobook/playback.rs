//! 受信窗口先打开项目内 MP3。协议只接受短期随机票据，不解析文件路径。
use crate::response::{AppError, AppResult};
use std::{
    collections::HashMap,
    fs::{self, File, Metadata},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tauri::{
    http::{Request, Response},
    Manager,
};
const CHUNK: u64 = 1024 * 1024;
const TTL: Duration = Duration::from_secs(20 * 60);
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OPEN: LazyLock<Mutex<HashMap<String, Arc<Session>>>> = LazyLock::new(Default::default);

#[derive(PartialEq)]
struct Stamp {
    length: u64,
    modified: SystemTime,
    #[cfg(unix)]
    id: (u64, u64),
}
fn stamp(m: Metadata) -> Option<Stamp> {
    if !m.is_file() || m.len() == 0 {
        return None;
    }
    Some(Stamp {
        length: m.len(),
        modified: m.modified().ok()?,
        #[cfg(unix)]
        id: {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino())
        },
    })
}

struct Session {
    workspace: PathBuf,
    path: PathBuf,
    file: Mutex<File>,
    stamp: Stamp,
    accessed: Mutex<Instant>,
}
fn expired(s: &Session) -> bool {
    s.accessed
        .lock()
        .map(|t| t.elapsed() >= TTL)
        .unwrap_or(true)
}
fn unavailable() -> AppError {
    AppError::io("试听已过期或文件发生变化，请重新打开")
}
pub(crate) fn revoke() {
    if let Ok(mut sessions) = OPEN.lock() {
        GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        sessions.clear();
    }
}
pub(crate) fn close(key: &str) {
    if let Ok(mut sessions) = OPEN.lock() {
        sessions.remove(key);
    }
}
pub(crate) fn path(root: &Path, slug: &str, raw: &str) -> AppResult<PathBuf> {
    let project = crate::security::path_policy::resolve_project_dir(root, slug, true)?
        .canonicalize()
        .map_err(|_| unavailable())?;
    let dir = project
        .join("audiobooks")
        .canonicalize()
        .map_err(|_| unavailable())?;
    let path = Path::new(raw.trim())
        .canonicalize()
        .map_err(|_| unavailable())?;
    if !dir.starts_with(&project)
        || dir == project
        || !path.starts_with(&dir)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
        || !path.is_file()
    {
        return Err(unavailable());
    }
    Ok(path)
}
pub(crate) fn open(root: &Path, slug: &str, raw: &str, key: String) -> AppResult<String> {
    if key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(unavailable());
    }
    let generation = GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let path = path(root, slug, raw)?;
    let file = File::open(&path).map_err(|_| unavailable())?;
    let meta = stamp(file.metadata().map_err(|_| unavailable())?).ok_or_else(unavailable)?;
    let session = Session {
        workspace: root.into(),
        path,
        file: Mutex::new(file),
        stamp: meta,
        accessed: Mutex::new(Instant::now()),
    };
    let mut sessions = OPEN.lock().map_err(|_| unavailable())?;
    sessions.retain(|_, s| !expired(s));
    if generation != GENERATION.load(std::sync::atomic::Ordering::SeqCst)
        || sessions.len() >= 8
        || sessions.contains_key(&key)
    {
        return Err(unavailable());
    }
    let session = Arc::new(session);
    sessions.insert(key.clone(), session.clone());
    drop(sessions);
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let id = key.clone();
        let handle = Arc::downgrade(&session);
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(TTL).await;
                let Some(current) = handle.upgrade() else {
                    break;
                };
                if let Ok(mut sessions) = OPEN.lock() {
                    if expired(&current)
                        && sessions.get(&id).is_some_and(|v| Arc::ptr_eq(v, &current))
                    {
                        sessions.remove(&id);
                        break;
                    }
                }
            }
        });
    }
    Ok(key)
}
fn interval(range: Option<&str>, total: u64) -> Option<(u64, u64)> {
    let last = total.checked_sub(1)?;
    let Some(range) = range else {
        return Some((0, last.min(CHUNK - 1)));
    };
    let (a, b) = range.strip_prefix("bytes=")?.split_once('-')?;
    let number = |s: &str| {
        if s.bytes().all(|c| c.is_ascii_digit()) {
            s.parse::<u64>().ok()
        } else {
            None
        }
    };
    if a.is_empty() {
        let n = number(b)?.min(total).min(CHUNK);
        return (n > 0).then_some((total - n, last));
    }
    let start = number(a)?;
    let end = if b.is_empty() {
        last
    } else {
        number(b)?.min(last)
    };
    (start <= end).then_some((start, end.min(start.saturating_add(CHUNK - 1))))
}
fn error(code: u16) -> Response<Vec<u8>> {
    Response::builder().status(code).body(vec![]).unwrap()
}
fn serve(req: &Request<Vec<u8>>, workspace: &Path) -> Option<Response<Vec<u8>>> {
    let head = req.method() == "HEAD";
    if !head && req.method() != "GET" {
        return Some(error(405));
    }
    let key = req.uri().path().strip_prefix('/')?;
    let s = OPEN.lock().ok()?.get(key)?.clone();
    if s.workspace != workspace || expired(&s) {
        return None;
    }
    let valid = || {
        s.path.canonicalize().ok().as_ref() == Some(&s.path)
            && fs::symlink_metadata(&s.path).ok().and_then(stamp).as_ref() == Some(&s.stamp)
    };
    if !valid() {
        return None;
    }
    let size = s.stamp.length;
    let mut response = Response::builder()
        .header("Content-Type", "audio/mpeg")
        .header("Cache-Control", "no-store")
        .header("Accept-Ranges", "bytes");
    let ranges = req.headers().get_all("range");
    let range = match ranges.iter().next() {
        None => None,
        Some(v) => Some(v.to_str().unwrap_or("")),
    };
    let selected = if head {
        Some((0, size - 1))
    } else if ranges.iter().count() > 1 {
        None
    } else {
        interval(range, size)
    };
    let Some((start, end)) = selected else {
        return response
            .status(416)
            .header("Content-Range", format!("bytes */{size}"))
            .body(vec![])
            .ok();
    };
    let count = end - start + 1;
    if !head && (range.is_some() || count < size) {
        response = response
            .status(206)
            .header("Content-Range", format!("bytes {start}-{end}/{size}"));
    }
    let mut body = vec![];
    if !head {
        let mut file = s.file.lock().ok()?;
        body.resize(count as usize, 0);
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(&mut body).ok()?;
        if stamp(file.metadata().ok()?)? != s.stamp || !valid() {
            return None;
        }
    }
    if !Arc::ptr_eq(OPEN.lock().ok()?.get(key)?, &s) {
        return None;
    }
    *s.accessed.lock().ok()? = Instant::now();
    response.header("Content-Length", count).body(body).ok()
}
pub(crate) fn handle(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    req: Request<Vec<u8>>,
    res: tauri::UriSchemeResponder,
) {
    if ctx.webview_label() != "main" {
        return res.respond(error(403));
    }
    let app = ctx.app_handle().clone();
    let Ok(permit) = SLOTS.try_acquire() else {
        return res.respond(error(503));
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let root = app.state::<crate::StudioAppState>().root();
        res.respond(serve(&req, &root).unwrap_or_else(|| error(404)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_limits() {
        assert_eq!(interval(None, CHUNK * 4), Some((0, CHUNK - 1)));
        assert_eq!(
            interval(Some("bytes=10-"), CHUNK * 4),
            Some((10, CHUNK + 9))
        );
        assert_eq!(interval(Some("bytes=-5"), 30), Some((25, 29)));
        for r in ["bytes=1-0", "bytes=30-", "bytes=0-2,4-5", "bytes=-0", "bad"] {
            assert_eq!(interval(Some(r), 30), None);
        }
    }
    #[test]
    fn seeks_and_revokes() {
        let root = std::env::temp_dir().join(format!("range-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let project = crate::novel::storage::init_project_dir(&root, "range").unwrap();
        let dir = project.join("audiobooks/ch_001");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("latest.mp3");
        fs::write(&p, b"0123456789").unwrap();
        let k = open(&root, "range", p.to_str().unwrap(), "a".repeat(32)).unwrap();
        let req = |range: &str| {
            Request::builder()
                .uri(format!("/{k}"))
                .header("Range", range)
                .body(vec![])
                .unwrap()
        };
        let r = serve(&req("bytes=3-6"), &root).unwrap();
        assert_eq!(r.status(), 206);
        assert_eq!(r.body(), b"3456");
        assert_eq!(r.headers()["content-range"], "bytes 3-6/10");
        assert_eq!(serve(&req("bytes=12-"), &root).unwrap().status(), 416);
        assert!(serve(&req("bytes=1-"), &dir).is_none());
        fs::write(&p, b"x").unwrap();
        assert!(serve(&req("bytes=0-"), &root).is_none());
        close(&k);
        let k2 = open(&root, "range", p.to_str().unwrap(), "b".repeat(32)).unwrap();
        let head = Request::builder()
            .method("HEAD")
            .uri(format!("/{k2}"))
            .body(vec![])
            .unwrap();
        let info = serve(&head, &root).unwrap();
        assert_eq!(info.headers()["content-length"], "1");
        assert!(info.body().is_empty());
        revoke();
        assert!(serve(&head, &root).is_none());
        assert!(serve(&req("bytes=0-"), &root).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
