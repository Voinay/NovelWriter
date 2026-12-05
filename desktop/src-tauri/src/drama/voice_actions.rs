//! 角色音色三通道交互动作 —— 在线捏新音色（Voice Design）、上传本地参考音频、全字段保存与实时试听。
//!
//! 职责边界：
//! 1. `design_voice_with_prompt`: 调用 MiniMax `/v1/voice_design` 从文字描述直接生成专属新音色并回写 `voice_id`；
//! 2. `upload_local_reference_audio`: 将用户选择的本地 `.mp3/.wav/.m4a` 安全存入 `drama/voices/` 并绑定角色；
//! 3. `save_voice_cast_doc` & `preview_character_voice`: 持久化全部声学微调并支持本地参考音频或 TTS 实时播放。

use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::drama::custom_voices::preview_custom_voice_sample;
use crate::drama::normalizer::{normalize_styled_assets, normalize_voice_cast};
use crate::drama::voice_catalog::infer_minimax_language_boost;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::build_http_client;
use crate::novel::storage::{atomic_write_json, read_json_opt};
use crate::response::{AppError, AppResult};
use crate::security::config::get_minimax_creds;
use crate::security::path_policy::resolve_project_dir;

/// 单文件参考音频大小上限（25 MiB）。
pub(crate) const MAX_AUDIO_UPLOAD_BYTES: usize = 25 * 1024 * 1024;

/// 试听或在线捏音色返回载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePreviewResult {
    pub character_name: String,
    pub voice_id: String,
    pub sample_line: String,
    pub audio_data_url: Option<String>,
    pub fallback_notice: Option<String>,
}

/// 原子保存用户在音色导演台编辑的整份 `voice_casting.json`。
pub fn save_voice_cast_doc(
    workspace_root: &Path,
    slug: &str,
    voice_cast: Value,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voice_cast)?;
    get_project_detail(workspace_root, slug)
}

/// 为指定角色上传绑定本地参考音频（`.mp3` / `.wav` / `.m4a`），存入 `projects/<slug>/drama/voices/`。
pub fn upload_local_reference_audio(
    workspace_root: &Path,
    slug: &str,
    character_name: &str,
    file_name: &str,
    base64_audio: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let lower = file_name.trim().to_ascii_lowercase();
    let (ext, mime) = if lower.ends_with(".wav") {
        ("wav", "audio/wav")
    } else if lower.ends_with(".m4a") {
        ("m4a", "audio/mp4")
    } else if lower.ends_with(".mp3") {
        ("mp3", "audio/mpeg")
    } else {
        return Err(AppError::invalid("参考音频仅支持 .mp3、.wav 或 .m4a 格式"));
    };

    let clean_b64 = base64_audio
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(base64_audio)
        .trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64)
        .map_err(|e| AppError::invalid(format!("音频 Base64 解码失败: {e}")))?;
    if bytes.is_empty() || bytes.len() > MAX_AUDIO_UPLOAD_BYTES {
        return Err(AppError::invalid("参考音频文件为空或超过 25MB 上限"));
    }

    let voices_dir = proj_dir.join("drama").join("voices");
    fs::create_dir_all(&voices_dir).map_err(|e| AppError::io(e.to_string()))?;

    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let cast_path = proj_dir.join("drama").join("voice_casting.json");
    let mut cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));

    let mut saved_rel = String::new();
    if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
        for (idx, item) in arr.iter_mut().enumerate() {
            let nm = item.get("name").and_then(Value::as_str).unwrap_or("");
            if nm == character_name {
                let cid = item
                    .get("character_id")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| format!("char-{:03}", idx + 1));
                let safe_id: String = cid
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                let target_name = format!("{safe_id}_ref.{ext}");
                let target_path = voices_dir.join(&target_name);
                fs::write(&target_path, &bytes).map_err(|e| AppError::io(e.to_string()))?;
                saved_rel = format!("drama/voices/{target_name}");
                item["local_reference_audio"] = json!({
                    "file_name": file_name,
                    "rel_path": saved_rel,
                    "mime_type": mime,
                    "size_bytes": bytes.len()
                });
                break;
            }
        }
    }

    if saved_rel.is_empty() {
        return Err(AppError::not_found(format!("未找到角色 '{character_name}'")));
    }
    atomic_write_json(&cast_path, &cast)?;
    get_project_detail(workspace_root, slug)
}

/// 使用角色的 `voice_design_prompt` 调用 MiniMax `/v1/voice_design` 在线创建全新专属音色。
pub async fn design_voice_with_prompt(
    workspace_root: &Path,
    slug: &str,
    character_name: &str,
    design_prompt: &str,
    preview_text: &str,
) -> AppResult<VoicePreviewResult> {
    if design_prompt.trim().is_empty() {
        return Err(AppError::invalid("捏音色提示词不能为空"));
    }
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let cast_path = proj_dir.join("drama").join("voice_casting.json");
    let mut cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));

    // 先保存用户编辑后的 voice_design_prompt
    if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
        for item in arr.iter_mut() {
            if item.get("name").and_then(Value::as_str) == Some(character_name) {
                item["voice_design_prompt"] = json!(design_prompt.trim());
            }
        }
    }
    atomic_write_json(&cast_path, &cast)?;

    let sample = if preview_text.trim().is_empty() {
        format!("你好，我是{character_name}，来听听这段专属于我的定制音色质感。")
    } else {
        preview_text.trim().to_string()
    };

    let Some((base_url, api_key)) = get_minimax_creds(workspace_root) else {
        return Ok(VoicePreviewResult {
            character_name: character_name.to_string(),
            voice_id: "pending-voice-design".into(),
            sample_line: sample,
            audio_data_url: None,
            fallback_notice: Some("已保存该角色的专属捏音色提示词！未配置 MINIMAX_API_KEY，你可直接复制该提示词前往 AI-Canvas「声音抽卡」或其他 TTS 工具生成，或在右上角填入密钥后在线捏音色。".into()),
        });
    };

    let custom_id = format!(
        "nw_{}_{}",
        slug.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect::<String>(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() % 100_000)
            .unwrap_or(1)
    );
    let client = build_http_client(30).map_err(AppError::io)?;
    let body = json!({
        "prompt": design_prompt.trim(),
        "preview_text": sample,
        "voice_id": custom_id
    });

    if let Ok(resp) = client.post(format!("{base_url}/v1/voice_design")).bearer_auth(&api_key).json(&body).send().await {
        if let Ok(val) = resp.json::<Value>().await {
            let returned_id = val.get("voice_id").and_then(Value::as_str).unwrap_or(&custom_id).to_string();
            let trial_hex = val.get("trial_audio").or_else(|| val.pointer("/data/audio")).and_then(Value::as_str);
            if let Some(hex_str) = trial_hex.and_then(decode_hex_bytes) {
                if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
                    for item in arr.iter_mut() {
                        if item.get("name").and_then(Value::as_str) == Some(character_name) {
                            item["minimax_speech_2_8"]["voice_id"] = json!(returned_id);
                            item["minimax_speech_2_8"]["voice_label"] = json!("✨ 在线定制捏脸音色");
                        }
                    }
                }
                atomic_write_json(&cast_path, &cast)?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(hex_str);
                return Ok(VoicePreviewResult {
                    character_name: character_name.to_string(),
                    voice_id: returned_id,
                    sample_line: sample,
                    audio_data_url: Some(format!("data:audio/mp3;base64,{b64}")),
                    fallback_notice: None,
                });
            }
        }
    }

    Ok(VoicePreviewResult {
        character_name: character_name.to_string(),
        voice_id: custom_id,
        sample_line: sample,
        audio_data_url: None,
        fallback_notice: Some("已保存捏音色提示词；当前网关暂不支持 /v1/voice_design 直连，可直接复制提示词或使用下方预设/上传参考音频。".into()),
    })
}

/// 播放角色已上传的本地参考音频或调用 MiniMax `speech-2.8-hd` 实时试听指定台词。
pub async fn preview_character_voice(
    workspace_root: &Path,
    slug: &str,
    character_name: &str,
    play_local_ref: bool,
    custom_line: Option<&str>,
) -> AppResult<VoicePreviewResult> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));

    let entry = cast
        .get("characters")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|c| c.get("name").and_then(Value::as_str) == Some(character_name)))
        .ok_or_else(|| AppError::not_found(format!("未找到角色 '{character_name}'")))?;

    if play_local_ref {
        if let Some(rel) = entry.pointer("/local_reference_audio/rel_path").and_then(Value::as_str) {
            let full = proj_dir.join(rel);
            if let Ok(bytes) = fs::read(&full) {
                let mime = entry.pointer("/local_reference_audio/mime_type").and_then(Value::as_str).unwrap_or("audio/mpeg");
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                return Ok(VoicePreviewResult {
                    character_name: character_name.to_string(),
                    voice_id: "local-reference".into(),
                    sample_line: format!("本地参考音频：{}", entry.pointer("/local_reference_audio/file_name").and_then(Value::as_str).unwrap_or(rel)),
                    audio_data_url: Some(format!("data:{mime};base64,{b64}")),
                    fallback_notice: None,
                });
            }
        }
    }

    let voice_id = entry.pointer("/minimax_speech_2_8/voice_id").and_then(Value::as_str).unwrap_or("male-qn-qingse").to_string();
    if voice_id.starts_with("local:") {
        return preview_custom_voice_sample(workspace_root, &voice_id);
    }
    let lang = entry
        .get("language_or_dialect")
        .or_else(|| entry.get("dialect_tag"))
        .and_then(Value::as_str)
        .unwrap_or("中文·普通话");
    let lang_boost = infer_minimax_language_boost(lang);
    let speed = entry.pointer("/minimax_speech_2_8/speed").and_then(Value::as_f64).unwrap_or(1.0);
    let emotion = entry.pointer("/minimax_speech_2_8/emotion").and_then(Value::as_str).unwrap_or("neutral");
    let sample_line = custom_line
        .filter(|s| !s.trim().is_empty())
        .or_else(|| entry.pointer("/voice_samples/primary_timbre/transcript").and_then(Value::as_str))
        .unwrap_or("先把规矩摆在桌面上讲清楚。")
        .to_string();

    let Some((base_url, api_key)) = get_minimax_creds(workspace_root) else {
        return Ok(VoicePreviewResult {
            character_name: character_name.to_string(),
            voice_id,
            sample_line,
            audio_data_url: None,
            fallback_notice: Some("未配置 MINIMAX_API_KEY，已展示试音台词；你也可直接点击「上传本地参考音频」或在自建音色库播放干声。".into()),
        });
    };

    let clean_spoken = Regex::new(r"（[^）]*）|\([^)]*\)").unwrap().replace_all(&sample_line, "").trim().to_string();
    let client = build_http_client(25).map_err(AppError::io)?;
    let body = json!({
        "model": "speech-2.8-hd",
        "text": if clean_spoken.is_empty() { &sample_line } else { &clean_spoken },
        "stream": false,
        "language_boost": lang_boost,
        "voice_setting": {"voice_id": voice_id, "speed": speed, "vol": 1.0, "pitch": 0, "emotion": emotion},
        "audio_setting": {"sample_rate": 32000, "bitrate": 128000, "format": "mp3", "channel": 1}
    });

    if let Ok(resp) = client.post(format!("{base_url}/v1/t2a_v2")).bearer_auth(&api_key).json(&body).send().await {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(bytes) = val.pointer("/data/audio").and_then(Value::as_str).and_then(decode_hex_bytes) {
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                return Ok(VoicePreviewResult {
                    character_name: character_name.to_string(),
                    voice_id,
                    sample_line,
                    audio_data_url: Some(format!("data:audio/mp3;base64,{b64}")),
                    fallback_notice: None,
                });
            }
        }
    }

    Ok(VoicePreviewResult {
        character_name: character_name.to_string(),
        voice_id,
        sample_line,
        audio_data_url: None,
        fallback_notice: Some("语音合成网关暂未返回音频流，配置已保留。".into()),
    })
}

fn decode_hex_bytes(hex_str: &str) -> Option<Vec<u8>> {
    let clean = hex_str.trim();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    (0..clean.len()).step_by(2).map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok()).collect()
}
