//! 单句合成响应只在受控暂存目录内写入，完整读取、检查并修剪后才能替换缓存。
use super::{
    publication::Stage,
    render_job,
    tts_clients::{probe_duration_ms, trim_dead_silence},
};
use crate::response::{AppError, AppResult};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
const LIMIT: usize = 32 * 1024 * 1024;
const RECORD: usize = 4 * 1024 * 1024;

fn io(e: std::io::Error) -> AppError {
    AppError::io(e.to_string())
}
fn bad() -> AppError {
    AppError::llm("合成音频响应不完整、格式无效或超过上限")
}
pub(crate) fn small(path: &Path, limit: usize) -> AppResult<Vec<u8>> {
    let mut bytes = Vec::new();
    crate::file_job::Meter(File::open(path).map_err(io)?)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > limit {
        return Err(bad());
    }
    Ok(bytes)
}

pub(crate) fn cached(path: &Path) -> bool {
    if !fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file() && (500..=LIMIT as u64).contains(&m.len()))
    {
        return false;
    }
    if super::catalog::find_media_binary("ffprobe").is_some() {
        return probe_duration_ms(path).is_ok();
    }
    let mut header = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && (header.starts_with(b"ID3")
            || (header[0] == 255 && header[1] & 224 == 224)
            || &header == b"RIFF"
            || &header == b"OggS"
            || &header == b"fLaC")
}

fn line(record: &[u8], out: &mut impl Write) -> AppResult<()> {
    let s = std::str::from_utf8(record).map_err(|_| bad())?.trim();
    let s = s.strip_prefix("data:").unwrap_or(s).trim();
    if s.is_empty() || s == "[DONE]" {
        return Ok(());
    }
    let json: serde_json::Value = serde_json::from_str(s).map_err(|_| bad())?;
    if json.get("error").is_some_and(|v| !v.is_null())
        || json["code"]
            .as_i64()
            .is_some_and(|n| !matches!(n, 0 | 20000000..=20000001))
    {
        return Err(bad());
    }
    if let Some(audio) = json.get("audio").filter(|v| !v.is_null()) {
        let bytes = STANDARD
            .decode(audio.as_str().ok_or_else(bad)?)
            .map_err(|_| bad())?;
        out.write_all(&bytes).map_err(io)?;
    }
    Ok(())
}
fn feed(pending: &mut Vec<u8>, chunk: &[u8], out: &mut impl Write) -> AppResult<()> {
    for part in chunk.split_inclusive(|&b| b == b'\n') {
        if pending.len() + part.len() > RECORD {
            return Err(bad());
        }
        pending.extend_from_slice(part);
        if pending.last() == Some(&b'\n') {
            line(pending, out)?;
            pending.clear();
        }
    }
    Ok(())
}

pub(super) async fn receive(
    mut resp: reqwest::Response,
    path: &Path,
    doubao: bool,
    text: &str,
) -> AppResult<()> {
    if !resp.status().is_success() {
        return Err(AppError::llm(format!(
            "语音服务请求失败 HTTP {}",
            resp.status().as_u16()
        )));
    }
    let limit = if doubao { LIMIT * 2 } else { LIMIT };
    if resp.content_length().is_some_and(|len| len > limit as u64) {
        return Err(bad());
    }
    let stage = Stage::new(path)?;
    let tmp = stage.dir.join("voice.mp3");
    let mut file = File::create_new(&tmp).map_err(io)?;
    let mut pending = Vec::new();
    let mut left = limit;
    while let Some(chunk) = resp.chunk().await.map_err(|_| bad())? {
        render_job::check()?;
        left = left.checked_sub(chunk.len()).ok_or_else(bad)?;
        if doubao {
            feed(&mut pending, &chunk, &mut file)?;
        } else {
            file.write_all(&chunk).map_err(io)?;
        }
    }
    if !pending.is_empty() {
        line(&pending, &mut file)?;
    }
    file.sync_all().map_err(io)?;
    drop(file);
    let plain = text
        .chars()
        .filter(|c| !c.is_ascii_punctuation() && !c.is_whitespace())
        .count();
    finish(&tmp, path, plain <= 3 && !text.contains('['))
}

pub(super) fn finish(tmp: &Path, path: &Path, micro: bool) -> AppResult<()> {
    render_job::check()?;
    if !cached(tmp) {
        return Err(bad());
    }
    trim_dead_silence(tmp, micro)?;
    if !cached(tmp) {
        return Err(bad());
    }
    File::options()
        .write(true)
        .open(tmp)
        .and_then(|f| f.sync_all())
        .map_err(io)?;
    render_job::check()?;
    fs::rename(tmp, path).map_err(io)
}

pub(super) async fn binary(mut resp: reqwest::Response, target: &Path) -> AppResult<()> {
    let stage = Stage::new(target)?;
    let path = stage.dir.join("response");
    let mut file = File::create_new(&path).map_err(io)?;
    let mut remaining = LIMIT;
    while let Some(chunk) = resp.chunk().await.map_err(|_| bad())? {
        render_job::check()?;
        remaining = remaining.checked_sub(chunk.len()).ok_or_else(bad)?;
        file.write_all(&chunk).map_err(io)?;
    }
    if LIMIT - remaining < 400 {
        return Err(bad());
    }
    file.sync_all().map_err(io)?;
    drop(file);
    render_job::check()?;
    fs::rename(path, target).map_err(io)
}

pub(super) async fn bounded(mut resp: reqwest::Response) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| bad())? {
        render_job::check()?;
        if out.len() + chunk.len() > LIMIT {
            return Err(bad());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_response_boundaries_and_errors() {
        let mut pending = Vec::new();
        let mut out = Vec::new();
        for c in b"{\"audio\":\"YWJj\"}\n{\"audio\":\"ZGVm\"}\n".chunks(3) {
            feed(&mut pending, c, &mut out).unwrap();
        }
        assert_eq!(out, b"abcdef");
        assert!(line(br#"{"audio":"bad!"}"#, &mut out).is_err());
        assert!(line(br#"{"error":"quota"}"#, &mut out).is_err());
        assert!(feed(&mut pending, &vec![0; RECORD + 1], &mut out).is_err());
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires local FFmpeg and ffprobe"]
async fn synthetic_voice_mix_and_failed_replacement() {
    use super::super::audiobook::{AudiobookLine, AudiobookMixConfig};
    let root = Stage::new(&std::env::temp_dir().join("voice-fixture.mp3")).unwrap();
    let sample = root.dir.join("sine.mp3");
    let exe = super::catalog::find_media_binary("ffmpeg").unwrap();
    let done = std::process::Command::new(exe)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:duration=0.6",
            "-c:a",
            "libmp3lame",
        ])
        .arg(&sample)
        .status()
        .unwrap();
    assert!(done.success());
    let dst = root.dir.join("cached.mp3");
    let response = |bytes: Vec<u8>| reqwest::Response::from(tauri::http::Response::new(bytes));
    receive(
        response(fs::read(sample).unwrap()),
        &dst,
        false,
        "合成示例。",
    )
    .await
    .unwrap();
    let original = fs::read(&dst).unwrap();
    assert!(cached(&dst));
    assert!(receive(response(vec![0; 4096]), &dst, false, "合成示例。")
        .await
        .is_err());
    assert_eq!(fs::read(&dst).unwrap(), original);
    let line: AudiobookLine =
        serde_json::from_value(serde_json::json!({"speaker":"讲述者","text":"合成示例。"}))
            .unwrap();
    let target = root.dir.join("ch_001_custom.mp3");
    let stage = Stage::new(&target).unwrap();
    let result = super::mixer::render_audiobook_mix(
        &[dst],
        &[line],
        None,
        &[],
        &AudiobookMixConfig::default(),
        &stage.mix(),
    )
    .unwrap();
    assert!(result.final_duration_sec > 0.4);
    stage
        .publish(
            &target,
            Some(&serde_json::json!({"durationSec":result.final_duration_sec})),
        )
        .unwrap();
    assert_eq!(
        fs::read(target).unwrap(),
        fs::read(root.dir.join("latest.mp3")).unwrap()
    );
    assert!(fs::read_dir(&root.dir).unwrap().all(|f| !f
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".nw-audio-")));
}
