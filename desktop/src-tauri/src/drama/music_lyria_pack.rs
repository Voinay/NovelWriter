//! Google Lyria 4 / Flow Music 全英文转译与一键复制打包器。
//!
//! 解决 Lyria 4 / Google Flow Music 对中文设置与中文歌词支持不佳的问题：
//! 将任意 BGM 纯音乐或角色主题曲意图（风格、乐器、BPM、调式、人声参考描述、歌词）
//! 一次性转译为地道、可唱、结构清晰的纯英文 Flow Music 提示词、参数设置、参考音色说明与分段歌词。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::drama::music_gen::GeneratedMusicTrack;
use crate::drama::music_prompt_adapter::MusicPromptIntent;
use crate::novel::llm::LLMClient;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::model_registry::{load_stored_registry, read_root_settings};
use crate::security::path_policy::resolve_project_dir;

/// 自动查找工作区已保存的 Google AI Studio / Gemini API Key（复用模型中心、音乐设置或环境变量，无需重复填写）。
pub fn resolve_google_ai_studio_api_key(workspace_root: &Path) -> Option<String> {
    let root = read_root_settings(workspace_root);
    if let Some(arr) = root.get("MUSIC_CLOUD_ENDPOINTS").and_then(Value::as_array) {
        for item in arr {
            let proto = item.get("protocol").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let url = item.get("base_url").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let key = item.get("api_key").and_then(Value::as_str).unwrap_or("").trim();
            if !key.is_empty() && (proto == "lyria_gemini" || url.contains("generativelanguage.googleapis.com")) {
                return Some(key.to_string());
            }
        }
    }
    let reg = load_stored_registry(workspace_root);
    for p in &reg.providers {
        let url = p.base_url.to_ascii_lowercase();
        let proto = p.protocol.to_ascii_lowercase();
        if !p.api_key.trim().is_empty()
            && (url.contains("generativelanguage.googleapis.com") || proto.contains("gemini") || p.name.to_ascii_lowercase().contains("google"))
        {
            return Some(p.api_key.trim().to_string());
        }
    }
    for k in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
        if let Some(v) = root.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            return Some(v.to_string());
        }
    }
    for k in ["GEMINI_API_KEY", "GOOGLE_API_KEY"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// 检查文本中是否包含中日韩字符（用于决定直连 Lyria 4 API 前是否自动转译为纯英文）。
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

/// 前端展示与一键复制用的 Google Lyria 4 / Flow Music 全英文配置包。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyriaEnglishPack {
    pub title_en: String,
    pub style_prompt_en: String,
    pub settings_en: String,
    pub reference_voice_en: String,
    pub lyrics_en: String,
    pub is_instrumental: bool,
    pub reference_audio_rel_path: String,
    pub reference_audio_abs_path: String,
    pub full_copy_bundle_en: String,
}

fn resolve_ref_audio_abs(workspace_root: &Path, slug: &str, rel: &str) -> String {
    let clean = rel.trim().trim_start_matches('/');
    if clean.is_empty() || slug.trim().is_empty() {
        return String::new();
    }
    let Ok(proj_dir) = resolve_project_dir(workspace_root, slug, true) else {
        return String::new();
    };
    let drama_dir = proj_dir.join("drama");
    let stripped = clean.strip_prefix("drama/").unwrap_or(clean);
    for cand in [drama_dir.join(stripped), proj_dir.join(clean)] {
        if let Ok(canon) = cand.canonicalize() {
            if canon.starts_with(&proj_dir) && canon.is_file() {
                return canon.to_string_lossy().to_string();
            }
        }
    }
    String::new()
}

/// 调用 LLM 将单首 BGM / 角色主题曲完整转译为纯英文 Google Lyria 4 / Flow Music 复制包。
pub async fn build_lyria_english_pack(
    workspace_root: &Path,
    slug: &str,
    intent: &MusicPromptIntent,
) -> AppResult<LyriaEnglishPack> {
    let client = LLMClient::new(workspace_root, None);
    let bpm_text = intent.bpm.map(|b| format!("{b} BPM")).unwrap_or_else(|| "108 BPM".into());
    let dur_text = intent.duration_sec.map(|d| format!("{d} seconds")).unwrap_or_else(|| "90 seconds".into());
    let mode_text = if intent.is_instrumental { "Pure Instrumental Score (No Vocals)" } else { "Vocal Theme Song with Lyrics" };

    let sys = "You are a bilingual music producer specializing in Google Lyria 4 and Google Flow Music.\n\
Translate and adapt the provided Chinese/mixed music brief into 100% PURE, IDIOMATIC ENGLISH (zero Chinese characters in any field!).\n\
Rules:\n\
1. `style_prompt_en`: Write a cohesive, vivid English production prompt tailored to Lyria 4 (genre, atmosphere, exact instrumentation, dynamics, mix clarity, tempo, key). If instrumental, explicitly end with 'Pure instrumental score, no vocals.'\n\
2. `reference_voice_en`: Translate the singer's vocal persona / 7D acoustic profile into clear English singing-voice instructions (age, gender, vocal register, tone texture, breathiness, articulation, emotional delivery). If instrumental, output 'None (Pure Instrumental — No Vocals)'.\n\
3. `settings_en`: Clean multi-line English settings summary listing Mode, Tempo, Key, Target Length, Mood, and Key Instruments ready to reference in Google Flow Music.\n\
4. `lyrics_en`: If instrumental, output '[Instrumental]'. If vocal, adapt the Chinese lyrics into natural, rhythmic, genuinely singable English lyrics that preserve the story imagery and emotional hook, using clean English section tags ([Intro], [Verse 1], [Pre-Chorus], [Chorus], [Bridge], [Outro]). Never output literal awkward translations or any Chinese characters.\n\n\
Return a single JSON object strictly matching:\n\
{\"title_en\": str, \"style_prompt_en\": str, \"settings_en\": str, \"reference_voice_en\": str, \"lyrics_en\": str}";

    let user = format!(
        "Mode: {mode_text}\nTitle: {}\nStyle Description: {}\nInstruments: {}\nMood: {}\nTempo: {bpm_text}\nKey: {}\nTarget Length: {dur_text}\nReference Vocal Persona: {}\nSource Lyrics:\n{}",
        intent.title,
        intent.style_description,
        intent.instruments.join(", "),
        intent.mood,
        intent.key_and_mode,
        intent.vocal_persona,
        if intent.is_instrumental { "(Instrumental)" } else { &intent.lyrics }
    );

    let val = match client.call_json("fast", "lyria4_en_pack", sys, &user, Some(2200)).await {
        Ok(v) => v,
        Err(_) => client.call_json("prose", "lyria4_en_pack_fb", sys, &user, Some(2200)).await?,
    };

    let gs = |k: &str, def: &str| {
        val.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(def).to_string()
    };
    let title_en = gs("title_en", "Untitled Track");
    let style_prompt_en = gs("style_prompt_en", "Cinematic modern score, clean stereo mix.");
    let settings_en = gs(
        "settings_en",
        &format!("Mode: {mode_text}\nTempo: {bpm_text}\nTarget Length: {dur_text}"),
    );
    let reference_voice_en = if intent.is_instrumental {
        "None (Pure Instrumental — No Vocals)".to_string()
    } else {
        gs("reference_voice_en", "Clear, expressive lead vocal matching the track mood.")
    };
    let lyrics_en = if intent.is_instrumental {
        "[Instrumental]".to_string()
    } else {
        gs("lyrics_en", "[Verse 1]\n...\n\n[Chorus]\n...")
    };
    let ref_abs = resolve_ref_audio_abs(workspace_root, slug, &intent.reference_audio_rel_path);

    let mut bundle = format!(
        "Title: {title_en}\n\n[Style & Production Prompt]\n{style_prompt_en}\n\n[Settings]\n{settings_en}\n\n[Reference Voice Direction]\n{reference_voice_en}"
    );
    if !intent.is_instrumental {
        bundle.push_str(&format!("\n\n[Lyrics]\n{lyrics_en}"));
    }
    if !ref_abs.is_empty() {
        bundle.push_str(&format!("\n\n[Local Reference Voice File for Flow Music Upload]\n{ref_abs}"));
    }

    Ok(LyriaEnglishPack {
        title_en,
        style_prompt_en,
        settings_en,
        reference_voice_en,
        lyrics_en,
        is_instrumental: intent.is_instrumental,
        reference_audio_rel_path: intent.reference_audio_rel_path.clone(),
        reference_audio_abs_path: ref_abs,
        full_copy_bundle_en: bundle,
    })
}

fn sanitize_upload_stem(raw: &str) -> String {
    let s: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    let t = s.trim_matches('_');
    if t.is_empty() { "uploaded_track".into() } else { t.to_string() }
}

fn resolve_upload_ext(file_name: &str, bytes: &[u8]) -> &'static str {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "wav" => "wav",
        "mp3" => "mp3",
        "m4a" | "aac" => "m4a",
        "flac" => "flac",
        "ogg" => "ogg",
        _ if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" => "wav",
        _ if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" => "flac",
        _ if bytes.len() >= 4 && &bytes[0..4] == b"OggS" => "ogg",
        _ => "mp3",
    }
}

fn upload_audio_mime(ext: &str) -> &'static str {
    match ext {
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        _ => "audio/mpeg",
    }
}

/// 将用户从 Google Flow Music / 外部工具下载的成品音乐（MP3/WAV/M4A/FLAC/OGG）安全上传绑定至本项目 `drama/music/`。
pub fn import_project_music_file(
    workspace_root: &Path,
    slug: &str,
    track_id: &str,
    title: &str,
    file_name: &str,
    audio_base64: &str,
) -> AppResult<GeneratedMusicTrack> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let raw_b64 = audio_base64
        .trim()
        .split_once(",")
        .map(|(_, b)| b)
        .unwrap_or(audio_base64.trim());
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_b64)
        .map_err(|e| AppError::invalid(format!("音频文件 Base64 解码失败: {e}")))?;
    if bytes.is_empty() {
        return Err(AppError::invalid("上传的音频文件为空"));
    }
    if bytes.len() > 50 * 1024 * 1024 {
        return Err(AppError::invalid("音频文件超过 50 MB 上限，请先压缩为 MP3 或 M4A"));
    }
    let stem = sanitize_upload_stem(track_id);
    let ext = resolve_upload_ext(file_name, &bytes);
    let dest_name = format!("{stem}.{ext}");
    let music_dir = proj_dir.join("drama").join("music");
    fs::create_dir_all(&music_dir).map_err(|e| AppError::io(e.to_string()))?;
    for old_ext in ["mp3", "wav", "m4a", "flac", "ogg"] {
        if old_ext != ext {
            let _ = fs::remove_file(music_dir.join(format!("{stem}.{old_ext}")));
        }
    }
    let dest_path = music_dir.join(&dest_name);
    let tmp_path = music_dir.join(format!(".{dest_name}.tmp"));
    fs::write(&tmp_path, &bytes).map_err(|e| AppError::io(e.to_string()))?;
    fs::rename(&tmp_path, &dest_path).map_err(|e| AppError::io(e.to_string()))?;

    let data_url = format!(
        "data:{};base64,{}",
        upload_audio_mime(ext),
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    );
    Ok(GeneratedMusicTrack {
        track_id: stem,
        title: if title.trim().is_empty() { dest_name.clone() } else { title.trim().to_string() },
        file_name: dest_name.clone(),
        rel_path: format!("drama/music/{dest_name}"),
        engine_label: "外部上传 (Flow Music / 本地)".into(),
        family: "imported".into(),
        size_bytes: bytes.len() as u64,
        compiled_prompt: None,
        audio_data_url: Some(data_url),
        created_at: utc_now_iso(),
    })
}
