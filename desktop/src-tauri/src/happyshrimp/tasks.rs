//! HappyShrimp 任务轮询（`cli/generation/batch-get`）、历史列表（`generation/list-mine`）与安全下载落盘。
//!
//! 安全不变量：`song/download` 仅允许下载 `https://` 链接并禁用重定向，完成后直接写入项目 `drama/music/`。

use base64::Engine;
use serde_json::{json, Map, Value};
use std::path::Path;
use tokio::time::{sleep, Duration, Instant};

use crate::drama::music_gen::GeneratedMusicTrack;
use crate::happyshrimp::client::HappyShrimpClient;
use crate::happyshrimp::{
    hs_error, json_id_to_string, normalize_model_version, HappyShrimpDownloadSpec,
    HappyShrimpErrorKind, HappyShrimpGeneration, HappyShrimpHistoryPage, HappyShrimpSong,
};
use crate::novel::storage::utc_now_iso;
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

fn parse_songs(raw: &Value) -> Vec<HappyShrimpSong> {
    raw.get("songs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let song_id = s
                        .get("bizId")
                        .or_else(|| s.get("songId"))
                        .and_then(json_id_to_string)?;
                    Some(HappyShrimpSong {
                        song_id,
                        title: s.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                        status: s.get("status").and_then(Value::as_str).unwrap_or("UNKNOWN").to_string(),
                        duration_ms: s.get("durationMs").and_then(Value::as_u64),
                        model_version: s
                            .get("modelVersion")
                            .and_then(Value::as_str)
                            .and_then(normalize_model_version),
                        error_code: s.get("errorCode").and_then(json_id_to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 查询单个生成任务进度及 `songs[].bizId`。
pub async fn poll_generation(
    client: &HappyShrimpClient,
    generation_id: &str,
) -> AppResult<HappyShrimpGeneration> {
    let gid = generation_id.trim();
    if gid.is_empty() {
        return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "缺少 generationId。"));
    }
    let body = json!({ "generationIds": [gid] });
    let reply = client
        .call_authed("cli/generation/batch-get", Some(&body), false)
        .await?;
    let found = reply
        .data
        .get("generations")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|g| g.get("generationId").and_then(json_id_to_string).as_deref() == Some(gid))
        });
    let Some(item) = found else {
        return Ok(HappyShrimpGeneration {
            generation_id: gid.to_string(),
            status: "NOT_RETURNED".into(),
            batch_size: 0,
            title: None,
            gmt_created: None,
            all_settled: Some(true),
            error_code: None,
            trace_id: reply.trace_id,
            song_ids: Vec::new(),
            songs: Vec::new(),
        });
    };
    let songs = parse_songs(item);
    let song_ids = songs.iter().map(|s| s.song_id.clone()).collect();
    Ok(HappyShrimpGeneration {
        generation_id: gid.to_string(),
        status: item.get("status").and_then(Value::as_str).unwrap_or("UNKNOWN").to_string(),
        batch_size: item
            .get("batchSize")
            .and_then(Value::as_u64)
            .map(|v| v as u32)
            .unwrap_or(songs.len() as u32),
        title: item.get("title").and_then(Value::as_str).map(String::from),
        gmt_created: item.get("gmtCreated").and_then(Value::as_str).map(String::from),
        all_settled: item.get("allSettled").and_then(Value::as_bool),
        error_code: item.get("errorCode").and_then(json_id_to_string),
        trace_id: item
            .get("traceId")
            .and_then(Value::as_str)
            .map(String::from)
            .or(reply.trace_id),
        song_ids,
        songs,
    })
}

/// 查询当前账号的云端生成历史（支持在 `SUBMIT_OUTCOME_UNKNOWN` 后人工核查）。
pub async fn list_history(
    client: &HappyShrimpClient,
    limit: u32,
    cursor: Option<&str>,
) -> AppResult<HappyShrimpHistoryPage> {
    let mut body = Map::new();
    body.insert("limit".into(), json!(limit.clamp(1, 50)));
    body.insert("status".into(), json!("ALL"));
    if let Some(c) = cursor.map(str::trim).filter(|s| !s.is_empty()) {
        body.insert("cursor".into(), json!(c));
    }
    let reply = client
        .call_authed("generation/list-mine", Some(&Value::Object(body)), false)
        .await?;
    let items = reply
        .data
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let generation_id = item.get("generationId").and_then(json_id_to_string)?;
                    let songs = parse_songs(item);
                    let song_ids: Vec<String> = item
                        .get("songIds")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(json_id_to_string).collect())
                        .unwrap_or_else(|| songs.iter().map(|s| s.song_id.clone()).collect());
                    Some(HappyShrimpGeneration {
                        generation_id,
                        status: item.get("status").and_then(Value::as_str).unwrap_or("UNKNOWN").to_string(),
                        batch_size: item
                            .get("batchSize")
                            .and_then(Value::as_u64)
                            .map(|v| v as u32)
                            .unwrap_or(song_ids.len() as u32),
                        title: item.get("title").and_then(Value::as_str).map(String::from),
                        gmt_created: item.get("gmtCreated").and_then(Value::as_str).map(String::from),
                        all_settled: None,
                        error_code: None,
                        trace_id: None,
                        song_ids,
                        songs,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(HappyShrimpHistoryPage {
        items,
        next_cursor: reply.data.get("nextCursor").and_then(Value::as_str).map(String::from),
    })
}

/// 轮询 `song/download` 直至 `READY`，仅允许下载 `https://` 链接并保存到项目 `drama/music/`。
pub async fn download_song_to_project(
    client: &HappyShrimpClient,
    workspace_root: &Path,
    slug: &str,
    track_id: &str,
    title: &str,
    song_id: &str,
    format: &str,
    timeout_secs: u64,
) -> AppResult<GeneratedMusicTrack> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let fmt = match format.trim().to_ascii_uppercase().as_str() {
        "WAV" => "WAV",
        "LRC" => "LRC",
        _ => "MP3",
    };
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.clamp(5, 300));
    let mut bytes = Vec::new();
    for url_attempt in 0..2 {
        let spec = poll_download_ready(client, song_id, fmt, deadline).await?;
        let url = spec.url.ok_or_else(|| {
            hs_error(HappyShrimpErrorKind::DownloadFailed, "下载接口未返回音频链接。")
        })?;
        validate_download_url(client, &url)?;
        let http = client.build_http_client(&url, 120)?;
        let resp = http
            .get(&url)
            .send()
            .await
            .map_err(|e| hs_error(HappyShrimpErrorKind::DownloadFailed, format!("下载音频文件失败: {e}")))?;
        let status = resp.status().as_u16();
        if url_attempt == 0 && (status == 401 || status == 403) {
            continue;
        }
        if !resp.status().is_success() {
            return Err(hs_error(
                HappyShrimpErrorKind::DownloadFailed,
                format!("下载音频文件失败（HTTP {status}）。"),
            ));
        }
        bytes = resp
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| hs_error(HappyShrimpErrorKind::DownloadFailed, format!("读取下载内容失败: {e}")))?;
        break;
    }
    if bytes.is_empty() {
        return Err(hs_error(HappyShrimpErrorKind::DownloadFailed, "下载到的音频文件为空。"));
    }

    let ext = if fmt == "LRC" {
        "lrc"
    } else if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" {
        "wav"
    } else {
        "mp3"
    };
    let stem: String = track_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    let safe_stem = if stem.trim_matches('_').is_empty() {
        format!("hs_{song_id}")
    } else {
        stem.trim_matches('_').to_string()
    };
    let file_name = crate::drama::music_versions::save(&proj_dir, &safe_stem, ext, &bytes, title, "HappyShrimp")?;
    let mime = if ext == "wav" { "audio/wav" } else { "audio/mpeg" };
    let data_url = if ext == "lrc" {
        None
    } else {
        Some(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        ))
    };
    Ok(GeneratedMusicTrack {
        track_id: safe_stem.clone(),
        title: if title.trim().is_empty() { safe_stem } else { title.trim().to_string() },
        file_name: file_name.clone(),
        rel_path: format!("drama/music/{file_name}"),
        engine_label: format!("HappyShrimp ({})", client.region().as_str()),
        family: "happyshrimp".into(),
        size_bytes: bytes.len() as u64,
        compiled_prompt: None,
        audio_data_url: data_url,
        created_at: utc_now_iso(),
    })
}

async fn poll_download_ready(
    client: &HappyShrimpClient,
    song_id: &str,
    format: &str,
    deadline: Instant,
) -> AppResult<HappyShrimpDownloadSpec> {
    let body = json!({ "songId": song_id.trim(), "format": format });
    loop {
        let reply = client.call_authed("song/download", Some(&body), true).await?;
        let status = reply.data.get("status").and_then(Value::as_str).unwrap_or("").to_string();
        if status == "READY" {
            return Ok(HappyShrimpDownloadSpec {
                song_id: song_id.to_string(),
                status,
                url: reply.data.get("url").and_then(Value::as_str).map(String::from),
                failure_code: reply.data.get("failureCode").and_then(Value::as_str).map(String::from),
            });
        }
        if status == "PROCESSING" {
            if Instant::now() >= deadline {
                return Err(hs_error(HappyShrimpErrorKind::DownloadFailed, "音频转码处理超时，请稍后重试下载。"));
            }
            sleep(Duration::from_secs(2)).await;
            continue;
        }
        let failure = reply.data.get("failureCode").and_then(Value::as_str).unwrap_or("UNKNOWN");
        return Err(hs_error(
            HappyShrimpErrorKind::DownloadFailed,
            format!("获取下载地址失败（status={status}, code={failure}）。"),
        ));
    }
}

fn validate_download_url(_client: &HappyShrimpClient, url: &str) -> AppResult<()> {
    if url.starts_with("https://") {
        return Ok(());
    }
    #[cfg(test)]
    if _client.allow_loopback_http_download && url.starts_with("http://127.0.0.1:") {
        return Ok(());
    }
    Err(hs_error(HappyShrimpErrorKind::DownloadFailed, "安全策略拒绝下载非 HTTPS 音频链接。"))
}
