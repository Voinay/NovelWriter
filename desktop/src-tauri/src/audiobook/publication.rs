//! 每次合成独占相邻暂存目录。完成、核对并同步全部输出后再替换，收据最后发布。
use super::render_job;
use crate::response::{AppError, AppResult};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
fn io(e: std::io::Error) -> AppError {
    AppError::io(format!("发布音频失败: {e}"))
}
pub(super) struct Stage {
    pub dir: PathBuf,
    keep: bool,
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn checked_copy(src: &Path, dst: &Path) -> AppResult<()> {
    use sha2::{Digest, Sha256};
    let mut from = File::open(src).map_err(io)?;
    let mut to = File::create_new(dst).map_err(io)?;
    let mut buf = vec![0; 256 * 1024];
    let mut hash = Sha256::new();
    loop {
        render_job::check()?;
        let n = from.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        to.write_all(&buf[..n]).map_err(io)?;
    }
    to.sync_all().map_err(io)?;
    drop(to);
    let mut file = File::open(dst).map_err(io)?;
    let mut verify = Sha256::new();
    loop {
        render_job::check()?;
        let n = file.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        verify.update(&buf[..n]);
    }
    if hash.finalize() != verify.finalize() {
        return Err(AppError::io("音频副本校验失败"));
    }
    Ok(())
}

impl Stage {
    pub fn new(path: &Path) -> AppResult<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| AppError::invalid("缺少音频目录"))?;
        fs::create_dir_all(parent).map_err(io)?;
        let dir = parent.join(format!(
            ".nw-audio-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).map_err(io)?;
        Ok(Self { dir, keep: false })
    }
    pub fn mix(&self) -> PathBuf {
        self.dir.join("mix.mp3")
    }
    pub fn publish<T: serde::Serialize>(
        mut self,
        target: &Path,
        receipt: Option<&T>,
    ) -> AppResult<()> {
        let parent = target
            .parent()
            .ok_or_else(|| AppError::invalid("缺少音频目录"))?;
        let mix = self.mix();
        let latest = self.dir.join("latest.mp3");
        let file = File::options().write(true).open(&mix).map_err(io)?;
        if file.metadata().map_err(io)?.len() == 0 {
            return Err(AppError::io("混音文件为空"));
        }
        file.sync_all().map_err(io)?;
        drop(file);
        checked_copy(&mix, &latest)?;
        let mut plan = vec![
            (mix, target.to_owned()),
            (latest, parent.join("latest.mp3")),
        ];
        if let Some(value) = receipt {
            let path = self.dir.join("receipt.json");
            let mut file = File::create_new(&path).map_err(io)?;
            serde_json::to_writer_pretty(&mut file, value)
                .map_err(|e| AppError::io(e.to_string()))?;
            file.sync_all().map_err(io)?;
            plan.push((path, parent.join("receipt.json")));
        }
        self.install(&plan)
    }
    fn install(&mut self, plan: &[(PathBuf, PathBuf)]) -> AppResult<()> {
        let mut previous = Vec::new();
        for (i, (_, dst)) in plan.iter().enumerate() {
            let old = self.dir.join(format!("previous-{i}"));
            match fs::symlink_metadata(dst) {
                Ok(m) if m.is_file() => {
                    if fs::hard_link(dst, &old).is_err() {
                        checked_copy(dst, &old)?;
                    }
                    previous.push(Some(old));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => previous.push(None),
                _ => return Err(AppError::io("音频目标不可替换")),
            }
        }
        render_job::commit()?;
        for (i, (src, dst)) in plan.iter().enumerate() {
            if let Err(e) = fs::rename(src, dst) {
                for j in (0..i).rev() {
                    let current = &plan[j].1;
                    let result = match &previous[j] {
                        Some(old) => fs::rename(old, current),
                        None => fs::remove_file(current),
                    };
                    if result.is_err() {
                        self.keep = true;
                    }
                }
                if self.keep {
                    return Err(AppError::io(
                        "混音发布中断，旧版本已保留在章节 .nw-audio 暂存目录，请核对后再操作",
                    ));
                }
                return Err(io(e));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_second_publish_restores_original_and_success_switches_all_three() {
        let dir = Stage::new(&std::env::temp_dir().join("synthetic.mp3")).unwrap();
        let target = dir.dir.join("track.mp3");
        fs::write(&target, b"old").unwrap();
        let mut s = Stage::new(&target).unwrap();
        fs::write(s.mix(), b"new").unwrap();
        let latest = dir.dir.join("latest.mp3");
        fs::write(&latest, b"old").unwrap();
        let plan = [
            (s.mix(), target.clone()),
            (s.dir.join("missing"), latest.clone()),
        ];
        assert!(s.install(&plan).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        let s = Stage::new(&target).unwrap();
        fs::write(s.mix(), b"new").unwrap();
        s.publish(&target, Some(&serde_json::json!({"version":1})))
            .unwrap();
        assert_eq!(fs::read(target).unwrap(), b"new");
        assert_eq!(fs::read(latest).unwrap(), b"new");
        assert!(dir.dir.join("receipt.json").is_file());
    }
}
