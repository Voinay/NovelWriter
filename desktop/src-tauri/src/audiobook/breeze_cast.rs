//! ④ 角色音色面板 → ⑤ 有声工坊本地 Breeze-TTS-2 声纹衔接桥。
//!
//! 统一复用 `drama/voice_casting.json` 中每个角色（含默认开启的「旁白」）已锁定的本地参考声纹、参考台词与捏音色提示词。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::anti_breath::is_narrator;
use crate::audiobook::breeze_local::{breeze_synthesize_line_mp3, tags_to_breeze_instruct};
use crate::audiobook::store::clip_cache_name;
use crate::audiobook::{AudiobookCharacter, AudiobookLine, AudiobookScript, VoiceCastEntry};
use crate::drama::normalizer::{normalize_styled_assets, normalize_voice_cast};
use crate::novel::storage::{atomic_write_json, read_json_opt};
use crate::response::AppResult;
use crate::security::breeze_config::ResolvedBreezeConfig;

/// 单个说话人在 ④ 角色音色面板中配置好的本地 Breeze 声音档案。
#[derive(Debug, Clone)]
pub struct BreezeSpeakerProfile {
    pub speaker: String,
    pub ref_audio_path: Option<PathBuf>,
    pub ref_file_name: String,
    pub ref_text: String,
    pub design_prompt: String,
    pub dialect: String,
    pub ref_fingerprint: String,
}

fn compute_file_fingerprint(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return "missing".to_string();
    };
    let len = meta.len();
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{len}-{secs}")
}

fn strip_name_paren(raw: &str) -> &str {
    raw.trim()
        .split(['（', '('])
        .next()
        .unwrap_or(raw.trim())
        .trim()
}

/// 读取项目 ④ 角色音色面板中全部角色（及旁白）的本地参考声纹与提示词映射。
pub fn load_project_breeze_cast(proj_dir: &Path) -> HashMap<String, BreezeSpeakerProfile> {
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(
        read_json_opt(&proj_dir.join("drama").join("styled_assets.json")),
        &bible,
        None,
    );
    let cast = normalize_voice_cast(
        read_json_opt(&proj_dir.join("drama").join("voice_casting.json")),
        &bible,
        Some(&styled),
    );
    let narrator_enabled = cast
        .get("narrator_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let mut out = HashMap::new();
    let Some(arr) = cast.get("characters").and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        let name = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let is_nar = item.get("is_narrator").and_then(Value::as_bool).unwrap_or(false) || is_narrator(name);
        if is_nar && !narrator_enabled {
            continue;
        }
        let rel = item
            .pointer("/local_reference_audio/rel_path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let ref_file_name = item
            .pointer("/local_reference_audio/file_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let ref_path = if !rel.is_empty() {
            let full = proj_dir.join(rel);
            if full.is_file() { Some(full) } else { None }
        } else {
            None
        };
        let ref_fingerprint = ref_path
            .as_deref()
            .map(compute_file_fingerprint)
            .unwrap_or_else(|| "design".to_string());
        let raw_ref_text = item
            .pointer("/voice_samples/primary_timbre/transcript")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let ref_text = Regex::new(r"（[^）]*）|\([^)]*\)|【[^】]*】")
            .map(|re| re.replace_all(raw_ref_text, "").split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|_| raw_ref_text.to_string());
        let design_prompt = item
            .get("voice_design_prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let dialect = item
            .get("language_or_dialect")
            .or_else(|| item.get("dialect_tag"))
            .and_then(Value::as_str)
            .unwrap_or("中文·普通话")
            .trim()
            .to_string();

        let profile = BreezeSpeakerProfile {
            speaker: name.to_string(),
            ref_audio_path: ref_path,
            ref_file_name,
            ref_text,
            design_prompt,
            dialect,
            ref_fingerprint,
        };
        out.insert(name.to_string(), profile.clone());
        let base_name = strip_name_paren(name);
        if !base_name.is_empty() && base_name != name {
            out.entry(base_name.to_string()).or_insert_with(|| profile.clone());
        }
        if is_nar {
            out.entry("旁白".to_string()).or_insert(profile);
        }
    }
    out
}

/// 为有声工坊角色表生成 Breeze 本地音色映射（100% 透传 ④ 角色音色面板的定妆参考音状态）。
pub fn auto_assign_breeze_voices(
    proj_dir: Option<&Path>,
    characters: &[AudiobookCharacter],
) -> HashMap<String, VoiceCastEntry> {
    let profiles = proj_dir.map(load_project_breeze_cast).unwrap_or_default();
    let mut cast = HashMap::new();
    for ch in characters {
        let lookup_key = if is_narrator(&ch.name) { "旁白" } else { ch.name.as_str() };
        if let Some(prof) = profiles.get(lookup_key).or_else(|| profiles.get(&ch.name)) {
            if prof.ref_audio_path.is_some() && !prof.ref_text.is_empty() {
                cast.insert(
                    ch.name.clone(),
                    VoiceCastEntry {
                        voice_id: format!("breeze_ref:{lookup_key}"),
                        voice_name: format!("定妆声纹 · {}", prof.ref_file_name),
                        provider: "breeze".to_string(),
                        reason: "已衔接 ④ 角色音色面板锁定参考音（克隆+导演控制）".to_string(),
                    },
                );
                continue;
            }
            cast.insert(
                ch.name.clone(),
                VoiceCastEntry {
                    voice_id: format!("breeze_design:{lookup_key}"),
                    voice_name: "④ 捏音色提示词直出".to_string(),
                    provider: "breeze".to_string(),
                    reason: "未在 ④ 资产锁定参考声纹，将按提示词直出".to_string(),
                },
            );
        } else {
            cast.insert(
                ch.name.clone(),
                VoiceCastEntry {
                    voice_id: format!("breeze_design:{}", ch.name),
                    voice_name: "自动音色设计".to_string(),
                    provider: "breeze".to_string(),
                    reason: if ch.persona.is_empty() {
                        "可在 ④ 资产 → 角色音色面板锁定专属定妆音".to_string()
                    } else {
                        ch.persona.clone()
                    },
                },
            );
        }
    }
    cast
}

/// 为有声工坊单句计算 Breeze 缓存文件名（包含参考音指纹、声学版本、指令与台词，换定妆音或改情绪自动失效重录）。
pub fn breeze_line_cache_name(
    profiles: &HashMap<String, BreezeSpeakerProfile>,
    ln: &AudiobookLine,
) -> (String, String) {
    let lookup = if is_narrator(&ln.speaker) { "旁白" } else { ln.speaker.as_str() };
    let prof = profiles.get(lookup).or_else(|| profiles.get(&ln.speaker));
    let (fp, dialect, prompt, has_ref) = match prof {
        Some(p) => (
            p.ref_fingerprint.as_str(),
            p.dialect.as_str(),
            p.design_prompt.as_str(),
            p.ref_audio_path.is_some() && !p.ref_text.is_empty(),
        ),
        None => ("none", "中文·普通话", "", false),
    };
    let instruct = tags_to_breeze_instruct(&ln.speaker, &ln.tags, dialect, ln.inner_thought, prompt, has_ref);
    let cache_key = format!("v5|{lookup}|{fp}|{instruct}");
    let fname = clip_cache_name("breeze", "local-breeze", &cache_key, &ln.text);
    (fname, instruct)
}

/// 按 ④ 角色音色面板的锁定声纹 + 本句情绪指令合成单句 `.mp3`（支持自定义随机种子单句重读）。
pub async fn synthesize_breeze_script_line_with_seed(
    cfg: &ResolvedBreezeConfig,
    profiles: &HashMap<String, BreezeSpeakerProfile>,
    ln: &AudiobookLine,
    instruct: &str,
    seed: u32,
    out_mp3: &Path,
) -> AppResult<()> {
    let lookup = if is_narrator(&ln.speaker) { "旁白" } else { ln.speaker.as_str() };
    let prof = profiles.get(lookup).or_else(|| profiles.get(&ln.speaker));
    let (ref_path, ref_text) = match prof {
        Some(p) => (p.ref_audio_path.as_deref(), p.ref_text.as_str()),
        None => (None, ""),
    };
    let emotional = !is_narrator(&ln.speaker) && (!ln.tags.is_empty() || ln.inner_thought);
    breeze_synthesize_line_mp3(cfg, ref_path, ref_text, instruct, &ln.text, seed, emotional, out_mp3).await
}

/// 按默认种子 42 合成单句 `.mp3`。
pub async fn synthesize_breeze_script_line(
    cfg: &ResolvedBreezeConfig,
    profiles: &HashMap<String, BreezeSpeakerProfile>,
    ln: &AudiobookLine,
    instruct: &str,
    out_mp3: &Path,
) -> AppResult<()> {
    synthesize_breeze_script_line_with_seed(cfg, profiles, ln, instruct, 42, out_mp3).await
}

/// 单一数据源回写：有声章节编译后，自动把新发现的纯发声角色（如未露面中介）登记到 `drama/voice_casting.json`，
/// 绝不污染视觉画图卡 `styled_assets.json`，也绝不覆盖已有角色与已锁定参考声纹。
pub fn sync_script_speakers_to_voice_cast(proj_dir: &Path, script: &AudiobookScript) -> AppResult<usize> {
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let cast_path = proj_dir.join("drama").join("voice_casting.json");
    let mut cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));

    let mut alias_map: HashMap<String, String> = HashMap::new();
    if let Some(sheets) = styled.get("character_sheets").and_then(Value::as_array) {
        for s in sheets {
            let nm = s.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if let Some(als) = s.get("aliases").and_then(Value::as_array) {
                for a in als.iter().filter_map(Value::as_str) {
                    if !a.trim().is_empty() && !nm.is_empty() {
                        alias_map.insert(a.trim().to_string(), nm.to_string());
                    }
                }
            }
        }
    }

    let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) else {
        return Ok(0);
    };
    let mut added = 0usize;
    for ch in &script.characters {
        let name = ch.name.trim();
        if name.is_empty() || is_narrator(name) {
            continue;
        }
        let canon = alias_map.get(name).map(String::as_str).unwrap_or(name);
        let base = strip_name_paren(name);
        let canon_base = strip_name_paren(canon);
        let exists = arr.iter().any(|item| {
            let nm = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let nm_base = strip_name_paren(nm);
            nm == name
                || nm == canon
                || (!base.is_empty() && (nm_base == base || nm_base == canon_base))
        });
        if exists {
            continue;
        }
        let is_female = ch.gender.eq_ignore_ascii_case("female");
        let cid = format!("char-vo-{:03}", arr.len() + 1);
        let sample = script
            .lines
            .iter()
            .find(|l| l.speaker == name && !l.sfx_only && l.text.chars().count() >= 4)
            .map(|l| l.text.chars().take(60).collect::<String>())
            .unwrap_or_else(|| format!("你好，我是{name}，这段用来定一下我的声音质感。"));
        let persona = if ch.persona.trim().is_empty() { "自然口语声线，吐字清晰" } else { ch.persona.trim() };
        let g_label = if is_female { "女声" } else { "男声" };
        let prompt = if persona.contains("女声") || persona.contains("男声") || persona.contains("女性") || persona.contains("男性") {
            persona.to_string()
        } else {
            format!("{g_label}，{persona}")
        };
        arr.push(json!({
            "character_id": cid,
            "name": name,
            "role": format!("纯发声配角（第{}章）", script.chapter_num),
            "gender": if is_female { "female" } else { "male" },
            "voice_only": true,
            "source_chapter": script.chapter_num,
            "dialect_tag": "中文·普通话",
            "language_or_dialect": "中文·普通话",
            "voice_design_prompt": prompt,
            "doubao_tts_2_0": {
                "voice_id": if is_female { "zh_female_shuangkuaisisi_emo_v2_mars_bigtts" } else { "zh_male_yangguangqingnian_emo_v2_mars_bigtts" },
                "voice_label": if is_female { "爽快思思" } else { "清爽阳光青年" },
                "speed": 1.0
            },
            "minimax_speech_2_8": {
                "voice_id": if is_female { "female-chengshu" } else { "male-qn-qingse" },
                "voice_label": if is_female { "成熟女声" } else { "青年男声" },
                "speed": 1.0,
                "emotion": "neutral"
            },
            "voice_samples": {
                "primary_timbre": {
                    "clip_id": format!("voice-{cid}-timbre"),
                    "kind": "timbre",
                    "label": "主干参考声纹",
                    "minimax_emotion": "neutral",
                    "vocal_bracket": "（人声自然清晰，中文·普通话口音）",
                    "transcript": sample
                },
                "emotion_clips": []
            }
        }));
        added += 1;
    }
    if added > 0 {
        atomic_write_json(&cast_path, &cast)?;
    }
    Ok(added)
}

