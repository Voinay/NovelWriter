//! 本地 Breeze-TTS-2 推理桥接层（支持本机 CLI 目录直连 + 跨平台 HTTP 服务，支持捏音色与声纹克隆导演控制）。

use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use super::render_job::CheckedCommand;

use crate::audiobook::anti_breath::is_narrator;
use crate::audiobook::catalog::find_media_binary;
use crate::response::{AppError, AppResult};
use crate::security::breeze_config::{
    expand_user_path, find_breeze_cli, inspect_breeze_model_dir, resolve_breeze_config,
    BreezeStatusView, ResolvedBreezeConfig,
};

/// 实时检测本地 Breeze-TTS-2 是否就绪（不依赖文件夹名称，不限定操作系统或量化精度）。
pub async fn probe_breeze_status(workspace_root: &Path) -> BreezeStatusView {
    let cfg = resolve_breeze_config(workspace_root);
    if cfg.mode == "http" {
        let reachable = !cfg.server_url.trim().is_empty() && check_http_health(&cfg.server_url, &cfg.api_key).await;
        let summary = if cfg.server_url.trim().is_empty() {
            "尚未填写本地 HTTP 服务地址".into()
        } else if reachable {
            format!("本地 HTTP 服务已连接 ({})", cfg.server_url)
        } else {
            format!("无法连接到本地服务 {}（请确认服务已启动）", cfg.server_url)
        };
        return BreezeStatusView {
            ready: reachable, active_mode: "http".into(), runtime_found: reachable,
            runtime_path: cfg.server_url, model_dir_valid: reachable,
            model_arch: if reachable { "HTTP Service".into() } else { String::new() },
            model_dtype: String::new(), server_reachable: reachable, summary,
        };
    }
    let cli = find_breeze_cli(&cfg.cli_path);
    let runtime_found = cli.is_some();
    let runtime_path = cli.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let (model_ok, arch, dtype, dir_err) = inspect_breeze_model_dir(&cfg.model_dir);
    let summary = if runtime_found && model_ok {
        format!("本地模型已就绪（{arch} · {dtype}）")
    } else if !model_ok {
        dir_err
    } else {
        "已识别本地模型目录，但未检测到 speech 本地推理命令（请在设置指定路径或切换到本地 HTTP 服务模式）".into()
    };
    BreezeStatusView {
        ready: runtime_found && model_ok, active_mode: "local_cli".into(), runtime_found,
        runtime_path, model_dir_valid: model_ok, model_arch: arch, model_dtype: dtype,
        server_reachable: false, summary,
    }
}

async fn check_http_health(base_url: &str, api_key: &str) -> bool {
    let Ok(client) = reqwest::Client::builder().timeout(std::time::Duration::from_secs(3)).no_proxy().build() else { return false; };
    let clean = base_url.trim_end_matches('/');
    for suffix in ["/health", "/v1/models", ""] {
        let mut req = client.get(format!("{clean}{suffix}"));
        if !api_key.trim().is_empty() { req = req.bearer_auth(api_key.trim()); }
        if let Ok(resp) = req.send().await {
            if resp.status().is_success() || resp.status().as_u16() == 405 { return true; }
        }
    }
    false
}

/// 将 18 种有声工坊情绪标签、内心独白与方言锁映射为 Breeze-TTS-2 自然语言导演指令。
/// 若角色已锁定参考音（`has_locked_ref`），普通句与旁白不再塞入冗长人设词，避免过度戏剧化停顿与混响。
pub fn tags_to_breeze_instruct(
    speaker: &str,
    tags: &[String],
    dialect: &str,
    inner_thought: bool,
    fallback_prompt: &str,
    has_locked_ref: bool,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let d = dialect.trim();
    if !d.is_empty() && !d.contains("普通话") {
        parts.push(format!("使用{d}口音"));
    }
    if inner_thought && !has_locked_ref {
        // 无锁定声纹时才补明亮短指令；已锁定声纹则走纯克隆零漂移
        parts.push("自然口语，声音清晰明亮，语速轻快".to_string());
    }
    if !is_narrator(speaker) {
        for raw in tags {
            let low = raw.trim().to_ascii_lowercase();
            if inner_thought && matches!(low.as_str(), "soft tone" | "gentle" | "calm") {
                continue;
            }
            let mapped = match low.as_str() {
                "whispering" | "whisper" => "压低声音悄声说话，吐字依然清晰",
                "angry" => "语气愤怒沉重，保持清晰不破音",
                "shouting" => "情绪激动提高音量喊出，吐字清晰不破音",
                "sad" => "语气低落忧伤，吐字清晰自然",
                "crying" => "声音带哭腔哽咽，吐字清晰",
                "laughing" | "laugh" => "带着自然笑声，轻松明快",
                "chuckle" => "嘴角带笑轻笑一声，略带调侃",
                "sarcastic" | "mocking" => "带着冷笑与嘲讽，语气犀利",
                "nervous" => "语气急促紧张，带着不安",
                "fearful" => "声音发紧充满警惕，吐字清晰",
                "excited" => "语气兴奋昂扬，语速偏快",
                "soft tone" | "gentle" => "自然口语，声音清晰明亮",
                "serious" => "语气严肃沉稳，坚定有力",
                "surprised" => "语气惊讶，带着明显的意外感",
                "sigh" => "语气无奈自嘲，口语清晰饱满",
                "cold" => "语气冰冷克制，疏离清晰",
                other if !other.is_empty() => other,
                _ => "",
            };
            if !mapped.is_empty() {
                parts.push(mapped.to_string());
            }
        }
    }
    if parts.is_empty() {
        if has_locked_ref {
            // 官方 Breeze-TTS-2 纯克隆模式：有锁定参考音且无额外情绪/方言指令时，不传 --instruct 且 cfg=1.0，彻底杜绝音色中途漂移
            return String::new();
        }
        let fb = fallback_prompt.trim();
        if !fb.is_empty() {
            return append_dry_studio_guard(&fb.chars().take(120).collect::<String>());
        }
        return if is_narrator(speaker) {
            "一位松弛接地气的成年男性有声书讲书人，使用标准普通话，声音温暖清晰，口语自然生动。".to_string()
        } else {
            "一位声音清晰自然的成年人，使用标准普通话，语气温和流畅，表达自然。".to_string()
        };
    }
    parts.join("，")
}

/// 清理捏音色提示词：移除容易触发反向漂移的否定词与录音棚工程黑话，保留自然语言选角描述。
pub fn append_dry_studio_guard(instruct: &str) -> String {
    let mut clean = instruct.trim().to_string();
    const NOISY: &[&str] = &[
        "，近场录音棚贴麦纯干声，绝对无混响无回声，自然室内对话音量不喊叫",
        "近场录音棚贴麦纯干声，绝对无混响无回声，自然室内对话音量不喊叫",
        "，近场棚录纯干声无混响", "近场棚录纯干声无混响",
        "，近场贴麦纯干声无混响", "近场贴麦纯干声无混响",
        "，近场贴麦干声无混响", "近场贴麦干声无混响",
        "，声音靠前不发虚", "，不发虚", "，不刺耳", "，不破音", "，不喊叫", "，不夸张",
    ];
    for noisy in NOISY {
        clean = clean.replace(noisy, "");
    }
    let trimmed = clean.trim().trim_matches(|c: char| matches!(c, '，' | ',' | ' '));
    if trimmed.is_empty() {
        return "一位声音清晰自然的成年人，使用标准普通话，语气温和流畅，表达自然。".to_string();
    }
    trimmed.to_string()
}

/// 统一将参考音频净化为 24kHz 单声道 `-18 LUFS` 干声 WAV（高通+轻降噪+响度归一，按 mtime 缓存）。
fn ensure_wav_reference(ref_path: &Path) -> AppResult<PathBuf> {
    let wav_cache = ref_path.with_extension("breeze_clean_24k.wav");
    if wav_cache.is_file()
        && fs::metadata(ref_path).and_then(|m| m.modified()).ok()
            <= fs::metadata(&wav_cache).and_then(|m| m.modified()).ok()
    {
        return Ok(wav_cache);
    }
    let Some(ffmpeg) = find_media_binary("ffmpeg") else {
        if ref_path.extension().and_then(|s| s.to_str()).map(|e| e.eq_ignore_ascii_case("wav")).unwrap_or(false) {
            return Ok(ref_path.to_path_buf());
        }
        return Err(AppError::io("转换非 WAV 参考音频需要 ffmpeg，请先安装 ffmpeg 或上传 .wav 文件"));
    };
    let out = Command::new(ffmpeg)
        .args(["-y", "-i"])
        .arg(ref_path)
        .args([
            "-ac", "1", "-ar", "24000",
            "-af", "highpass=f=85,afftdn=nf=-28,loudnorm=I=-18:TP=-2.0:LRA=7",
            "-c:a", "pcm_s16le",
        ])
        .arg(&wav_cache)
        .checked_output()
        .map_err(|e| AppError::io(format!("净化参考音频为 24kHz 干声 WAV 失败: {e}")))?;
    if !out.status.success() {
        return Err(AppError::io("ffmpeg 净化参考音频为 24kHz WAV 失败"));
    }
    Ok(wav_cache)
}

/// 纯文字捏音色生成 WAV（自动追加近场干声锁，供 ④ 角色音色面板试听与一键锁定定妆参考音）。
pub async fn breeze_design_voice_wav(
    cfg: &ResolvedBreezeConfig, instruct: &str, text: &str, seed: u32, out_wav: &Path,
) -> AppResult<()> {
    if let Some(parent) = out_wav.parent() { fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?; }
    let guarded = append_dry_studio_guard(instruct);
    if cfg.mode == "http" { return invoke_breeze_http(cfg, None, "", &guarded, text, seed, false, "wav", out_wav).await; }
    invoke_breeze_cli(cfg, None, "", &guarded, text, seed, false, out_wav).await
}

/// 合成单句有声读物 `.mp3`（有锁定参考音则走低漂移 Voice Clone + Voice Direction，否则走 Voice Design）。
#[allow(clippy::too_many_arguments)]
pub async fn breeze_synthesize_line_mp3(
    cfg: &ResolvedBreezeConfig, ref_audio_opt: Option<&Path>, ref_text: &str,
    instruct: &str, text: &str, seed: u32, emotional: bool, out_mp3: &Path,
) -> AppResult<()> {
    if let Some(parent) = out_mp3.parent() { fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?; }
    let destination = out_mp3;
    let stage = super::publication::Stage::new(destination)?;
    let out_mp3 = &stage.dir.join("voice.mp3");
    let use_ref = ref_audio_opt.filter(|p| p.is_file() && !ref_text.trim().is_empty());
    if cfg.mode == "http" {
        invoke_breeze_http(cfg, use_ref, ref_text, instruct, text, seed, emotional, "mp3", out_mp3).await?;
    } else {
        let tmp_wav = out_mp3.with_extension("breeze_tmp.wav");
        let wav_ref = match use_ref { Some(p) => Some(ensure_wav_reference(p)?), None => None };
        invoke_breeze_cli(cfg, wav_ref.as_deref(), ref_text, instruct, text, seed, emotional, &tmp_wav).await?;
        convert_wav_to_mp3(&tmp_wav, out_mp3)?;
        let _ = fs::remove_file(&tmp_wav);
    }
    let plain_len = text.chars().filter(|c| !c.is_ascii_punctuation() && !c.is_whitespace()).count();
    super::stream::finish(out_mp3, destination, plain_len <= 3)
}

#[allow(clippy::too_many_arguments)]
async fn invoke_breeze_cli(
    cfg: &ResolvedBreezeConfig, ref_wav: Option<&Path>, ref_text: &str,
    instruct: &str, text: &str, seed: u32, emotional: bool, out_wav: &Path,
) -> AppResult<()> {
    let cli = find_breeze_cli(&cfg.cli_path)
        .ok_or_else(|| AppError::creds("未检测到本地 speech 推理命令，请先在「配置语音/代理 → 本地 Breeze TTS 2」检查路径"))?;
    let (ok, _, _, err_msg) = inspect_breeze_model_dir(&cfg.model_dir);
    if !ok { return Err(AppError::creds(format!("本地 Breeze 模型目录未就绪：{err_msg}"))); }
    let has_instruct = !instruct.trim().is_empty();
    let (base_temp, top_p, cfg_scale) = match (ref_wav.is_some(), has_instruct || emotional) {
        (false, _) => ("0.85", "0.95", "4.0"), (true, false) => ("0.75", "0.90", "1.0"), (true, true) => ("0.78", "0.90", "1.6"),
    };
    let model_dir = expand_user_path(&cfg.model_dir);
    let (ref_owned, ref_txt_owned, instr_owned, text_owned, out_owned) = (
        ref_wav.map(PathBuf::from),
        ref_text.trim().to_string(),
        instruct.trim().to_string(),
        text.trim().replace("——", "，"),
        out_wav.to_path_buf(),
    );

    let work = move || -> std::io::Result<std::process::Output> {
        let mut last_out = None;
        for attempt in 0..2u32 {
            let cur_seed = seed.wrapping_add(attempt * 17);
            let cur_temp = if attempt == 0 { base_temp } else { "0.75" };
            let cur_text = if attempt > 0 && !text_owned.ends_with(['。', '！', '？', '!', '?', '…', '—']) {
                format!("{text_owned}。")
            } else {
                text_owned.clone()
            };
            let mut cmd = Command::new(&cli);
            cmd.args(["speak", "--engine", "breeze", "--breeze-bundle-dir"])
                .arg(&model_dir)
                .args([
                    "--breeze-seed", &cur_seed.to_string(),
                    "--breeze-temperature", cur_temp,
                    "--breeze-top-p", top_p,
                    "--breeze-cfg-scale", cfg_scale,
                ]);
            if let Some(rp) = ref_owned.as_deref() {
                cmd.arg("--voice-sample").arg(rp);
                cmd.args(["--breeze-reference-text", &ref_txt_owned]);
            }
            if !instr_owned.is_empty() {
                cmd.args(["--instruct", &instr_owned]);
            }
            cmd.arg("-o").arg(&out_owned).arg(&cur_text);
            let out = cmd.checked_output()?;
            if out.status.success() && out_owned.is_file() {
                return Ok(out);
            }
            last_out = Some(out);
        }
        Ok(last_out.expect("at least one attempt"))
    };
    let output = if super::render_job::active() { work() } else {
        tokio::task::spawn_blocking(work).await.map_err(|e| AppError::io(e.to_string()))?
    }
    .map_err(|e| AppError::io(format!("启动本地 Breeze 推理进程失败: {e}")))?;

    if !output.status.success() || !out_wav.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() { String::from_utf8_lossy(&output.stdout) } else { stderr };
        let brief: String = detail.trim().chars().take(260).collect();
        return Err(AppError::llm(format!("本地 Breeze 合成失败：{brief}")));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn invoke_breeze_http(
    cfg: &ResolvedBreezeConfig, ref_audio: Option<&Path>, ref_text: &str, instruct: &str,
    text: &str, seed: u32, emotional: bool, fmt: &str, out_file: &Path,
) -> AppResult<()> {
    let base = cfg.server_url.trim().trim_end_matches('/');
    if base.is_empty() { return Err(AppError::creds("未配置本地 Breeze HTTP 服务地址")); }
    let url = if base.ends_with("/audio/speech") || base.ends_with("/tts") { base.to_string() } else { format!("{base}/v1/audio/speech") };
    let has_instruct = !instruct.trim().is_empty();
    let (temp, cfg_scale) = match (ref_audio.is_some(), has_instruct || emotional) {
        (false, _) => (0.85, 4.0), (true, false) => (0.75, 1.0), (true, true) => (0.78, 1.6),
    };
    let mut payload = json!({
        "model": "breeze-tts-2", "input": text.trim(),
        "seed": seed, "temperature": temp, "cfg_scale": cfg_scale, "response_format": fmt
    });
    if has_instruct {
        payload["instruct"] = Value::String(instruct.trim().to_string());
    }
    if let Some(rp) = ref_audio {
        {
            let bytes = super::stream::small(rp,25*1024*1024)?;
            payload["reference_audio_base64"] = Value::String(base64::engine::general_purpose::STANDARD.encode(bytes));
            payload["reference_text"] = Value::String(ref_text.trim().to_string());
        }
    }
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(180)).no_proxy().build().map_err(|e| AppError::io(e.to_string()))?;
    let mut req = client.post(&url).json(&payload);
    if !cfg.api_key.trim().is_empty() { req = req.bearer_auth(cfg.api_key.trim()); }
    let resp = req.send().await.map_err(|e| AppError::llm(format!("本地 Breeze HTTP 服务连接失败 ({url}): {e}")))?;
    let status = resp.status();
    let content_type = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if status.is_success() && !content_type.contains("application/json") {
        return super::stream::binary(resp,out_file).await;
    }
    let bytes = super::stream::bounded(resp).await?;
    if !status.is_success() {
        let preview: String = String::from_utf8_lossy(&bytes).chars().take(240).collect();
        return Err(AppError::llm(format!("本地 Breeze HTTP 返回错误 (HTTP {}): {preview}", status.as_u16())));
    }
    let audio_bytes = {
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| AppError::llm(e.to_string()))?;
        let b64 = v.get("audio_base64").or_else(|| v.get("audio")).and_then(Value::as_str)
            .ok_or_else(|| AppError::llm("本地 Breeze HTTP JSON 响应中缺少 audio_base64"))?;
        base64::engine::general_purpose::STANDARD.decode(b64.split_once(',').map(|(_, b)| b).unwrap_or(b64).trim())
            .map_err(|e| AppError::llm(format!("解析 HTTP 音频 Base64 失败: {e}")))?
    };
    if audio_bytes.len() < 400 { return Err(AppError::llm("本地 Breeze HTTP 返回音频过短或为空")); }
    fs::write(out_file, audio_bytes).map_err(|e| AppError::io(e.to_string()))
}

fn convert_wav_to_mp3(in_wav: &Path, out_mp3: &Path) -> AppResult<()> {
    let ffmpeg = find_media_binary("ffmpeg").ok_or_else(|| AppError::io("未检测到 ffmpeg，无法将本地 Breeze WAV 转为 MP3"))?;
    let out = Command::new(ffmpeg).args(["-y", "-i"]).arg(in_wav).args(["-c:a", "libmp3lame", "-b:a", "192k"]).arg(out_mp3)
        .checked_output().map_err(|e| AppError::io(format!("执行 ffmpeg 转码失败: {e}")))?;
    if !out.status.success() || !out_mp3.is_file() { return Err(AppError::io("ffmpeg 将 Breeze WAV 转为 MP3 失败")); }
    Ok(())
}
