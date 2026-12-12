//! 4 大异步 TTS 合成引擎（豆包 3.0 / Fish Audio / 阿里百炼 Qwen TTS / 自定义 OpenAI 兼容 TTS）。
//!
//! 放宽静音修剪至 -48dB（杜绝吞字截断），并为 1~3 字角色短反应音（如“啊？”）加时长防拖尾保护。

use super::render_job::CheckedCommand;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::audiobook::catalog::find_media_binary;
use crate::response::{AppError, AppResult};
use crate::security::audio_config::ResolvedAudioCreds;
use crate::security::role_config::build_routed_http_client;

static REQ_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_request_id() -> String {
    let seq = REQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let ts = chrono::Utc::now().timestamp_millis();
    format!("nw-{ts:x}-{seq:06x}")
}

/// 探测音频文件精确时长（毫秒）。
pub fn probe_duration_ms(audio_path: &Path) -> AppResult<u64> {
    let ffprobe = find_media_binary("ffprobe").ok_or_else(|| {
        AppError::io("未检测到 ffprobe，请先安装 ffmpeg（例如 brew install ffmpeg）")
    })?;
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_type:format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(audio_path)
        .checked_output()
        .map_err(|e| AppError::io(format!("执行 ffprobe 失败: {e}")))?;
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let secs = raw
        .lines()
        .find_map(|v| v.parse::<f64>().ok())
        .filter(|s| {
            out.status.success() && raw.lines().any(|v| v == "audio") && s.is_finite() && *s > 0.0
        })
        .ok_or_else(|| AppError::io("无法确认有效音频时长"))?;
    Ok(((secs * 1000.0).round() as u64).max(80))
}

/// 轻柔修剪首尾纯死静（-48dB + 100ms 尾音缓冲，彻底杜绝吞字截断）；短反应音自动限时防拖长。
pub fn trim_dead_silence(audio_path: &Path, is_micro_reaction: bool) -> AppResult<()> {
    let Some(ffmpeg) = find_media_binary("ffmpeg") else {
        return Ok(());
    };
    let af = if is_micro_reaction {
        "silenceremove=start_periods=1:start_silence=0.02:start_threshold=-46dB,atrim=0:0.78,afade=t=out:st=0.62:d=0.16".to_string()
    } else {
        "silenceremove=start_periods=1:start_silence=0.04:start_threshold=-48dB,areverse,silenceremove=start_periods=1:start_silence=0.10:start_threshold=-48dB,areverse".to_string()
    };
    let trimmed = audio_path.with_extension("trim.mp3");
    if let Ok(out) = Command::new(ffmpeg)
        .args(["-y", "-i"])
        .arg(audio_path)
        .args(["-af", &af, "-c:a", "libmp3lame", "-b:a", "192k"])
        .arg(&trimmed)
        .checked_output()
    {
        if out.status.success()
            && fs::metadata(&trimmed).is_ok_and(|m| m.len() > 800)
            && super::stream::cached(&trimmed)
        {
            fs::rename(&trimmed, audio_path).map_err(|e| AppError::io(e.to_string()))?;
        }
    }
    let _ = fs::remove_file(&trimmed);
    Ok(())
}

/// 1) 火山豆包 Seed-TTS 3.0 流式合成（国内直连自动绕过代理）。
pub async fn synthesize_doubao_v3(
    creds: &ResolvedAudioCreds,
    voice_id: &str,
    text: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    if creds.volcengine_api_key.trim().is_empty() {
        return Err(AppError::creds(
            "未配置豆包 Seed-TTS 3.0 Key，请在「模型密钥 → 有声与盲听」填入",
        ));
    }
    let vid = if voice_id.trim().is_empty() {
        "multi_male_m191_v3_uranus_bigtts"
    } else {
        voice_id.trim()
    };
    let url = format!(
        "{}/{vid}/streaming",
        creds.volcengine_base_url.trim_end_matches('/')
    );
    let client = build_routed_http_client(&creds.workspace_root, &url, 40, None)?;
    let resp = client
        .post(&url)
        .header("X-Api-Key", creds.volcengine_api_key.trim())
        .header("Content-Type", "application/json")
        .header("X-Api-Request-Id", next_request_id())
        .json(&json!({"model_id": creds.volcengine_model, "text": text}))
        .send()
        .await
        .map_err(|e| AppError::llm(format!("豆包 Seed-TTS 3.0 网络请求失败: {e}")))?;
    super::stream::receive(resp, out_mp3, true, text).await
}

/// 2) Fish Audio `/v1/tts`（支持全局代理 + 预设或自定义 Model ID）。
pub async fn synthesize_fish_audio(
    creds: &ResolvedAudioCreds,
    model_override: &str,
    proxy_override: &str,
    text: &str,
    reference_id: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    if creds.fish_audio_api_key.trim().is_empty() {
        return Err(AppError::creds(
            "未配置 Fish Audio API Key，请在「模型密钥 → 有声与盲听」填入",
        ));
    }
    let model = if model_override.trim().is_empty() {
        creds.fish_audio_model.trim()
    } else {
        model_override.trim()
    };
    let url = format!("{}/v1/tts", creds.fish_audio_base_url.trim_end_matches('/'));
    let eff_proxy = if proxy_override.trim().is_empty() {
        &creds.fish_audio_proxy
    } else {
        proxy_override.trim()
    };
    let client = build_routed_http_client(&creds.workspace_root, &url, 35, Some(eff_proxy))?;
    let mut payload = json!({"text": text, "format": "mp3", "latency": "normal"});
    if !reference_id.trim().is_empty() {
        payload["reference_id"] = Value::String(reference_id.trim().to_string());
    }
    let resp = client
        .post(&url)
        .bearer_auth(creds.fish_audio_api_key.trim())
        .header("Content-Type", "application/json")
        .header("model", model)
        .json(&payload)
        .send()
        .await
        .map_err(|e| AppError::llm(format!("Fish Audio ({model}) 连接失败（可在「模型密钥 → 全局代理」填如 http://127.0.0.1:7897）: {e}")))?;
    super::stream::receive(resp, out_mp3, false, text).await
}

/// 3) 阿里百炼 Qwen TTS（OpenAI 兼容 `/audio/speech`）。
pub async fn synthesize_qwen_tts(
    creds: &ResolvedAudioCreds,
    voice_id: &str,
    text: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    if creds.qwen_tts_api_key.trim().is_empty() {
        return Err(AppError::creds(
            "未配置阿里百炼 Qwen TTS API Key，请在「模型密钥 → 有声与盲听」填入",
        ));
    }
    let vid = if voice_id.trim().is_empty() {
        "longanlufeng"
    } else {
        voice_id.trim()
    };
    let url = format!(
        "{}/audio/speech",
        creds.qwen_tts_base_url.trim_end_matches('/')
    );
    let client = build_routed_http_client(&creds.workspace_root, &url, 40, None)?;
    let resp = client
        .post(&url)
        .bearer_auth(creds.qwen_tts_api_key.trim())
        .json(&json!({"model": creds.qwen_tts_model, "input": text, "voice": vid, "response_format": "mp3"}))
        .send()
        .await
        .map_err(|e| AppError::llm(format!("Qwen TTS 网络请求失败: {e}")))?;
    super::stream::receive(resp, out_mp3, false, text).await
}

/// 4) 通用自定义 OpenAI `/v1/audio/speech` 兼容 TTS（支持 OpenAI / 硅基流动 / 本地 CosyVoice / IndexTTS / Kokoro）。
pub async fn synthesize_custom_openai_tts(
    creds: &ResolvedAudioCreds,
    voice_id: &str,
    text: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    if creds.custom_tts_base_url.trim().is_empty() {
        return Err(AppError::creds(
            "未配置自定义 TTS 接口地址（Base URL），请在「模型密钥 → 有声与盲听」填入",
        ));
    }
    let base = creds.custom_tts_base_url.trim().trim_end_matches('/');
    let url = if base.ends_with("/audio/speech") {
        base.to_string()
    } else {
        format!("{base}/audio/speech")
    };
    let vid = if voice_id.trim().is_empty() {
        creds.custom_tts_voice.trim()
    } else {
        voice_id.trim()
    };
    let client = build_routed_http_client(&creds.workspace_root, &url, 45, None)?;
    let mut req = client.post(&url).json(&json!({
        "model": creds.custom_tts_model,
        "input": text,
        "voice": if vid.is_empty() { "alloy" } else { vid },
        "response_format": "mp3"
    }));
    if !creds.custom_tts_api_key.trim().is_empty() {
        req = req.bearer_auth(creds.custom_tts_api_key.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| AppError::llm(format!("自定义 TTS 连接失败: {e}")))?;
    super::stream::receive(resp, out_mp3, false, text).await
}

/// 统一单句合成入口，分发给 4 大 TTS 引擎。
pub async fn synthesize_line(
    provider: &str,
    creds: &ResolvedAudioCreds,
    fish_model_override: &str,
    proxy_override: &str,
    voice_id: &str,
    tts_text: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    match provider {
        "fish" => {
            synthesize_fish_audio(
                creds,
                fish_model_override,
                proxy_override,
                tts_text,
                voice_id,
                out_mp3,
            )
            .await
        }
        "qwen" => synthesize_qwen_tts(creds, voice_id, tts_text, out_mp3).await,
        "custom" => synthesize_custom_openai_tts(creds, voice_id, tts_text, out_mp3).await,
        _ => synthesize_doubao_v3(creds, voice_id, tts_text, out_mp3).await,
    }
}
