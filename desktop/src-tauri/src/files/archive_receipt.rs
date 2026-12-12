//! 手动导出发布后的只读核验。不能因回执失败重发归档或改写版本记录。

use crate::response::{AppError, AppResult};
use sha2::{Digest, Sha256};
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

const CHUNK: usize = 64 * 1024;

fn uncertain(reason: &str) -> AppError {
    AppError::io(format!(
        "AI Canvas 项目包已发布，但无法确认导出回执（{reason}）。请保留导出文件并检查存储状态。"
    ))
}

fn inspect(path: &Path) -> AppResult<Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| uncertain("无法读取文件信息"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(uncertain("文件是重解析点"));
        }
    }
    if !meta.is_file() || meta.len() == 0 {
        return Err(uncertain("归档不是非空普通文件"));
    }
    Ok(meta)
}

fn check_file(expected: &Metadata, actual: &Metadata) -> AppResult<()> {
    if !actual.is_file() || expected.len() != actual.len() {
        return Err(uncertain("归档类型或长度已变化"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (expected.dev(), expected.ino()) != (actual.dev(), actual.ino()) {
            return Err(uncertain("归档已被替换"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows 最后写入时间可能在写句柄关闭时才更新。
        if expected.creation_time() != actual.creation_time() {
            return Err(uncertain("归档创建时间已变化"));
        }
    }
    #[cfg(not(windows))]
    check_modified(expected, actual)?;
    Ok(())
}

fn check_modified(expected: &Metadata, actual: &Metadata) -> AppResult<()> {
    let unavailable = |_| uncertain("无法核对修改时间");
    if expected.modified().map_err(unavailable)? != actual.modified().map_err(unavailable)? {
        return Err(uncertain("归档修改时间已变化"));
    }
    Ok(())
}

fn digest(mut reader: impl Read, expected: u64) -> AppResult<String> {
    let mut remaining = expected;
    let mut hash = Sha256::new();
    let mut buf = [0_u8; CHUNK];
    loop {
        match reader.read(&mut buf) {
            Ok(0) if remaining == 0 && expected > 0 => return Ok(format!("{:x}", hash.finalize())),
            Ok(0) => return Err(uncertain("项目包为空或提前结束")),
            Ok(n) => {
                remaining = remaining
                    .checked_sub(n as u64)
                    .ok_or_else(|| uncertain("项目包增长"))?;
                hash.update(&buf[..n]);
                crate::file_job::checkpoint(n, 0).map_err(AppError::io)?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(uncertain("项目包读取失败")),
        }
    }
}

/// 发布后复核写入时的文件信息、路径和实际读取的字节数。手动包不套用直连大小上限。
pub(super) fn measure(
    archive: &Path,
    written: &Metadata,
    assets: &Path,
) -> AppResult<(u64, u64, String)> {
    let before = inspect(archive)?;
    check_file(written, &before)?;
    let media = inspect(assets)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ，核验期间禁止写入和删除。
    }
    let file = options
        .open(archive)
        .map_err(|_| uncertain("无法打开项目包"))?;
    let verify = |meta: &Metadata| {
        check_file(&before, meta)?;
        #[cfg(windows)]
        check_modified(&before, meta)?;
        Ok::<(), AppError>(())
    };
    let stat = || {
        file.metadata()
            .map_err(|_| uncertain("无法核对已打开的项目包"))
    };
    verify(&stat()?)?;
    let sha = digest(&file, before.len())?;
    verify(&stat()?)?;
    verify(&inspect(archive)?)?;
    let after = inspect(assets)?;
    check_file(&media, &after)?;
    #[cfg(windows)]
    check_modified(&media, &after)?;
    Ok((before.len(), media.len(), sha))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn bounded_reads_allow_interruptions_and_partial_chunks() {
        struct Partial(bool, Cursor<Vec<u8>>);
        impl Read for Partial {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(buf.len() <= CHUNK);
                if !self.0 {
                    self.0 = true;
                    return Err(io::ErrorKind::Interrupted.into());
                }
                self.1.read(&mut buf[..997])
            }
        }
        let bytes = vec![0x58; 3 * CHUNK + 1];
        let expected = format!("{:x}", Sha256::digest(&bytes));
        let len = bytes.len() as u64;
        assert_eq!(
            digest(Partial(false, Cursor::new(bytes)), len).unwrap(),
            expected
        );
    }

    #[test]
    fn invalid_lengths_never_produce_a_receipt() {
        for (data, size) in [("", 0), ("a", 2), ("abc", 2)] {
            assert_eq!(digest(data.as_bytes(), size).unwrap_err().code, "io_error");
        }
    }

    #[test]
    fn late_read_failure_is_explicit_even_after_expected_bytes() {
        struct Denied;
        impl Read for Denied {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "private-path",
                ))
            }
        }
        let error = digest("abc".as_bytes().chain(Denied), 3).unwrap_err();
        assert_eq!(error.code, "io_error");
        assert!(error.message.contains("已发布"));
        assert!(!error.message.contains("private-path"));
    }

    #[test]
    fn missing_assets_and_replaced_archive_leave_published_files_alone() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let root = std::env::temp_dir().join(format!(
            "nw-receipt-{}-{}",
            std::process::id(),
            now.as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let archive = root.join("sample.aicanvas");
        let assets = root.join("sample.aicassets");
        fs::write(&archive, b"abc").unwrap();
        let written = archive.metadata().unwrap();
        assert!(measure(&archive, &written, &assets).is_err());
        fs::write(&assets, b"").unwrap();
        assert!(measure(&archive, &written, &assets).is_err());
        fs::write(&assets, b"media").unwrap();
        assert_eq!(measure(&archive, &written, &assets).unwrap().0, 3);
        let old = root.join("original");
        fs::rename(&archive, &old).unwrap();
        #[cfg(unix)]
        fs::write(&archive, b"def").unwrap();
        #[cfg(not(unix))]
        fs::write(&archive, b"longer").unwrap();
        assert!(measure(&archive, &written, &assets).is_err());
        assert_eq!(fs::read(&old).unwrap(), b"abc");
        assert!(archive.exists() && assets.exists());
        for file in [archive, old, assets] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
