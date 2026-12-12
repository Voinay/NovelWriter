//! 文本单文件发布。独占创建同目录暂存，完整写入并同步后才替换目标。

use crate::response::{AppError, AppResult};
use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// 仅文件本身缺失时允许调用方采用初始值，目录、链接、权限错误均需单独处理。
pub(super) fn plain_file(path: &Path) -> AppResult<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(AppError::io("无法核对文本文件状态")),
    };
    if !meta.is_file() {
        return Err(AppError::io("文本路径不是普通文件"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(AppError::io("文本路径是重解析点"));
        }
    }
    Ok(true)
}

/// 未提交暂存仅由成功创建它的实例清理。提交后即解除临时路径的清理责任。
pub(super) struct StagedText {
    path: Option<PathBuf>,
    target: PathBuf,
    written: Option<fs::Metadata>,
}

impl Drop for StagedText {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            if self.owns(path) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

impl StagedText {
    fn owns(&self, path: &Path) -> bool {
        let Some(expected) = &self.written else {
            return false;
        };
        let Ok(current) = fs::symlink_metadata(path) else {
            return false;
        };
        if !current.is_file() || current.len() != expected.len() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            return (
                expected.dev(),
                expected.ino(),
                expected.mtime(),
                expected.mtime_nsec(),
            ) == (
                current.dev(),
                current.ino(),
                current.mtime(),
                current.mtime_nsec(),
            );
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            return current.file_attributes() & 0x400 == 0
                && expected.creation_time() == current.creation_time();
        }
        #[cfg(not(any(windows, unix)))]
        {
            expected.modified().ok() == current.modified().ok()
        }
    }

    /// 在目标目录写完并关闭暂存句柄，允许一组输出全部准备好后再逐个发布。
    pub(super) fn prepare(target: &Path, text: &str) -> AppResult<Self> {
        Self::write_with(target, |file| file.write_all(text.as_bytes()))
    }

    /// 测试可在写入中途注入错误以验证失败清理。
    pub(super) fn write_with(
        target: &Path,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> AppResult<Self> {
        if target.file_name().and_then(|n| n.to_str()).is_none() {
            return Err(AppError::invalid("无效的目标文件名"));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| AppError::io("创建文本目录失败"))?;
        }
        plain_file(target)?;
        // 名称长度与用户文件名无关。即便名称碰撞，create_new 也不会截断旧文件。
        let nonce = RandomState::new().build_hasher().finish();
        let path = target.with_file_name(format!(".nw-{}-{nonce:016x}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&path)
            .map_err(|_| AppError::io("无法独占创建文本暂存文件"))?;
        let mut staged = Self {
            written: None,
            path: Some(path),
            target: target.to_owned(),
        };
        let result = write(&mut file)
            .and_then(|_| file.flush())
            .and_then(|_| file.sync_all());
        // 即便只写了一部分，也要从原句柄取得身份。无法核实时不按文件名清理。
        let metadata = file.metadata();
        drop(file);
        staged.written =
            Some(metadata.map_err(|_| AppError::io("无法确认文本暂存文件状态，已保留暂存"))?);
        result.map_err(|e| AppError::io(format!("文本暂存写入或同步失败（{}）", e.kind())))?;
        Ok(staged)
    }

    /// 仅使用同目录替换。目录同步失败时明确提示文件已经替换，禁止误判为未写入。
    pub(super) fn publish(mut self) -> AppResult<()> {
        plain_file(&self.target)?;
        let path = self.path.as_ref().expect("unpublished text");
        if !self.owns(path) {
            return Err(AppError::io("文本暂存文件已变化，未替换目标"));
        }
        fs::rename(path, &self.target)
            .map_err(|_| AppError::io("无法原子替换文本文件，请检查占用和权限"))?;
        self.path = None;
        #[cfg(unix)]
        {
            let parent = self
                .target
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            File::open(parent)
                .and_then(|dir| dir.sync_all())
                .map_err(|_| AppError::io("文本已替换，但目录同步失败，请核对磁盘状态"))?;
        }
        Ok(())
    }
}
