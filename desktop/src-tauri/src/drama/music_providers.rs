//! 多协议音乐生成 HTTP 传输适配层（MiniMax / Suno 中转 / Lyria / ACE-Step / 本地通用）。

use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;
use tokio::time::{sleep, Duration};

use crate::drama::music_prompt_adapter::{CompiledMusicPrompt, MusicPromptIntent};
use crate::response::{AppError, AppResult};
use crate::security::role_config::build_routed_http_client;

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let clean = hex.trim().trim_start_matches("0x");
    if clean.len() < 16 || clean.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

/// 下载远端或本地生成的音频 URL 为原始字节。
pub async fn download_audio_url(workspace_root: &Path, url: &str, api_key: &str) -> AppResult<Vec<u8>> {
    let client = build_routed_http_client(workspace_root, url, 120, None)?;
    let mut req = client.get(url);
    if !api_key.is_empty() && (url.contains("127.0.0.1") || url.contains("localhost")) {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| AppError::llm(format!("下载生成音乐失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("下载生成音乐失败: HTTP {}", resp.status().as_u16())));
    }
    resp.bytes().await.map(|b| b.to_vec()).map_err(|e| AppError::llm(format!("读取音乐字节失败: {e}")))
}

/// 根据显式协议、URL 与模型家族推导实际传输协议。
pub fn resolve_protocol(protocol: &str, base_url: &str, family: &str) -> &'static str {
    match protocol.trim().to_ascii_lowercase().as_str() {
        "minimax" => "minimax",
        "suno_apimart" => "suno_apimart",
        "suno_libapi" => "suno_libapi",
        "suno_newapi" => "suno_newapi",
        "lyria_gemini" => "lyria_gemini",
        "lyria_apimart" => "lyria_apimart",
        "acemusic" | "ace_step" => "ace_step",
        "mlx_serve" | "mlx-serve" => "mlx_serve",
        "openai_audio" | "local_generic" => "local_generic",
        _ => {
            let u = base_url.to_ascii_lowercase();
            if u.contains(":11234") || u.contains("mlx-serve") { "mlx_serve" }
            else if u.contains("minimax") || family == "minimax" { "minimax" }
            else if u.contains("libapi") { "suno_libapi" }
            else if u.contains("generativelanguage.googleapis.com") { "lyria_gemini" }
            else if u.contains("apimart") { if family == "lyria" { "lyria_apimart" } else { "suno_apimart" } }
            else if family == "ace_step" || u.contains("acemusic") { "ace_step" }
            else if family == "suno" { "suno_apimart" }
            else if family == "lyria" { "lyria_gemini" }
            else { "local_generic" }
        }
    }
}

/// 调用 MiniMax 官方或兼容中转 `/v1/music_generation`。
pub async fn call_minimax_music(
    root: &Path, base_url: &str, api_key: &str, model: &str, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let ep = if base_url.ends_with("/v1") { format!("{base_url}/music_generation") } else { format!("{base_url}/v1/music_generation") };
    let client = build_routed_http_client(root, &ep, 180, None)?;
    let use_model = if model.is_empty() { "music-2.6" } else { model };
    let mut body = json!({
        "model": use_model, "prompt": compiled.style_prompt, "is_instrumental": compiled.is_instrumental,
        "audio_setting": { "sample_rate": 44100, "bitrate": 256000, "format": "mp3" }
    });
    if !compiled.is_instrumental || !compiled.lyrics.trim().is_empty() {
        body["lyrics"] = json!(compiled.lyrics);
    }
    let resp = client.post(&ep).bearer_auth(api_key).json(&body).send().await
        .map_err(|e| AppError::llm(format!("MiniMax 音乐请求失败: {e}")))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(AppError::llm(format!("MiniMax 音乐生成失败 (HTTP {code}): {}", txt.chars().take(240).collect::<String>())));
    }
    let val: Value = resp.json().await.map_err(|e| AppError::llm(format!("解析 MiniMax 响应失败: {e}")))?;
    if let Some(code) = val.pointer("/base_resp/status_code").and_then(Value::as_i64) {
        if code != 0 {
            let msg = val.pointer("/base_resp/status_msg").and_then(Value::as_str).unwrap_or("未知错误");
            return Err(AppError::llm(format!("MiniMax 业务错误 ({code}): {msg}")));
        }
    }
    let audio_str = val.pointer("/data/audio").or_else(|| val.pointer("/data/audio_url")).and_then(Value::as_str).unwrap_or("");
    if audio_str.starts_with("http://") || audio_str.starts_with("https://") {
        return download_audio_url(root, audio_str, api_key).await;
    }
    if let Some(bytes) = decode_hex_bytes(audio_str) { return Ok(bytes); }
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(audio_str.trim()) {
        if !bytes.is_empty() { return Ok(bytes); }
    }
    Err(AppError::llm("MiniMax 未返回有效音频数据"))
}

/// 调用 APIMart 兼容协议（Suno / Lyria FlowMusic）。
pub async fn call_apimart_music(
    root: &Path, base_url: &str, api_key: &str, model: &str, is_lyria: bool, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let ep = format!("{base_url}/music/generations");
    let client = build_routed_http_client(root, &ep, 60, None)?;
    let body = if is_lyria {
        json!({
            "model": if model.is_empty() { "flowmusic" } else { model }, "version": "lyria-3.5",
            "prompt": compiled.style_prompt, "lyrics": compiled.lyrics,
            "title": intent.title, "length": intent.duration_sec.unwrap_or(60).clamp(15, 240)
        })
    } else {
        let ver = model.strip_prefix("suno-").unwrap_or(if model.is_empty() { "v6" } else { model });
        json!({
            "model": "suno", "version": ver, "custom": !compiled.lyrics.trim().is_empty(),
            "prompt": if compiled.lyrics.trim().is_empty() { &compiled.style_prompt } else { &compiled.lyrics },
            "style": compiled.style_prompt, "title": intent.title, "instrumental": compiled.is_instrumental
        })
    };
    let resp = client.post(&ep).bearer_auth(api_key).json(&body).send().await
        .map_err(|e| AppError::llm(format!("提交音乐任务失败: {e}")))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(AppError::llm(format!("提交音乐任务失败 (HTTP {code}): {}", txt.chars().take(240).collect::<String>())));
    }
    let sub: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    let task_id = sub.pointer("/data/0/task_id").or_else(|| sub.get("task_id")).and_then(Value::as_str)
        .ok_or_else(|| AppError::llm("接口未返回 task_id"))?.to_string();
    let poll_url = format!("{base_url}/music/tasks/{task_id}?language=zh");
    for _ in 0..80 {
        sleep(Duration::from_secs(3)).await;
        let pv: Value = client.get(&poll_url).bearer_auth(api_key).send().await.map_err(|e| AppError::llm(e.to_string()))?.json().await.unwrap_or(Value::Null);
        let task = pv.get("data").filter(|d| d.is_object()).unwrap_or(&pv);
        let st = task.get("status").and_then(Value::as_str).unwrap_or("");
        if st == "completed" || st == "succeeded" {
            let url = task.pointer("/result/music/0/audio_url").or_else(|| task.pointer("/result/music/0/url")).or_else(|| task.pointer("/result/music/0/wav_url")).and_then(Value::as_str)
                .ok_or_else(|| AppError::llm("任务完成但未返回音频 URL"))?;
            return download_audio_url(root, url, api_key).await;
        }
        if matches!(st, "failed" | "error" | "cancelled") {
            let msg = task.pointer("/error/message").or_else(|| task.get("error")).and_then(Value::as_str).unwrap_or(st);
            return Err(AppError::llm(format!("音乐任务失败: {msg}")));
        }
    }
    Err(AppError::llm("音乐生成超时（已等待 4 分钟）"))
}

/// 调用 LibAPI Suno 协议。
pub async fn call_libapi_suno(
    root: &Path, base_url: &str, api_key: &str, model: &str, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let origin = base_url.trim_end_matches("/v1");
    let ep = format!("{origin}/api/v1/model-runtime/invoke");
    let client = build_routed_http_client(root, &ep, 60, None)?;
    let ver = if model.starts_with("chirp-") { model } else { "chirp-v6" };
    let body = json!({
        "model_id": "music", "modality": "audio",
        "params": {
            "mode": if compiled.is_instrumental { "instrumental" } else { "song" },
            "version": ver, "title": intent.title, "prompt": compiled.style_prompt, "lyrics": compiled.lyrics
        }
    });
    let resp = client.post(&ep).bearer_auth(api_key).json(&body).send().await.map_err(|e| AppError::llm(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("LibAPI Suno 提交失败: HTTP {}", resp.status().as_u16())));
    }
    let sub: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    let task_id = sub.get("task_id").and_then(Value::as_str).ok_or_else(|| AppError::llm("LibAPI 未返回 task_id"))?;
    let poll_url = format!("{origin}/v1/tasks/{task_id}");
    for _ in 0..80 {
        sleep(Duration::from_secs(3)).await;
        let pv: Value = client.get(&poll_url).bearer_auth(api_key).send().await.map_err(|e| AppError::llm(e.to_string()))?.json().await.unwrap_or(Value::Null);
        let st = pv.get("status").and_then(Value::as_str).unwrap_or("");
        if st == "completed" {
            let url = pv.get("output_url").and_then(Value::as_str).ok_or_else(|| AppError::llm("LibAPI 未返回 output_url"))?;
            return download_audio_url(root, url, api_key).await;
        }
        if st == "failed" {
            return Err(AppError::llm(format!("LibAPI 音乐生成失败: {}", pv.get("error").and_then(Value::as_str).unwrap_or("failed"))));
        }
    }
    Err(AppError::llm("LibAPI 音乐生成超时"))
}

/// 调用通用 NewAPI / Suno-API 中转协议（`/suno/submit/music` + `/suno/fetch/{id}`）。
pub async fn call_suno_newapi(
    root: &Path, base_url: &str, api_key: &str, model: &str, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let ep = format!("{base_url}/suno/submit/music");
    let client = build_routed_http_client(root, &ep, 60, None)?;
    let body = json!({
        "mv": if model.is_empty() { "chirp-v5" } else { model }, "title": intent.title,
        "tags": compiled.style_prompt, "prompt": compiled.lyrics, "make_instrumental": compiled.is_instrumental
    });
    let resp = client.post(&ep).bearer_auth(api_key).json(&body).send().await.map_err(|e| AppError::llm(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("Suno 中转提交失败: HTTP {}", resp.status().as_u16())));
    }
    let sub: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    let tid = sub.get("data").and_then(Value::as_str).or_else(|| sub.get("task_id").and_then(Value::as_str))
        .ok_or_else(|| AppError::llm("Suno 中转未返回任务 ID"))?;
    let poll = format!("{base_url}/suno/fetch/{tid}");
    for _ in 0..80 {
        sleep(Duration::from_secs(3)).await;
        let pv: Value = client.get(&poll).bearer_auth(api_key).send().await.map_err(|e| AppError::llm(e.to_string()))?.json().await.unwrap_or(Value::Null);
        let st = pv.pointer("/data/status").or_else(|| pv.get("status")).and_then(Value::as_str).unwrap_or("");
        if st.eq_ignore_ascii_case("SUCCESS") || st.eq_ignore_ascii_case("completed") {
            let url = pv.pointer("/data/data/0/audio_url").or_else(|| pv.pointer("/data/audio_url")).and_then(Value::as_str)
                .ok_or_else(|| AppError::llm("Suno 中转完成但未返回 audio_url"))?;
            return download_audio_url(root, url, api_key).await;
        }
        if st.eq_ignore_ascii_case("FAILURE") || st.eq_ignore_ascii_case("FAILED") {
            return Err(AppError::llm("Suno 中转生成失败"));
        }
    }
    Err(AppError::llm("Suno 中转生成超时"))
}

/// 调用 ACE-Step 1.5 本地服务或 ACEMusic 官服/中转（`/release_task` + `/query_result`）。
pub async fn call_ace_step(
    root: &Path, base_url: &str, api_key: &str, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let ep = format!("{base_url}/release_task");
    let client = build_routed_http_client(root, &ep, 60, None)?;
    let mut body = json!({
        "prompt": compiled.style_prompt, "lyrics": compiled.lyrics,
        "audio_duration": intent.duration_sec.unwrap_or(45).clamp(10, 300), "audio_format": "mp3"
    });
    if !api_key.is_empty() { body["ai_token"] = json!(api_key); }
    let mut req = client.post(&ep).json(&body);
    if !api_key.is_empty() { req = req.bearer_auth(api_key); }
    let resp = req.send().await.map_err(|e| AppError::llm(format!("连接 ACE-Step / ACEMusic 失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("ACE-Step 提交失败: HTTP {}", resp.status().as_u16())));
    }
    let sub: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    let tid = sub.pointer("/data/task_id").or_else(|| sub.get("task_id")).and_then(Value::as_str)
        .ok_or_else(|| AppError::llm("ACE-Step 未返回 task_id"))?.to_string();
    let poll = format!("{base_url}/query_result");
    for _ in 0..90 {
        sleep(Duration::from_secs(3)).await;
        let mut q = client.post(&poll).json(&json!({ "task_id_list": [&tid] }));
        if !api_key.is_empty() { q = q.bearer_auth(api_key); }
        let pv: Value = q.send().await.map_err(|e| AppError::llm(e.to_string()))?.json().await.unwrap_or(Value::Null);
        let item = pv.pointer("/data/0").unwrap_or(&pv);
        let st = item.get("status").and_then(Value::as_i64).unwrap_or(0);
        if st == 1 {
            let res_str = item.get("result").and_then(Value::as_str).unwrap_or("");
            let res_val: Value = serde_json::from_str(res_str).unwrap_or_else(|_| item.get("result").cloned().unwrap_or(Value::Null));
            let first = res_val.as_array().and_then(|a| a.first()).unwrap_or(&res_val);
            let file = first.get("file").or_else(|| first.get("audio_url")).or_else(|| first.get("url")).and_then(Value::as_str)
                .ok_or_else(|| AppError::llm("ACE-Step 完成但未返回音频路径"))?;
            let dl_url = if file.starts_with("http://") || file.starts_with("https://") { file.to_string() }
                else if file.starts_with('/') { format!("{base_url}{file}") }
                else { format!("{base_url}/v1/audio?path={file}") };
            return download_audio_url(root, &dl_url, api_key).await;
        }
        if st == 2 { return Err(AppError::llm("ACE-Step 音乐生成失败")); }
    }
    Err(AppError::llm("ACE-Step 生成超时"))
}

/// 调用 Google Lyria (Gemini) 或本地/通用 OpenAI 风格音频生成接口（YuE / DiffRhythm / HeartMuLa / 自定义）。
pub async fn call_lyria_or_generic(
    root: &Path, base_url: &str, api_key: &str, model: &str, is_gemini: bool, intent: &MusicPromptIntent, compiled: &CompiledMusicPrompt,
) -> AppResult<Vec<u8>> {
    let ep = if is_gemini {
        let m = if model.is_empty() { "lyria-4" } else { model };
        let clean_base = base_url.trim_end_matches('/');
        let v1beta_base = if clean_base.ends_with("/v1beta") {
            clean_base.to_string()
        } else if let Some(stripped) = clean_base.strip_suffix("/v1") {
            format!("{stripped}/v1beta")
        } else {
            format!("{clean_base}/v1beta")
        };
        format!("{v1beta_base}/models/{m}:generateContent")
    } else if base_url.ends_with("/generate") || base_url.ends_with("/generations") {
        base_url.to_string()
    } else {
        format!("{base_url}/v1/audio/generations")
    };
    let client = build_routed_http_client(root, &ep, 180, None)?;
    let full_prompt = if compiled.lyrics.trim().is_empty() {
        compiled.style_prompt.clone()
    } else {
        format!("{}\n\nLyrics:\n{}", compiled.style_prompt, compiled.lyrics)
    };
    let body = if is_gemini {
        json!({ "contents": [{ "role": "user", "parts": [{ "text": full_prompt }] }] })
    } else {
        json!({
            "model": model, "prompt": compiled.style_prompt, "lyrics": compiled.lyrics,
            "is_instrumental": compiled.is_instrumental, "duration": intent.duration_sec.unwrap_or(45)
        })
    };
    let mut req = client.post(&ep).json(&body);
    if !api_key.is_empty() {
        req = if is_gemini { req.header("x-goog-api-key", api_key) } else { req.bearer_auth(api_key) };
    }
    let resp = req.send().await.map_err(|e| AppError::llm(format!("音乐接口调用失败: {e}")))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(AppError::llm(format!("音乐生成失败 (HTTP {code}): {}", txt.chars().take(240).collect::<String>())));
    }
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if ct.starts_with("audio/") || ct.contains("octet-stream") {
        return resp.bytes().await.map(|b| b.to_vec()).map_err(|e| AppError::llm(e.to_string()));
    }
    let val: Value = resp.json().await.map_err(|e| AppError::llm(e.to_string()))?;
    let gemini_b64 = val
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .and_then(|parts| {
            parts.iter().find_map(|p| {
                p.pointer("/inlineData/data")
                    .or_else(|| p.pointer("/inline_data/data"))
                    .and_then(Value::as_str)
            })
        });
    if let Some(b64) = gemini_b64
        .or_else(|| val.get("audio_base64").and_then(Value::as_str))
        .or_else(|| val.pointer("/data/0/b64_json").and_then(Value::as_str))
    {
        return base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|e| AppError::llm(e.to_string()));
    }
    if let Some(url) = val.pointer("/data/0/url").or_else(|| val.get("audio_url")).or_else(|| val.get("url")).and_then(Value::as_str) {
        return download_audio_url(root, url, api_key).await;
    }
    Err(AppError::llm("接口未返回音频流、Base64 或可下载 URL"))
}
