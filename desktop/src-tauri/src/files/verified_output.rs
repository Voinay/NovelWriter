//! 在目标同目录独占创建暂存，发布及清理前对照持有的文件身份。
//! 对通用导出的媒体独立重读校验，目标卷掉线或路径变化时保留旧成品。
use crate::response::{AppError, AppResult};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    hash::{BuildHasher, Hasher, RandomState},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

fn io_error(e: io::Error) -> AppError {
    AppError::io(format!("无法完成文件发布，请检查存储状态（{}）", e.kind()))
}
fn changed() -> AppError {
    AppError::io("发布目录或文件已变化，请核对原文件和暂存")
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        a.created().is_ok() && a.created().ok() == b.created().ok()
    }
}

fn current(path: &Path) -> AppResult<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(changed()),
    }
}

fn unchanged(old: &Metadata, new: &Metadata) -> bool {
    if !same(old, new)
        || old.len() != new.len()
        || old.modified().is_err()
        || old.modified().ok() != new.modified().ok()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (old.ctime(), old.ctime_nsec()) != (new.ctime(), new.ctime_nsec()) {
            return false;
        }
    }
    true
}

pub(super) struct PendingFile {
    path: PathBuf,
    file: File,
    parent: Metadata,
    target: PathBuf,
    previous: Option<Metadata>,
    published: bool,
}

impl PendingFile {
    pub(super) fn open(target: &Path) -> AppResult<(Self, File)> {
        let directory = target.parent().ok_or_else(changed)?;
        let parent = fs::symlink_metadata(directory).map_err(io_error)?;
        if !parent.is_dir() {
            return Err(changed());
        }
        let previous = current(target)?;
        let nonce = RandomState::new().build_hasher().finish();
        let path = directory.join(format!(
            ".nw-{}-{nonce:016x}.publishing",
            std::process::id()
        ));
        let file = File::create_new(&path).map_err(io_error)?;
        let writer = file.try_clone().map_err(io_error)?;
        Ok((
            Self {
                path,
                file,
                parent,
                target: target.into(),
                previous,
                published: false,
            },
            writer,
        ))
    }

    pub(super) fn staged_path(&self) -> AppResult<&Path> {
        if !self.owns() {
            return Err(changed());
        }
        Ok(&self.path)
    }

    fn owns(&self) -> bool {
        let Some(parent) = self.path.parent() else {
            return false;
        };
        let (Ok(dir), Ok(held), Ok(Some(found))) = (
            fs::symlink_metadata(parent),
            self.file.metadata(),
            current(&self.path),
        ) else {
            return false;
        };
        dir.is_dir() && same(&self.parent, &dir) && same(&held, &found)
    }

    pub(super) fn replace(mut self, to: &Path) -> AppResult<()> {
        self.file.sync_all().map_err(io_error)?;
        if to.parent() != self.path.parent() || !self.owns() {
            return Err(changed());
        }
        let existing = current(to)?;
        if self.target == to {
            match (&self.previous, existing) {
                (None, None) => {}
                (Some(old), Some(new)) if unchanged(old, &new) => {}
                _ => return Err(changed()),
            }
        }
        fs::rename(&self.path, to).map_err(io_error)?;
        self.published = true;
        if !same(
            &self.file.metadata().map_err(io_error)?,
            &current(to)?.ok_or_else(changed)?,
        ) {
            return Err(changed());
        }
        #[cfg(unix)]
        File::open(to.parent().ok_or_else(changed)?)
            .and_then(|f| f.sync_all())
            .map_err(|_| AppError::io("文件已改名但目录同步未确认，请核对目标"))?;
        Ok(())
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.published && self.owns() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn transfer(input: File, mut output: impl Write) -> AppResult<[u8; 32]> {
    let mut source = crate::file_job::Meter(input);
    let mut buf = vec![0; 128 * 1024];
    let mut hash = Sha256::new();
    loop {
        let n = source.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n]).map_err(io_error)?;
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().into())
}

pub(super) fn copy_verified(source: &Path, directory: &Path, name: &Path) -> AppResult<()> {
    if name.file_name() != Some(name.as_os_str()) || name.to_string_lossy().contains(['\\', ':']) {
        return Err(AppError::invalid("无效的媒体导出文件名"));
    }
    let target = directory.join(name);
    let before = current(source)?.ok_or_else(changed)?;
    let input = File::open(source).map_err(io_error)?;
    if !unchanged(&before, &input.metadata().map_err(io_error)?) {
        return Err(changed());
    }
    let (pending, output) = PendingFile::open(&target)?;
    let digest = transfer(input, output)?;
    pending.file.sync_all().map_err(io_error)?;
    if pending.file.metadata().map_err(io_error)?.len() != before.len()
        || !pending.owns()
        || transfer(File::open(&pending.path).map_err(io_error)?, io::sink())? != digest
        || !unchanged(&before, &current(source)?.ok_or_else(changed)?)
    {
        return Err(changed());
    }
    pending.replace(&target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_rename_or_late_replacement_does_not_delete_unowned_files() {
        let nonce = RandomState::new().build_hasher().finish();
        let root = std::env::temp_dir().join(format!("nw-rebind-{nonce:x}"));
        fs::create_dir(&root).unwrap();
        let dest = root.join("result");
        fs::write(&dest, b"old").unwrap();
        let (tmp, mut f) = PendingFile::open(&dest).unwrap();
        f.write_all(b"new").unwrap();
        drop(f);
        fs::rename(&tmp.path, root.join("detached")).unwrap();
        let other = tmp.path.clone();
        fs::write(&other, b"user").unwrap();
        assert!(tmp.replace(&dest).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"user");
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        let (tmp, _) = PendingFile::open(&dest).unwrap();
        fs::write(&dest, b"late").unwrap();
        assert!(tmp.replace(&dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"late");
        let source = root.join("source");
        fs::write(&source, vec![9u8; 300000]).unwrap();
        assert!(copy_verified(&source, &root, Path::new("../bad")).is_err());
        copy_verified(&source, &root, Path::new("result")).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), fs::read(&source).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}
