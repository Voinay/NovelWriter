//! 媒体计划仅保存文件身份、长度和摘要。写每个包时重新校验实际送入 tar 的内容。
use crate::file_job::{checkpoint, Meter};
use crate::response::{AppError, AppResult};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn io_error(e: io::Error) -> AppError {
    AppError::io(format!("读取归档媒体失败: {e}"))
}
fn changed() -> AppError {
    AppError::archive("归档媒体已更改，请重新导出")
}

#[derive(Clone, PartialEq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl Stamp {
    fn from_meta(m: Metadata) -> AppResult<Self> {
        if !m.is_file() {
            return Err(changed());
        }
        Ok(Self {
            len: m.len(),
            modified: m.modified().ok(),
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (m.dev(), m.ino())
            },
        })
    }
}

#[derive(Clone)]
pub(super) struct Candidate {
    path: PathBuf,
    stamp: Stamp,
}

impl Candidate {
    // 未绑定、缺失、空文件和超限条目维持原有跳过语义。读取出错不能发布残缺包。
    pub(super) fn inspect(root: &Path, path: &Path, max: u64) -> AppResult<Option<Self>> {
        let Some(path) = inside(root, path)? else {
            return Ok(None);
        };
        let meta = fs::symlink_metadata(&path).map_err(io_error)?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > max {
            return Ok(None);
        }
        Ok(Some(Self {
            path,
            stamp: Stamp::from_meta(meta)?,
        }))
    }
    fn verify(&self, file: &File) -> AppResult<()> {
        if self.path.canonicalize().map_err(io_error)? != self.path
            || Stamp::from_meta(fs::symlink_metadata(&self.path).map_err(io_error)?)? != self.stamp
            || Stamp::from_meta(file.metadata().map_err(io_error)?)? != self.stamp
        {
            return Err(changed());
        }
        Ok(())
    }
    fn open(&self) -> AppResult<HashReader> {
        checkpoint(0, 0).map_err(AppError::io)?;
        if self.path.canonicalize().map_err(io_error)? != self.path
            || Stamp::from_meta(fs::symlink_metadata(&self.path).map_err(io_error)?)? != self.stamp
        {
            return Err(changed());
        }
        let file = File::open(&self.path).map_err(io_error)?;
        self.verify(&file)?;
        Ok(HashReader {
            file: Meter(file),
            left: self.stamp.len,
            hash: Sha256::new(),
        })
    }
    pub(super) fn plan(&self) -> AppResult<MediaSource> {
        let mut input = self.open()?;
        let mut buf = vec![0; 256 * 1024];
        while input.read(&mut buf).map_err(io_error)? != 0 {}
        Ok(MediaSource {
            candidate: self.clone(),
            digest: input.finish(self)?,
        })
    }
}

struct HashReader {
    file: Meter<File>,
    left: u64,
    hash: Sha256,
}

impl Read for HashReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let limit = (buf.len() as u64).min(self.left) as usize;
        if limit == 0 {
            return Ok(0);
        }
        let n = self.file.read(&mut buf[..limit])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "归档媒体被截断",
            ));
        }
        self.hash.update(&buf[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}

impl HashReader {
    fn finish(mut self, candidate: &Candidate) -> AppResult<String> {
        if self.left != 0 || self.file.read(&mut [0]).map_err(io_error)? != 0 {
            return Err(changed());
        }
        candidate.verify(&self.file.0)?;
        Ok(format!("{:x}", self.hash.finalize()))
    }
}

#[derive(Clone)]
pub struct MediaSource {
    candidate: Candidate,
    digest: String,
}
impl MediaSource {
    /// 只探测已通过项目范围与文件身份检查的本地音频，不接受来自前端的路径。
    pub(super) fn audio_duration_ms(&self) -> AppResult<u64> {
        let file = self.candidate.open()?;
        let duration = crate::audiobook::tts_clients::probe_duration_ms(&self.candidate.path)?;
        self.candidate.verify(&file.file.0)?;
        Ok(duration)
    }

    pub(super) fn plan(root: &Path, path: &Path, max: u64) -> AppResult<Option<Self>> {
        Candidate::inspect(root, path, max)?
            .map(|c| c.plan())
            .transpose()
    }
    pub(super) fn len(&self) -> u64 {
        self.candidate.stamp.len
    }
    pub(super) fn sha256(&self) -> &str {
        &self.digest
    }
    pub(super) fn verify_unchanged(&self) -> AppResult<()> {
        let mut reader = self.candidate.open()?;
        io::copy(&mut reader, &mut io::sink()).map_err(io_error)?;
        if reader.finish(&self.candidate)? != self.digest {
            return Err(changed());
        }
        Ok(())
    }
    pub(super) fn append<W: Write>(&self, tar: &mut tar::Builder<W>, path: &str) -> AppResult<()> {
        checkpoint(0, 1).map_err(AppError::io)?;
        let mut reader = self.candidate.open()?;
        let mut header = tar::Header::new_gnu();
        header.set_size(self.len());
        header.set_mode(0o644);
        header.set_mtime(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        );
        header.set_cksum();
        tar.append_data(&mut header, path, &mut reader)
            .map_err(|e| AppError::archive(format!("写入归档媒体 '{path}' 失败: {e}")))?;
        if reader.finish(&self.candidate)? != self.digest {
            return Err(changed());
        }
        Ok(())
    }
}

pub enum Payload {
    Text(Vec<u8>),
    Media(MediaSource),
}
impl Payload {
    /// 写入全新原生工程。每次从源文件重新核对身份、长度与摘要。
    pub(super) fn write_native(&self, mut out: File) -> AppResult<()> {
        match self {
            Self::Text(bytes) => out.write_all(bytes).map_err(io_error)?,
            Self::Media(source) => {
                let mut reader = source.candidate.open()?;
                let n = io::copy(&mut reader, &mut out).map_err(io_error)?;
                if n != source.len() || reader.finish(&source.candidate)? != source.digest {
                    return Err(changed());
                }
            }
        }
        out.sync_all().map_err(io_error)
    }
    pub(super) fn len(&self) -> u64 {
        match self {
            Self::Text(v) => v.len() as u64,
            Self::Media(m) => m.len(),
        }
    }
    pub(super) fn sha256(&self) -> String {
        match self {
            Self::Text(v) => format!("{:x}", Sha256::digest(v)),
            Self::Media(m) => m.digest.clone(),
        }
    }
    pub(super) fn append<W: Write>(&self, tar: &mut tar::Builder<W>, path: &str) -> AppResult<()> {
        match self {
            Self::Text(v) => super::archive_assets::append_tar_bytes(tar, path, v),
            Self::Media(m) => m.append(tar, path),
        }
    }
}

pub(super) fn inside(root: &Path, path: &Path) -> AppResult<Option<PathBuf>> {
    checkpoint(0, 0).map_err(AppError::io)?;
    let path = match path.canonicalize() {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(e)),
    };
    Ok(path
        .starts_with(root.canonicalize().map_err(io_error)?)
        .then_some(path))
}

pub(super) fn entries(root: &Path, dir: &Path) -> AppResult<Option<fs::ReadDir>> {
    inside(root, dir)?
        .map(|p| fs::read_dir(p).map_err(io_error))
        .transpose()
}

#[cfg(test)]
mod tests;
