//! 只在列表展示时复用派生摘要。调用方每次重新枚举条目，不缓存缺失、读错或解析失败。
#[cfg(not(unix))]
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs::File, io::Read, path::PathBuf, sync::Mutex, time::Instant};

#[cfg(unix)]
#[derive(PartialEq, Eq)]
struct Stamp(u64, u64, u64, i64, i64, i64, i64);

#[cfg(unix)]
fn stamp(file: &File) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().ok()?;
    // 时间精度不足时宁可重读，不能只凭大小和用户可恢复的 mtime。
    (m.is_file() && m.ino() != 0 && m.ctime_nsec() != 0).then(|| {
        Stamp(
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    })
}

// 标准库不能提供可靠的变更时间时，保留内容校验，仅复用昂贵的静态分析。
#[cfg(not(unix))]
type Stamp = [u8; 32];

#[cfg(test)]
thread_local! {pub(crate) static READS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};}

fn read(file: &mut File) -> Option<String> {
    #[cfg(test)]
    READS.set(READS.get() + 1);
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

struct Entry<T> {
    stamp: Stamp,
    value: T,
    recorded: Instant,
}

pub(crate) struct DisplayCache<T> {
    limit: usize,
    entries: Mutex<HashMap<PathBuf, Entry<T>>>,
}

impl<T: Clone> DisplayCache<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// 先开当前文件核实可读性和版本。锁内只复制摘要，所有读取和分析都在锁外。
    pub fn get(
        &self,
        path: PathBuf,
        reusable: impl Fn(&T) -> bool,
        project: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        crate::file_job::checkpoint(0, 1).ok()?;
        let mut file = File::open(&path).ok()?;
        #[cfg(unix)]
        let before = stamp(&file);
        #[cfg(target_os = "macos")]
        let before = before.filter(|_| {
            !path.starts_with("/Volumes")
                && !path.ancestors().any(|p| {
                    p.ends_with("Library/CloudStorage") || p.ends_with("Library/Mobile Documents")
                })
        });
        #[cfg(not(unix))]
        let text = read(&mut file)?;
        #[cfg(not(unix))]
        let before: Option<Stamp> = Some(Sha256::digest(text.as_bytes()).into());
        if let (Some(version), Ok(cache)) = (&before, self.entries.lock()) {
            if let Some(entry) = cache.get(&path) {
                if entry.stamp == *version
                    && entry.recorded.elapsed().as_secs() < 120
                    && reusable(&entry.value)
                {
                    return Some(entry.value.clone());
                }
            }
        }
        #[cfg(unix)]
        let text = read(&mut file)?;
        #[cfg(unix)]
        let before = before.filter(|v| stamp(&file).as_ref() == Some(v));
        let value = project(&text)?;
        if let Some(stamp) = before {
            if reusable(&value) {
                if let Ok(mut cache) = self.entries.lock() {
                    if cache.len() >= self.limit && !cache.contains_key(&path) {
                        cache.clear();
                    }
                    cache.insert(
                        path,
                        Entry {
                            stamp,
                            value: value.clone(),
                            recorded: Instant::now(),
                        },
                    );
                }
            }
        }
        Some(value)
    }
}
