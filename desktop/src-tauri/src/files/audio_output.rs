//! 导入音频只替换已写完的同目录暂存。FFmpeg 没有最终文件的写入路径。
use super::{
    archive_media::inside,
    verified_output::{copy_verified, PendingFile},
};
use crate::response::{AppError, AppResult};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) fn promote(root: &Path, source: &Path, dest: &Path, name: &str) -> AppResult<()> {
    let input = inside(root, source)?.ok_or_else(|| AppError::not_found("找不到该音乐文件"))?;
    copy_verified(&input, dest, Path::new(name))
}

fn prepare(target: &Path, bytes: &[u8]) -> AppResult<PendingFile> {
    let (stage, mut output) = PendingFile::open(target)?;
    output
        .write_all(bytes)
        .and_then(|_| output.sync_all())
        .map_err(|_| AppError::io("无法完整保存音频，原文件未替换"))?;
    Ok(stage)
}

pub(crate) fn save(target: &Path, bytes: &[u8]) -> AppResult<()> {
    prepare(target, bytes)?.replace(target)
}

fn convert(binary: &Path, input: &Path, output: fs::File) -> AppResult<bool> {
    let mut child = match Command::new(binary)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(input)
        .args([
            "-vn",
            "-map_metadata",
            "-1",
            "-af",
            "atrim=0:6.0,loudnorm=I=-16:TP=-1.5:LRA=9",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-b:a",
            "96k",
            "-f",
            "mp3",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(output)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Ok(false),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) if start.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(30))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::io("音效转码超时或进程异常，未替换音效"));
            }
        }
    }
}

pub(crate) fn save_effect(
    dir: &Path,
    name: &str,
    ext: &str,
    bytes: &[u8],
    binary: Option<&Path>,
) -> AppResult<String> {
    if name.is_empty()
        || name.contains(['/', '\\', ':'])
        || !ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(AppError::invalid("无效的音效文件名"));
    }
    let original = format!("{name}.{ext}");
    let fallback = dir.join(&original);
    let raw = prepare(&fallback, bytes)?;
    if let Some(binary) = binary {
        let mp3 = format!("{name}.mp3");
        let final_path = dir.join(&mp3);
        let (stage, writer) = PendingFile::open(&final_path)?;
        if convert(binary, raw.staged_path()?, writer)? {
            let size = fs::metadata(stage.staged_path()?)
                .map_err(|_| AppError::io("无法核对转码结果"))?
                .len();
            if size == 0 {
                return Err(AppError::io("音效转码没有生成数据"));
            }
            stage.replace(&final_path)?;
            return Ok(mp3);
        }
        // 无法解码时兼容旧版原格式导入，但不能用失败的输入替换已有成品。
        if fallback
            .try_exists()
            .map_err(|_| AppError::io("无法核对原音效"))?
        {
            return Err(AppError::io("音效转码失败，已保留原文件"));
        }
    }
    raw.replace(&fallback)?;
    Ok(original)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasher, Hasher, RandomState};
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn temp() -> Temp {
        let p = std::env::temp_dir().join(format!(
            "nw-audio-test-{:x}",
            RandomState::new().build_hasher().finish()
        ));
        fs::create_dir(&p).unwrap();
        Temp(p)
    }
    #[test]
    fn failed_transcode_preserves_prior_mp3_and_unrelated_raw_file() {
        let root = temp();
        let dir = &root.0;
        let dst = dir.join("clip.mp3");
        let other = dir.join("_clip.raw.mp3");
        fs::write(&other, b"keep").unwrap();
        fs::write(&dst, b"prior").unwrap();
        assert!(save_effect(dir, "clip", "mp3", b"bad", Some(&dir.join("absent"))).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"prior");
        assert_eq!(fs::read(other).unwrap(), b"keep");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        assert_eq!(
            save_effect(dir, "clip", "wav", b"original", None).unwrap(),
            "clip.wav"
        );
        assert_eq!(fs::read(dir.join("clip.wav")).unwrap(), b"original");
    }
    #[test]
    fn music_copy_stays_in_project_and_readback_matches() {
        let root = temp();
        let dir = root.0.join("book");
        fs::create_dir(&dir).unwrap();
        let src = dir.join("song.wav");
        let data = vec![45; 384123];
        save(&src, &data).unwrap();
        promote(&dir, &src, &root.0, "mix.wav").unwrap();
        let dst = root.0.join("mix.wav");
        assert_eq!(fs::read(&dst).unwrap(), data);
        assert!(promote(&dir, &dst, &dir, "mix.wav").is_err());
        assert!(promote(&dir, &src, &root.0, "../mix.wav").is_err());
    }

    #[test]
    fn invalid_tag_or_damaged_voice_list_does_not_replace_user_files() {
        use crate::audiobook::saved_voices::{delete_saved_voice, import_bgm_file_to_library};
        use base64::Engine;
        let root = temp();
        let voice = root.0.join("saved_audiobook_voices.json");
        fs::write(&voice, b"broken").unwrap();
        assert!(delete_saved_voice(&root.0, "a", "b").is_err());
        assert_eq!(fs::read(&voice).unwrap(), b"broken");
        let data = base64::engine::general_purpose::STANDARD.encode(vec![7; 2000]);
        let lib = root.0.join("library");
        assert!(import_bgm_file_to_library(&lib, "clip.mp3", "../tag", &data).is_err());
        assert!(!root.0.join("tag_clip.mp3").exists());
        let path = import_bgm_file_to_library(&lib, "clip.mp3", "tag", &data).unwrap();
        assert_eq!(fs::read(path).unwrap(), vec![7; 2000]);
    }

    #[test]
    #[ignore = "Uses an installed FFmpeg with synthetic input"]
    fn synthetic_sfx_preserves_previous_conversion_on_failure() {
        let root = temp();
        let ffmpeg = crate::audiobook::catalog::find_media_binary("ffmpeg").unwrap();
        let input = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=330:duration=1",
                "-f",
                "wav",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(input.status.success());
        let dir = &root.0;
        assert_eq!(
            save_effect(dir, "clip", "wav", &input.stdout, Some(&ffmpeg)).unwrap(),
            "clip.mp3"
        );
        let path = dir.join("clip.mp3");
        let previous = fs::read(&path).unwrap();
        assert!(previous.len() > 1024);
        assert!(Command::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-f", "null", "-"])
            .status()
            .unwrap()
            .success());
        assert!(save_effect(dir, "clip", "mp3", b"broken", Some(&ffmpeg)).is_err());
        assert_eq!(fs::read(&path).unwrap(), previous);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}
