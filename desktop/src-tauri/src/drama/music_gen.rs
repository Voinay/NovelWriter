//! 音乐（BGM / 主题曲）生成主调度与落盘管理（传输适配层拆分至 `music_providers.rs`）。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::catalog::find_media_binary;
use crate::security::audio_config::resolve_audio_creds;
use crate::drama::music_lyria_pack::{build_lyria_english_pack, contains_cjk, resolve_google_ai_studio_api_key};
use crate::drama::music_prompt_adapter::{compile_music_prompt, detect_music_family, CompiledMusicPrompt, MusicPromptIntent};
use crate::drama::music_providers::{
    call_ace_step, call_apimart_music, call_libapi_suno, call_lyria_or_generic, call_minimax_music,
    call_suno_newapi, download_audio_url, resolve_protocol,
};
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::music_config::{resolve_cloud_music_endpoint, resolve_local_music_config};
use crate::security::path_policy::resolve_project_dir;
use crate::security::role_config::build_routed_http_client;

/// 前端发起单首音乐/BGM 生成的请求载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateMusicRequest {
    pub slug: String,
    pub track_id: String,
    pub target_kind: String, // "cloud" | "local"
    pub endpoint_id: Option<String>,
    pub model_override: Option<String>,
    pub intent: MusicPromptIntent,
    pub style_override: Option<String>,
    pub lyrics_override: Option<String>,
}

/// 生成并落盘至 `projects/<slug>/drama/music/` 的成品音频记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMusicTrack {
    pub track_id: String,
    pub title: String,
    pub file_name: String,
    pub rel_path: String,
    pub engine_label: String,
    pub family: String,
    pub size_bytes: u64,
    pub compiled_prompt: Option<CompiledMusicPrompt>,
    pub audio_data_url: Option<String>,
    pub created_at: String,
}

fn sanitize_track_stem(raw: &str) -> String {
    let stem: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    let trimmed = stem.trim_matches('_');
    if trimmed.is_empty() { "bgm_track".into() } else { trimmed.to_string() }
}

fn detect_audio_ext(bytes: &[u8]) -> &'static str {
    if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" { "wav" }
    else if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" { "flac" }
    else if bytes.len() >= 4 && &bytes[0..4] == b"OggS" { "ogg" }
    else { "mp3" }
}

fn audio_mime(ext: &str) -> &'static str {
    match ext {
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        _ => "audio/mpeg",
    }
}

fn detect_vocal_lang_code(explicit: &str, lyrics: &str) -> &'static str {
    let low = explicit.trim().to_ascii_lowercase();
    if low.contains("yue") || low.contains("粤") || low.contains("cantonese") { return "yue"; }
    if low.starts_with("zh") || low.contains("中文") || low.contains("普通话") { return "zh"; }
    if low.starts_with("ja") || low.contains("日") { return "ja"; }
    if low.starts_with("ko") || low.contains("韩") { return "ko"; }
    if low.starts_with("en") || low.contains("英") { return "en"; }
    if lyrics.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) { "zh" }
    else if lyrics.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c)) { "ja" }
    else if lyrics.chars().any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c)) { "ko" }
    else { "en" }
}

/// 将项目内角色锁定的参考音安全转为 `mlx-serve` 所需的 ≤18s PCM16 WAV Base64。
fn load_ref_audio_wav_base64(proj_dir: &Path, rel_path: &str) -> Option<String> {
    let clean = rel_path.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('\\') { return None; }
    let full = proj_dir.join(clean);
    if !full.is_file() { return None; }
    if let Some(ffmpeg) = find_media_binary("ffmpeg") {
        let out = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&full)
            .args(["-t", "18", "-ac", "1", "-ar", "24000", "-c:a", "pcm_s16le", "-f", "wav", "pipe:1"])
            .output()
            .ok()?;
        if out.status.success() && out.stdout.len() > 1024 {
            return Some(base64::engine::general_purpose::STANDARD.encode(&out.stdout));
        }
    }
    let raw = fs::read(&full).ok()?;
    if raw.len() > 1024 && raw.len() <= 4 * 1024 * 1024 && raw.starts_with(b"RIFF") {
        return Some(base64::engine::general_purpose::STANDARD.encode(&raw));
    }
    None
}

/// 查询本地 `mlx-serve` 的 `/v1/models`，把简称或空模型名解析为精确已注册 ID（如 `ddalcu/ACE-Step-1.5-XL-Turbo-MLX-Serve-8bit`）。
async fn resolve_mlx_music_model(
    client: &reqwest::Client,
    origin: &str,
    api_key: &str,
    requested: &str,
) -> Option<(String, bool)> {
    let mut req = client.get(format!("{origin}/v1/models"));
    if !api_key.is_empty() { req = req.bearer_auth(api_key); }
    let val: Value = req.send().await.ok()?.json().await.ok()?;
    let items = val.get("data").and_then(Value::as_array)?;
    let req_low = requested.trim().to_ascii_lowercase();
    let is_music = |m: &Value| -> bool {
        m.get("modality").and_then(Value::as_str) == Some("music")
            || m.get("capabilities").and_then(Value::as_array).is_some_and(|c| c.iter().any(|x| x.as_str() == Some("music")))
            || m.get("id").and_then(Value::as_str).is_some_and(|id| id.to_ascii_lowercase().contains("ace-step"))
    };
    let pick = items.iter().find(|m| {
        let id = m.get("id").and_then(Value::as_str).unwrap_or("");
        !req_low.is_empty() && (id.eq_ignore_ascii_case(requested.trim()) || id.to_ascii_lowercase().ends_with(&format!("/{req_low}")))
    })
    .or_else(|| items.iter().find(|m| is_music(m) && m.get("loaded").and_then(Value::as_bool) == Some(true)))
    .or_else(|| items.iter().find(|m| is_music(m)))?;
    let id = pick.get("id").and_then(Value::as_str)?.to_string();
    let loaded = pick.get("loaded").and_then(Value::as_bool).unwrap_or(false);
    Some((id, loaded))
}

/// 调用 Apple Silicon 本地 `mlx-serve` 原生 MLX 音乐接口（自动匹配 `/v1/models` 精确 ID 与 503 自动加载）。
async fn call_mlx_serve_music(
    root: &Path, proj_dir: &Path, base_url: &str, api_key: &str, model: &str, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let origin = base_url.trim_end_matches('/').trim_end_matches("/v1/audio/music-generations").trim_end_matches("/v1");
    let ep = format!("{origin}/v1/audio/music-generations");
    let client = build_routed_http_client(root, &ep, 300, None)?;
    let raw_model = if model.trim().is_empty() { "ACE-Step-1.5-XL-Turbo-MLX-Serve-8bit" } else { model.trim() };
    let mut model_id = raw_model.to_string();
    if let Some((exact_id, loaded)) = resolve_mlx_music_model(&client, origin, api_key, raw_model).await {
        model_id = exact_id;
        if !loaded {
            let mut lreq = client.post(format!("{origin}/v1/load-model")).json(&json!({ "model": &model_id }));
            if !api_key.is_empty() { lreq = lreq.bearer_auth(api_key); }
            let _ = lreq.send().await;
        }
    }
    let mut body = json!({
        "model": model_id,
        "prompt": compiled.style_prompt,
        "duration_seconds": intent.duration_sec.unwrap_or(45).clamp(10, 300)
    });
    if compiled.is_instrumental {
        body["instrumental"] = json!(true);
    } else {
        body["lyrics"] = json!(compiled.lyrics.as_str());
        body["vocal_language"] = json!(detect_vocal_lang_code(&intent.vocal_language, &compiled.lyrics));
        if let Some(ref_b64) = load_ref_audio_wav_base64(proj_dir, &intent.reference_audio_rel_path) {
            body["ref_audio"] = json!(ref_b64);
        }
    }
    if let Some(bpm) = intent.bpm { body["bpm"] = json!(bpm.clamp(30, 300)); }
    let mut req = client.post(&ep).json(&body);
    if !api_key.is_empty() { req = req.bearer_auth(api_key); }
    let mut resp = req.send().await.map_err(|e| AppError::llm(format!("连接本地 mlx-serve 失败（请确认已运行在 11234 端口）: {e}")))?;
    if resp.status().as_u16() == 503 {
        if let Some(home) = std::env::var_os("HOME") {
            let mdir = PathBuf::from(home).join(".mlx-serve").join("models");
            let mut found: Option<(String, String)> = None;
            for org in fs::read_dir(&mdir).into_iter().flatten().flatten() {
                let on = org.file_name().to_string_lossy().to_string();
                for repo in fs::read_dir(org.path()).into_iter().flatten().flatten() {
                    let rn = repo.file_name().to_string_lossy().to_string();
                    if repo.path().is_dir() && (rn == model_id || model_id.ends_with(&rn) || rn.to_ascii_lowercase().contains("ace-step")) {
                        found = Some((format!("{on}/{rn}"), repo.path().to_string_lossy().to_string()));
                        break;
                    }
                }
                if found.is_some() { break; }
            }
            if let Some((org_repo, full_path)) = found {
                let _ = client.post(format!("{origin}/v1/load-model")).json(&json!({ "model": full_path })).send().await;
                body["model"] = json!(org_repo);
                let mut retry = client.post(&ep).json(&body);
                if !api_key.is_empty() { retry = retry.bearer_auth(api_key); }
                resp = retry.send().await.map_err(|e| AppError::llm(format!("重试 mlx-serve 失败: {e}")))?;
            }
        }
    }
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(AppError::llm(format!("mlx-serve 生成失败 (HTTP {code}): {}", txt.chars().take(240).collect::<String>())));
    }
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if ct.starts_with("audio/") || ct.contains("octet-stream") {
        return resp.bytes().await.map(|b| b.to_vec()).map_err(|e| AppError::llm(e.to_string()));
    }
    let val: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    if let Some(b64) = val.get("audio_base64").or_else(|| val.pointer("/data/0/b64_json")).and_then(Value::as_str) {
        return base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| AppError::llm(e.to_string()));
    }
    if let Some(url) = val.get("audio_url").or_else(|| val.pointer("/data/0/url")).and_then(Value::as_str) {
        return download_audio_url(root, url, api_key).await;
    }
    Err(AppError::llm("mlx-serve 返回了无法识别的音频载荷"))
}

/// 生成单首音乐并落盘至 `projects/<slug>/drama/music/`。
pub async fn generate_project_music(workspace_root: &Path, req: &GenerateMusicRequest) -> AppResult<GeneratedMusicTrack> {
    let proj_dir = resolve_project_dir(workspace_root, &req.slug, true)?;
    let (base_url, api_key, protocol, model, engine_label) = if req.target_kind == "google_ai_studio" {
        let key = resolve_google_ai_studio_api_key(workspace_root).ok_or_else(|| {
            AppError::invalid("未检测到 Google AI Studio (Gemini) API Key：请在「设置 → 模型中心」或「配乐引擎」添加你的 Google AI Studio 付费 Key")
        })?;
        let m = req.model_override.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("lyria-4").to_string();
        ("https://generativelanguage.googleapis.com/v1beta".into(), key, "lyria_gemini".into(), m.clone(), format!("Google AI Studio ({m})"))
    } else if req.target_kind == "local" {
        let loc = resolve_local_music_config(workspace_root);
        let m = req.model_override.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&loc.model).to_string();
        let p = if loc.engine == "ace_step" { "ace_step".into() } else { loc.engine.clone() };
        (loc.server_url, loc.api_key, p, m, format!("本地 {}", loc.engine))
    } else {
        let eid = req.endpoint_id.as_deref().unwrap_or("");
        let ep = resolve_cloud_music_endpoint(workspace_root, eid)?;
        let m = req.model_override.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&ep.model).to_string();
        (ep.base_url, ep.api_key, ep.protocol, m, ep.name)
    };
    if base_url.trim().is_empty() {
        return Err(AppError::invalid("所选音乐引擎尚未填写接口地址 Base URL"));
    }

    let mut compiled = compile_music_prompt(&req.intent, &model, &protocol);
    if let Some(ov) = req.style_override.as_deref().filter(|s| !s.trim().is_empty()) {
        compiled.style_prompt = ov.trim().to_string();
    }
    if let Some(ov) = req.lyrics_override.as_deref() {
        compiled.lyrics = ov.to_string();
    }
    if req.target_kind == "google_ai_studio" && (contains_cjk(&compiled.style_prompt) || contains_cjk(&compiled.lyrics)) {
        if let Ok(en_pack) = build_lyria_english_pack(workspace_root, &req.slug, &req.intent).await {
            let voice_line = if req.intent.is_instrumental { String::new() } else { format!(" Vocals: {}", en_pack.reference_voice_en) };
            compiled.style_prompt = format!("{}{voice_line}", en_pack.style_prompt_en);
            compiled.lyrics = if req.intent.is_instrumental { String::new() } else { en_pack.lyrics_en };
            compiled.notes = "已自动转译为纯英文提示词与歌词并直连 Google AI Studio Lyria v1beta API".into();
        }
    }

    let family = detect_music_family(&model, &protocol);
    let proto = resolve_protocol(&protocol, &base_url, family);
    let bytes = match proto {
        "minimax" => call_minimax_music(workspace_root, &base_url, &api_key, &model, &compiled).await?,
        "suno_apimart" => call_apimart_music(workspace_root, &base_url, &api_key, &model, false, &req.intent, &compiled).await?,
        "lyria_apimart" => call_apimart_music(workspace_root, &base_url, &api_key, &model, true, &req.intent, &compiled).await?,
        "suno_libapi" => call_libapi_suno(workspace_root, &base_url, &api_key, &model, &req.intent, &compiled).await?,
        "suno_newapi" => call_suno_newapi(workspace_root, &base_url, &api_key, &model, &req.intent, &compiled).await?,
        "ace_step" => call_ace_step(workspace_root, &base_url, &api_key, &req.intent, &compiled).await?,
        "mlx_serve" => call_mlx_serve_music(workspace_root, &proj_dir, &base_url, &api_key, &model, &req.intent, &compiled).await?,
        "lyria_gemini" => call_lyria_or_generic(workspace_root, &base_url, &api_key, &model, true, &req.intent, &compiled).await?,
        _ => call_lyria_or_generic(workspace_root, &base_url, &api_key, &model, false, &req.intent, &compiled).await?,
    };
    if bytes.is_empty() {
        return Err(AppError::llm("生成完成但音频文件为空"));
    }

    let ext = detect_audio_ext(&bytes);
    let stem = sanitize_track_stem(&req.track_id);
    let file_name = format!("{stem}.{ext}");
    let music_dir = proj_dir.join("drama").join("music");
    fs::create_dir_all(&music_dir).map_err(|e| AppError::io(e.to_string()))?;
    fs::write(music_dir.join(&file_name), &bytes).map_err(|e| AppError::io(e.to_string()))?;

    let rel_path = format!("drama/music/{file_name}");
    let data_url = format!("data:{};base64,{}", audio_mime(ext), base64::engine::general_purpose::STANDARD.encode(&bytes));
    Ok(GeneratedMusicTrack {
        track_id: req.track_id.clone(), title: req.intent.title.clone(), file_name, rel_path,
        engine_label, family: compiled.family.clone(), size_bytes: bytes.len() as u64,
        compiled_prompt: Some(compiled), audio_data_url: Some(data_url), created_at: utc_now_iso(),
    })
}

/// 列出当前项目 `drama/music/` 下所有已生成的 BGM / 主题曲文件。
pub fn list_project_generated_music(workspace_root: &Path, slug: &str) -> AppResult<Vec<GeneratedMusicTrack>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let music_dir = proj_dir.join("drama").join("music");
    let Ok(entries) = fs::read_dir(&music_dir) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() { continue; }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp3" | "wav" | "flac" | "ogg" | "m4a") { continue; }
        let fname = entry.file_name().to_string_lossy().to_string();
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(&fname).to_string();
        let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        out.push(GeneratedMusicTrack {
            track_id: stem.clone(), title: stem, file_name: fname.clone(),
            rel_path: format!("drama/music/{fname}"), engine_label: "已落盘".into(),
            family: "saved".into(), size_bytes: size, compiled_prompt: None,
            audio_data_url: None, created_at: String::new(),
        });
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
}

/// 读取项目 `drama/music/<fileName>` 为浏览器可直接播放的 Data URL。
pub fn read_project_music_data_url(workspace_root: &Path, slug: &str, file_name: &str) -> AppResult<String> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err(AppError::invalid("非法的音频文件名"));
    }
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let path = proj_dir.join("drama").join("music").join(file_name);
    let bytes = crate::file_job::read_audio(&path).map_err(|_| AppError::not_found("找不到该音乐文件"))?;
    let ext = detect_audio_ext(&bytes);
    Ok(format!("data:{};base64,{}", audio_mime(ext), base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

/// 将项目生成好的成品音乐一键加入 ⑤ 有声工坊全局 `bgm_library/`。
pub fn promote_project_music_to_bgm(workspace_root: &Path, slug: &str, file_name: &str, mood_tag: &str) -> AppResult<String> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err(AppError::invalid("非法的音频文件名"));
    }
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let source = proj_dir.join("drama").join("music").join(file_name);
    let bgm_dir = resolve_audio_creds(workspace_root).bgm_library_dir;
    fs::create_dir_all(&bgm_dir).map_err(|e| AppError::io(e.to_string()))?;
    let safe_mood = sanitize_track_stem(if mood_tag.trim().is_empty() { "drama" } else { mood_tag });
    let dest_name = format!("{safe_mood}_{slug}_{file_name}");
    let dest_path = bgm_dir.join(&dest_name);
    crate::files::audio_output::promote(&proj_dir, &source, &bgm_dir, &dest_name)?;
    Ok(dest_path.to_string_lossy().into_owned())
}
