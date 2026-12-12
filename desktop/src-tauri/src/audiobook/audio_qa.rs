//! 可选 1 轮多模态盲听 Audio QA 质检器 —— 自动压缩长音频为 64kbps 单声道 + 503/429 自动退避重试。

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use super::render_job::CheckedCommand;
use std::time::Duration;

use crate::audiobook::catalog::{find_media_binary, load_presets};
use crate::audiobook::script_compiler::{format_tts_text, is_narrator, sanitize_line_tags};
use crate::audiobook::{AudiobookLine, AudiobookMixConfig};
use crate::novel::json_parser::extract_json_payload;
use crate::security::audio_config::ResolvedAudioCreds;
use crate::security::role_config::build_routed_http_client;

pub const PASS_SCORE_THRESHOLD: f64 = 8.5;

#[derive(Debug, Clone, Deserialize)]
pub struct QaLineRepair {
    pub index: usize,
    #[serde(default)]
    pub new_text: String,
    #[serde(default)]
    pub new_tts_text: String,
    #[serde(default)]
    pub new_tags: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct QaMixRepair {
    pub bgm_volume: Option<f64>,
    pub scene_gap_ms: Option<u32>,
    pub mute_pad_after_ms: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct BlindQaResult {
    pub skipped: bool,
    pub overall_score: Option<f64>,
    pub verdict: String,
    pub summary: String,
    pub line_repairs: Vec<QaLineRepair>,
    pub mix_repairs: QaMixRepair,
}

impl BlindQaResult {
    fn skipped(reason: impl Into<String>) -> Self {
        Self {
            skipped: true,
            overall_score: None,
            verdict: "SKIPPED".to_string(),
            summary: reason.into(),
            line_repairs: Vec::new(),
            mix_repairs: QaMixRepair::default(),
        }
    }
}

/// 若成品 MP3 大于 4MB（如 9 分钟长章节），先转 64kbps 单声道临时压缩件供盲听，防止 Base64 超限/503。
fn read_qa_audio_bytes(mp3_path: &Path) -> Option<Vec<u8>> {
    let meta_len = fs::metadata(mp3_path).ok()?.len();
    if meta_len <= 4 * 1024 * 1024 {
        return super::stream::small(mp3_path,4*1024*1024).ok();
    }
    if let Some(ffmpeg) = find_media_binary("ffmpeg") {
        let tmp = mp3_path.with_extension("qa64k.mp3");
        let ok = Command::new(ffmpeg)
            .args(["-y", "-v", "error", "-i"])
            .arg(mp3_path)
            .args(["-ac", "1", "-ar", "24000", "-b:a", "64k"])
            .arg(&tmp)
            .checked_output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            let bytes = super::stream::small(&tmp,8*1024*1024).ok();
            let _ = fs::remove_file(&tmp);
            if let Some(b) = bytes.filter(|v| v.len() > 1000) {
                return Some(b);
            }
        }
        let _ = fs::remove_file(&tmp);
    }
    None
}

fn is_retryable_status(code: u16) -> bool {
    matches!(code, 429 | 500 | 502 | 503 | 504)
}

/// 盲听成品 `.mp3` 并返回客观评分与定向修复指令（支持 503/429 自动重试 2 次）。
pub async fn run_blind_audio_judge(
    creds: &ResolvedAudioCreds,
    mp3_path: &Path,
    lines: &[AudiobookLine],
    mix_cfg: &AudiobookMixConfig,
) -> BlindQaResult {
    if !creds.audio_qa_enabled {
        return BlindQaResult::skipped("用户已在设置中关闭盲听质检，跳过");
    }
    if creds.audio_qa_api_key.trim().is_empty() || creds.audio_qa_model.trim().is_empty() {
        return BlindQaResult::skipped("未配置盲听质检密钥或模型，已自动跳过质检");
    }
    let Some(bytes) = read_qa_audio_bytes(mp3_path) else {
        return BlindQaResult::skipped("无法读取待检 MP3 文件");
    };
    let mp3_b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    let compact_lines: Vec<Value> = lines
        .iter()
        .map(|l| json!({"index": l.index, "speaker": l.speaker, "text": l.text, "sfxOnly": l.sfx_only}))
        .collect();
    let lines_json = serde_json::to_string(&compact_lines).unwrap_or_else(|_| "[]".to_string());
    let mix_json = serde_json::to_string(mix_cfg).unwrap_or_else(|_| "{}".to_string());

    let prompt = format!(
        "你是顶级商业有声剧终审听觉质检导演（Audio QA Judge）。\n请认真盲听这段 .mp3 音频，逐字对照剧本严格检查（存在以下任一明显缺陷则 overall_score 必须 < 8.5 且 verdict=REPAIR）：\n1. 声场一致性：旁白与各角色必须同为近场干声，严禁出现空旷大厅混响/教堂回声与干声割裂；\n2. 响度与音质：各角色之间音量必须均衡，严禁突然尖叫爆音刺耳或某角色闷声过小；\n3. 读音与人称归属：严禁吞字截断、严禁第三人称动作描写错用角色声音念出；\n4. 重呼吸与断句：旁白严禁重吸气或诡异慢速拖腔断句（当前混音参数：{mix_json}）。\n\n剧本台词列表：\n{lines_json}\n\n严格输出 JSON（最多只重录 3 句最影响听感的问题行；若已达商业水准 overall_score >= 8.5 则 verdict=PASS 且 line_repairs 为空）：\n{{\"overall_score\": 8.8, \"verdict\": \"PASS 或 REPAIR\", \"summary\": \"2句总评\", \"line_repairs\": [{{\"index\": 0, \"new_text\": \"修改后纯文本\", \"new_tags\": []}}], \"mix_repairs\": {{\"bgm_volume\": 0.38, \"scene_gap_ms\": 850, \"mute_pad_after_ms\": 320}}}}"
    );

    let (url, payload, is_openai) = if creds.audio_qa_protocol == "openai_chat" {
        let base = creds.audio_qa_base_url.trim().trim_end_matches('/');
        (
            format!("{base}/chat/completions"),
            json!({
                "model": creds.audio_qa_model.trim(),
                "temperature": 0.2,
                "messages": [{
                    "role": "user",
                    "content": [
                        {"type": "text", "text": prompt},
                        {"type": "input_audio", "input_audio": {"data": mp3_b64, "format": "mp3"}}
                    ]
                }]
            }),
            true,
        )
    } else {
        let base = creds.audio_qa_base_url.trim().trim_end_matches('/').trim_end_matches("/openai");
        (
            format!("{base}/models/{}:generateContent", creds.audio_qa_model.trim()),
            json!({
                "contents": [{
                    "parts": [
                        {"text": prompt},
                        {"inlineData": {"mimeType": "audio/mp3", "data": mp3_b64}}
                    ]
                }],
                "generationConfig": {
                    "responseMimeType": "application/json",
                    "temperature": 0.2,
                    "thinkingConfig": {"thinkingBudget": 1024}
                }
            }),
            false,
        )
    };

    let Ok(client) = build_routed_http_client(&creds.workspace_root, &url, 120, None) else {
        return BlindQaResult::skipped("初始化盲听客户端失败");
    };

    let mut raw_txt = String::new();
    let mut last_err = String::new();
    for attempt in 0..3u64 {
        let req = if is_openai {
            client.post(&url).bearer_auth(creds.audio_qa_api_key.trim()).json(&payload)
        } else {
            client.post(&url).header("x-goog-api-key", creds.audio_qa_api_key.trim()).json(&payload)
        };
        match req.send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        raw_txt = if is_openai {
                            val.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("").to_string()
                        } else {
                            val.pointer("/candidates/0/content/parts/0/text").and_then(Value::as_str).unwrap_or("").to_string()
                        };
                        break;
                    }
                    last_err = "解析盲听响应失败".to_string();
                } else {
                    last_err = format!("盲听接口返回 HTTP {code}");
                    if is_retryable_status(code) && attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(2 * (attempt + 1))).await;
                        continue;
                    }
                    break;
                }
            }
            Err(_) => {
                last_err = "连接盲听接口失败".to_string();
                if attempt < 2 {
                    tokio::time::sleep(Duration::from_secs(2 * (attempt + 1))).await;
                    continue;
                }
            }
        }
    }

    if raw_txt.trim().is_empty() {
        return BlindQaResult::skipped(format!("{last_err}，保留初版成品"));
    }
    let Ok(parsed) = extract_json_payload(&raw_txt) else {
        return BlindQaResult::skipped("Audio QA 未返回合法 JSON，保留初版成品");
    };
    let overall_score = parsed.get("overall_score").and_then(Value::as_f64);
    let verdict = parsed.get("verdict").and_then(Value::as_str).unwrap_or("PASS").to_ascii_uppercase();
    let summary = parsed.get("summary").and_then(Value::as_str).unwrap_or("听觉质检已完成").to_string();
    let line_repairs: Vec<QaLineRepair> = parsed
        .get("line_repairs")
        .and_then(|v| serde_json::from_value::<Vec<QaLineRepair>>(v.clone()).ok())
        .unwrap_or_default()
        .into_iter()
        .take(3)
        .collect();
    let mix_repairs: QaMixRepair = parsed
        .get("mix_repairs")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    BlindQaResult { skipped: false, overall_score, verdict, summary, line_repairs, mix_repairs }
}

/// 对 QA 修复后的单句重新套用去重呼吸防线，确保旁白永不回流情感标签。
pub fn sanitize_qa_repair(workspace_root: &Path, speaker: &str, repair: &QaLineRepair, provider: &str) -> (String, Vec<String>, String) {
    let presets = load_presets(workspace_root);
    let allowed: HashSet<String> = presets
        .anti_breath_rules
        .allowed_character_tags
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let src_text = if !repair.new_text.trim().is_empty() { repair.new_text.trim() } else { repair.new_tts_text.trim() };
    let (plain, mut tags) = sanitize_line_tags(speaker, src_text, &repair.new_tags, &allowed);
    if is_narrator(speaker) {
        tags.clear();
    }
    let tts_text = format_tts_text(&plain, &tags, provider, speaker);
    (plain, tags, tts_text)
}
