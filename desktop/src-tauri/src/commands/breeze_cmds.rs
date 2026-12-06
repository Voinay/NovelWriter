//! 本地 Breeze-TTS-2 配置、跨平台探测与 ④ 角色音色面板捏音色/定妆参考音 IPC 命令集。
//!
//! 100% 校验主窗口来源并返回固定信封 `IpcResponse<T>`。

use base64::Engine;
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use tauri::{State, WebviewWindow};

use crate::audiobook::anti_breath::is_narrator;
use crate::audiobook::breeze_cast::load_project_breeze_cast;
use crate::audiobook::breeze_local::{
    breeze_design_voice_wav, breeze_synthesize_line_mp3, probe_breeze_status,
    tags_to_breeze_instruct,
};
use crate::audiobook::tts_clients::probe_duration_ms;
use crate::drama::normalizer::{normalize_styled_assets, normalize_voice_cast};
use crate::drama::normalizer_audio::ensure_voice_prompt_gender;
use crate::drama::voice_actions::VoicePreviewResult;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::storage::{atomic_write_json, read_json_opt};
use crate::response::{AppError, IpcResponse};
use crate::security::breeze_config::{
    read_masked_breeze_settings, resolve_breeze_config, save_breeze_settings, BreezeSettingsInput,
    BreezeStatusView, MaskedBreezeSettings,
};
use crate::security::path_policy::{ensure_trusted_window, resolve_project_dir};
use crate::StudioAppState;

/// 读取本地 Breeze-TTS-2 脱敏配置。
#[tauri::command]
pub fn get_breeze_settings_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<MaskedBreezeSettings> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).map(|_| read_masked_breeze_settings(&state.root())),
    )
}

/// 保存本地 Breeze-TTS-2 配置（支持任意本地目录或跨平台 HTTP 地址，0600 隔离存储）。
#[tauri::command]
pub fn save_breeze_settings_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    settings: BreezeSettingsInput,
) -> IpcResponse<MaskedBreezeSettings> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| save_breeze_settings(&state.root(), settings)),
    )
}

/// 实时检测本地 Breeze-TTS-2 模型结构指纹 / HTTP 服务连通状态。
#[tauri::command]
pub async fn probe_breeze_status_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> Result<IpcResponse<BreezeStatusView>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    Ok(IpcResponse::ok(probe_breeze_status(&state.root()).await))
}

fn strip_stage_directions(text: &str) -> String {
    let re = Regex::new(r"（[^）]*）|\([^)]*\)|【[^】]*】").expect("valid stage regex");
    re.replace_all(text, "").split_whitespace().collect::<Vec<_>>().join(" ").trim().to_string()
}

/// 在 ④ 角色音色面板使用本地 Breeze-TTS-2 离线捏音色（自动补全性别/方言并剥离动作括号，返回 WAV Data URI 供试听）。
#[tauri::command]
pub async fn breeze_design_character_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    design_prompt: String,
    preview_text: String,
    seed: Option<u32>,
) -> Result<IpcResponse<VoicePreviewResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let res = async {
        if design_prompt.trim().is_empty() {
            return Err(AppError::invalid("捏音色提示词不能为空"));
        }
        let proj_dir = resolve_project_dir(&root, &slug, true)?;
        let cfg = resolve_breeze_config(&root);
        let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
        let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
        let cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
        let char_item = cast
            .get("characters")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find(|c| c.get("name").and_then(Value::as_str) == Some(character_name.as_str())));

        let mut eff_prompt = match char_item {
            Some(it) => ensure_voice_prompt_gender(it, design_prompt.trim()),
            None => design_prompt.trim().to_string(),
        };
        if let Some(dialect) = char_item
            .and_then(|it| it.get("language_or_dialect").or_else(|| it.get("dialect_tag")))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty() && !d.contains("普通话"))
        {
            if !eff_prompt.contains(dialect) {
                eff_prompt = format!("{dialect}口音，{eff_prompt}");
            }
        }

        let cleaned_sample = strip_stage_directions(&preview_text);
        let sample = if cleaned_sample.is_empty() {
            format!("你好，我是{character_name}，来听听这段本地定制音色的质感。")
        } else {
            cleaned_sample
        };
        let used_seed = seed.unwrap_or(42);
        let tmp_wav = proj_dir
            .join("drama")
            .join("voices")
            .join(format!("_breeze_trial_{used_seed}.wav"));
        breeze_design_voice_wav(&cfg, &eff_prompt, &sample, used_seed, &tmp_wav).await?;
        let bytes = fs::read(&tmp_wav).map_err(|e| AppError::io(e.to_string()))?;
        let _ = fs::remove_file(&tmp_wav);
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(VoicePreviewResult {
            character_name: character_name.clone(),
            voice_id: format!("breeze-seed-{used_seed}"),
            sample_line: sample,
            audio_data_url: Some(format!("data:audio/wav;base64,{b64}")),
            fallback_notice: None,
        })
    }
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 一键将本地试听满意的音频锁定为角色/旁白的定妆参考音，并同步写入参考台词供 ⑤ 有声工坊直连复用。
#[tauri::command]
pub fn breeze_lock_reference_audio_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    preview_text: String,
    design_prompt: String,
    audio_data_url: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let proj_dir = resolve_project_dir(&root, &slug, true)?;
        let clean_b64 = audio_data_url
            .split_once(',')
            .map(|(_, b)| b)
            .unwrap_or(&audio_data_url)
            .trim();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(clean_b64)
            .map_err(|e| AppError::invalid(format!("参考音频 Base64 解码失败: {e}")))?;
        if bytes.len() < 400 {
            return Err(AppError::invalid("试听音频内容为空或过短，请重新生成后再锁定"));
        }
        let is_mp3 = audio_data_url.starts_with("data:audio/mpeg") || audio_data_url.starts_with("data:audio/mp3");
        let (ext, mime) = if is_mp3 { ("mp3", "audio/mpeg") } else { ("wav", "audio/wav") };

        let voices_dir = proj_dir.join("drama").join("voices");
        fs::create_dir_all(&voices_dir).map_err(|e| AppError::io(e.to_string()))?;

        let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
        let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
        let cast_path = proj_dir.join("drama").join("voice_casting.json");
        let mut cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));

        let mut locked = false;
        if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
            for (idx, item) in arr.iter_mut().enumerate() {
                if item.get("name").and_then(Value::as_str) == Some(character_name.as_str()) {
                    let cid = item
                        .get("character_id")
                        .and_then(Value::as_str)
                        .map(String::from)
                        .unwrap_or_else(|| format!("char-{:03}", idx + 1));
                    let safe_id: String = cid
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect();
                    let target_name = format!("{safe_id}_breeze_ref.{ext}");
                    let saved_path = voices_dir.join(&target_name);
                    fs::write(&saved_path, &bytes).map_err(|e| AppError::io(e.to_string()))?;
                    let _ = fs::remove_file(saved_path.with_extension("breeze_clean_24k.wav"));
                    let dur_sec = probe_duration_ms(&saved_path)
                        .ok()
                        .map(|ms| ((ms as f64) / 10.0).round() / 100.0)
                        .filter(|d| *d > 0.0);
                    item["voice_design_prompt"] = json!(design_prompt.trim());
                    let mut ref_meta = json!({
                        "file_name": target_name,
                        "rel_path": format!("drama/voices/{target_name}"),
                        "mime_type": mime,
                        "size_bytes": bytes.len()
                    });
                    if let Some(sec) = dur_sec {
                        ref_meta["duration_sec"] = json!(sec);
                    }
                    item["local_reference_audio"] = ref_meta;
                    let clean_ref_txt = strip_stage_directions(&preview_text);
                    if !clean_ref_txt.is_empty() {
                        item["voice_samples"]["primary_timbre"]["transcript"] = json!(clean_ref_txt);
                    }
                    locked = true;
                    break;
                }
            }
        }
        if !locked {
            return Err(AppError::not_found(format!("未找到角色 '{character_name}'")));
        }
        atomic_write_json(&cast_path, &cast)?;
        get_project_detail(&root, &slug)
    }))
}

/// 一键取消/解绑角色已锁定的本地定妆参考音（同时清理磁盘旧声纹，方便重新捏音色或换上传音频）。
#[tauri::command]
pub fn breeze_clear_reference_audio_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let proj_dir = resolve_project_dir(&root, &slug, true)?;
        let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
        let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
        let cast_path = proj_dir.join("drama").join("voice_casting.json");
        let mut cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));

        let mut cleared = false;
        if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
            for item in arr.iter_mut() {
                if item.get("name").and_then(Value::as_str) == Some(character_name.as_str()) {
                    if let Some(rel) = item.pointer("/local_reference_audio/rel_path").and_then(Value::as_str) {
                        if rel.starts_with("drama/voices/") && !rel.contains("..") {
                            let target = proj_dir.join(rel);
                            let _ = fs::remove_file(&target);
                            let _ = fs::remove_file(target.with_extension("breeze_24k.wav"));
                            let _ = fs::remove_file(target.with_extension("breeze_clean_24k.wav"));
                        }
                    }
                    if let Some(obj) = item.as_object_mut() {
                        obj.remove("local_reference_audio");
                    }
                    cleared = true;
                    break;
                }
            }
        }
        if !cleared {
            return Err(AppError::not_found(format!("未找到角色 '{character_name}'")));
        }
        atomic_write_json(&cast_path, &cast)?;
        get_project_detail(&root, &slug)
    }))
}

/// 在 ④ 角色音色面板或 ⑤ 有声工坊中，使用本地 Breeze（已锁定声纹克隆或提示词设计）试听指定台词。
#[tauri::command]
pub async fn breeze_preview_character_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    custom_line: Option<String>,
) -> Result<IpcResponse<VoicePreviewResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let res = async {
        let proj_dir = resolve_project_dir(&root, &slug, true)?;
        let cfg = resolve_breeze_config(&root);
        let profiles = load_project_breeze_cast(&proj_dir);
        let lookup = if is_narrator(&character_name) { "旁白" } else { character_name.as_str() };
        let prof = profiles.get(lookup).or_else(|| profiles.get(&character_name));

        let raw_sample = custom_line
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| prof.map(|p| p.ref_text.as_str()).filter(|s| !s.is_empty()))
            .unwrap_or("您好，这是本地 Breeze-TTS-2 角色声纹试听效果。");
        let sample = {
            let cleaned = strip_stage_directions(raw_sample);
            if cleaned.is_empty() { raw_sample.to_string() } else { cleaned }
        };
        let (ref_path, ref_text_raw, dialect, prompt) = match prof {
            Some(p) => (p.ref_audio_path.as_deref(), p.ref_text.as_str(), p.dialect.as_str(), p.design_prompt.as_str()),
            None => (None, "", "中文·普通话", ""),
        };
        let ref_text = strip_stage_directions(ref_text_raw);
        let has_ref = ref_path.is_some() && !ref_text.is_empty();
        let instruct = tags_to_breeze_instruct(&character_name, &[], dialect, false, prompt, has_ref);
        let tmp_mp3 = proj_dir.join("drama").join("voices").join("_breeze_preview.mp3");
        breeze_synthesize_line_mp3(&cfg, ref_path, &ref_text, &instruct, &sample, 42, false, &tmp_mp3).await?;
        let bytes = fs::read(&tmp_mp3).map_err(|e| AppError::io(e.to_string()))?;
        let _ = fs::remove_file(&tmp_mp3);
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        Ok(VoicePreviewResult {
            character_name: character_name.clone(),
            voice_id: if ref_path.is_some() { "breeze-local-clone".into() } else { "breeze-local-design".into() },
            sample_line: sample,
            audio_data_url: Some(format!("data:audio/mpeg;base64,{b64}")),
            fallback_notice: None,
        })
    }
    .await;
    Ok(IpcResponse::from_result(res))
}
