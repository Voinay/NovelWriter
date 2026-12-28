//! 15 秒分镜视频节点 `@drama` 音画参考自动补全器（跨题材通用）。
//!
//! 在导出 `.aicanvas` 时，对照当前项目最新资产库（角色/器物、场景、道具）与已锁定本地参考音：
//! 1. 识别本段对白说话人，自动补挂 `@drama{cid#voice/clip_id:角色名}` 音色胶囊（严守模型 `max_audios` 上限）；
//! 2. 扫描本段正文中出现但漏挂的已建卡角色/器物、场景与道具（支持全名、别名及全库唯一无歧义核心物名），
//!    自动补齐外观参考 `@drama{id:名称}`（严守模型 `max_images` 与 `max_total_refs` 上限）；
//! 3. 零 LLM 费用，历史旧剧本与后续新增音色/道具一键同步即生效。

use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::drama::video_prompt_adapter::VideoModelSpec;

const PROP_PREFIX_MODIFIERS: &[&str] = &[
    "超大号", "大号", "小号", "加厚", "黄色", "蓝色", "黑色", "白色", "红色", "绿色", "金色", "银色",
    "老式", "破旧", "旧", "门口", "便携", "多功能", "手写", "塑料", "不锈钢", "橡胶", "警示", "捆绑",
    "桶装", "收废品", "一次性", "深色", "浅色", "铁质", "木质", "金属",
];
const PROP_SUFFIX_MODIFIERS: &[&str] = &["原件", "堆", "套装"];
const SPEECH_VERBS: &[&str] = &["说", "道", "喊", "问", "叫", "吐槽", "开口", "冷笑", "低声", "：“", ":“", "：\"", ":\""];
const NEGATIVE_NEAR_WORDS: &[&str] = &["无", "不含", "严禁", "不要"];

struct CharEntry {
    id: String,
    name: String,
    keys: Vec<String>,
    visual_eligible: bool,
    voice_clip_id: Option<String>,
}

struct SimpleAsset {
    id: String,
    name: String,
    keys: Vec<String>,
}

fn derive_prop_core_noun(name: &str, owner_names: &[String]) -> Option<String> {
    let mut cur = name.trim().to_string();
    loop {
        let before = cur.clone();
        for owner in owner_names {
            let poss = format!("{owner}的");
            if let Some(rest) = cur.strip_prefix(&poss) {
                cur = rest.to_string();
            } else if owner.chars().count() >= 2 {
                if let Some(rest) = cur.strip_prefix(owner.as_str()).filter(|r| r.chars().count() >= 2) {
                    cur = rest.to_string();
                }
            }
        }
        for pre in PROP_PREFIX_MODIFIERS {
            if let Some(rest) = cur.strip_prefix(pre).filter(|r| r.chars().count() >= 2) {
                cur = rest.to_string();
            }
        }
        for suf in PROP_SUFFIX_MODIFIERS {
            if let Some(rest) = cur.strip_suffix(suf).filter(|r| r.chars().count() >= 2) {
                cur = rest.to_string();
            }
        }
        if cur == before {
            break;
        }
    }
    let clean = cur.trim();
    (clean.chars().count() >= 2 && clean != name.trim()).then(|| clean.to_string())
}

fn appears_positively(text: &str, kw: &str) -> bool {
    if kw.chars().count() < 2 {
        return false;
    }
    let mut scan = 0usize;
    while scan < text.len() {
        let Some(rel) = text[scan..].find(kw) else {
            return false;
        };
        let pos = scan + rel;
        let in_mention = match text[..pos].rfind("@drama{") {
            Some(open) => text[open..pos].find('}').is_none(),
            None => false,
        };
        if !in_mention {
            let near_prefix: String = text[..pos].chars().rev().take(3).collect::<String>().chars().rev().collect();
            if !NEGATIVE_NEAR_WORDS.iter().any(|w| near_prefix.ends_with(w)) {
                return true;
            }
        }
        scan = pos + kw.len();
    }
    false
}

fn is_character_speaking(block: &Value, raw_prompt: &str, keys: &[String]) -> bool {
    if let Some(lines) = block.get("dialogue_lines").and_then(Value::as_array) {
        for line in lines {
            let spk = line.get("speaker").and_then(Value::as_str).unwrap_or("").trim();
            if !spk.is_empty() && keys.iter().any(|k| spk == k || spk.contains(k.as_str())) {
                return true;
            }
        }
    }
    for kw in keys {
        if kw.chars().count() < 2 {
            continue;
        }
        if SPEECH_VERBS.iter().any(|verb| raw_prompt.contains(&format!("{kw}{verb}"))) {
            return true;
        }
    }
    false
}

/// 判断当前分镜块是否属于已锁定导演稿（`screenplay/1` 或任意非空 `director_version`）。
/// 锁稿后导出端严禁启发式补写任何视觉或音色 `@drama` 引用，必要引用须在审稿前确认。
pub fn is_locked_director_block(block: &Value) -> bool {
    block
        .get("director_version")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
}

/// 为单条视频节点提示词补全缺失的 `@drama` 视觉与音色参考（仅限未锁定旧稿）。
pub fn enrich_video_block_prompt(
    raw_prompt: &str,
    block: &Value,
    drama_lib: &Value,
    styled: &Value,
    spec: VideoModelSpec,
) -> String {
    if raw_prompt.trim().is_empty() || is_locked_director_block(block) {
        return raw_prompt.to_string();
    }

    let drama_re = Regex::new(r"@drama\{([^:{}]+):([^}]*)\}").unwrap();
    let mut existing_visuals: HashSet<String> = HashSet::new();
    let mut existing_voices: HashSet<String> = HashSet::new();
    for caps in drama_re.captures_iter(raw_prompt) {
        let raw_id = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if let Some((cid, _)) = raw_id.split_once("#voice/") {
            existing_voices.insert(cid.to_string());
        } else {
            let base = raw_id.split('#').next().unwrap_or(raw_id);
            existing_visuals.insert(base.to_string());
            if let Some(root_id) = base.split("__").next() {
                existing_visuals.insert(root_id.to_string());
            }
        }
    }

    // 收集角色别名表（来自 styled_assets.json）
    let mut alias_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut voice_only_ids: HashSet<String> = HashSet::new();
    if let Some(chars) = styled.get("character_sheets").and_then(Value::as_array) {
        for ch in chars {
            let Some(cid) = ch.get("asset_id").and_then(Value::as_str) else { continue };
            if ch.get("voice_only").and_then(Value::as_bool) == Some(true) {
                voice_only_ids.insert(cid.to_string());
            }
            let aliases: Vec<String> = ch
                .get("aliases")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| s.chars().count() >= 2).collect())
                .unwrap_or_default();
            alias_map.insert(cid.to_string(), aliases);
        }
    }

    let mut chars: Vec<CharEntry> = Vec::new();
    let mut owner_names: Vec<String> = Vec::new();
    let mut non_prop_names: HashSet<String> = HashSet::new();
    if let Some(arr) = drama_lib.get("characters").and_then(Value::as_array) {
        for ch in arr {
            let Some(id) = ch.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let Some(name) = ch.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let mut keys = vec![name.to_string()];
            if let Some(als) = alias_map.get(id) { for a in als { if !keys.contains(a) { keys.push(a.clone()); } } }
            owner_names.push(name.to_string()); non_prop_names.insert(name.to_string());
            let clip_id = ch.pointer("/voiceClips/0").and_then(|c| {
                let cid = c.get("id").and_then(Value::as_str)?.trim();
                let rel = c.get("relativePath").and_then(Value::as_str)?.trim();
                (!cid.is_empty() && !rel.is_empty()).then(|| cid.to_string())
            });
            let visual_eligible = id != "char-narrator" && name != "旁白" && !id.starts_with("char-ab-") && !voice_only_ids.contains(id);
            chars.push(CharEntry { id: id.to_string(), name: name.to_string(), keys, visual_eligible, voice_clip_id: clip_id });
        }
    }

    let mut scenes: Vec<SimpleAsset> = Vec::new();
    if let Some(arr) = drama_lib.get("scenes").and_then(Value::as_array) {
        for sc in arr {
            let Some(id) = sc.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let Some(name) = sc.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            non_prop_names.insert(name.to_string());
            scenes.push(SimpleAsset { id: id.to_string(), name: name.to_string(), keys: vec![name.to_string()] });
        }
    }

    // 为道具计算无歧义核心物名（仅当全库唯一命中单个道具且不与角色/场景重名时启用）
    let mut raw_props: Vec<(String, String, Option<String>)> = Vec::new();
    let mut core_counts: HashMap<String, usize> = HashMap::new();
    if let Some(arr) = drama_lib.get("props").and_then(Value::as_array) {
        for pr in arr {
            let Some(id) = pr.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let Some(name) = pr.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let core = derive_prop_core_noun(name, &owner_names);
            if let Some(ref c) = core {
                *core_counts.entry(c.clone()).or_insert(0) += 1;
            }
            raw_props.push((id.to_string(), name.to_string(), core));
        }
    }
    let props: Vec<SimpleAsset> = raw_props
        .into_iter()
        .map(|(id, name, core)| {
            let mut keys = vec![name.clone()];
            if let Some(c) = core {
                if core_counts.get(&c).copied().unwrap_or(0) == 1 && !non_prop_names.contains(&c) {
                    keys.push(c);
                }
            }
            SimpleAsset { id, name, keys }
        })
        .collect();

    let relay_reserved = usize::from(block.get("continuity_mode").and_then(Value::as_str) == Some("continue_tail"));
    let max_visual = spec.max_images.saturating_sub(relay_reserved);
    let mut forbidden: HashSet<String> = block.get("forbid_entities").and_then(Value::as_array)
        .into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    for s in block.get("camera_shots").and_then(Value::as_array).into_iter().flatten() {
        for f in s.get("forbid_entities").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            forbidden.insert(f.to_string());
        }
    }
    let allowed_scenes: Option<HashSet<String>> = block.get("entry_scene_ids").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect());
    let mut used_images = existing_visuals.len();
    let mut used_audios = existing_voices.len();
    let mut added_voices: Vec<String> = Vec::new();
    let mut added_visuals: Vec<String> = Vec::new();

    // 1. 优先为本段说话人补挂已锁定音色（严守 max_audios 与 max_total_refs）
    for ch in &chars {
        if used_audios >= spec.max_audios || used_images + relay_reserved + used_audios >= spec.max_total_refs { break; }
        if existing_voices.contains(&ch.id) || forbidden.contains(&ch.id) || forbidden.contains(&ch.name) { continue; }
        let Some(ref clip_id) = ch.voice_clip_id else { continue };
        if is_character_speaking(block, raw_prompt, &ch.keys) {
            existing_voices.insert(ch.id.clone());
            used_audios += 1;
            added_voices.push(format!("@drama{{{}#voice/{clip_id}:{}}}", ch.id, ch.name));
        }
    }

    // 2. 视觉参考按 角色/器物 > 场景 > 道具 优先级补齐（严守接力留槽、禁入表与入场场景）
    let mut try_add_visual = |id: &str, name: &str, keys: &[String]| {
        if used_images >= max_visual || used_images + relay_reserved + used_audios >= spec.max_total_refs { return; }
        if existing_visuals.contains(id) || forbidden.contains(id) || forbidden.contains(name) { return; }
        if id.starts_with("scene-") && allowed_scenes.as_ref().is_some_and(|a| !a.contains(id)) { return; }
        if keys.iter().any(|k| appears_positively(raw_prompt, k)) {
            existing_visuals.insert(id.to_string());
            used_images += 1;
            added_visuals.push(format!("@drama{{{id}:{name}}}"));
        }
    };

    for ch in &chars {
        if ch.visual_eligible {
            try_add_visual(&ch.id, &ch.name, &ch.keys);
        }
    }
    for sc in &scenes {
        try_add_visual(&sc.id, &sc.name, &sc.keys);
    }
    for pr in &props {
        try_add_visual(&pr.id, &pr.name, &pr.keys);
    }

    if added_visuals.is_empty() && added_voices.is_empty() {
        return raw_prompt.to_string();
    }
    let clean_raw = raw_prompt.trim();
    if spec.id == "minimax_h3" && (clean_raw.contains("subject_definitions:") || clean_raw.contains("detailed_description:")) {
        let mut en_parts: Vec<String> = Vec::new();
        if !added_visuals.is_empty() {
            en_parts.push(format!("Additional visual references: {}.", added_visuals.join(", ")));
        }
        for v in &added_voices {
            en_parts.push(format!("{v}: reference - voice timbre only, spoken words follow script."));
        }
        let ref_line = en_parts.join(" ");
        if let Some(idx) = clean_raw.find("detailed_description:") {
            return format!("{}\n{ref_line}\n{}", clean_raw[..idx].trim_end(), &clean_raw[idx..]);
        }
        return format!("{ref_line}\n{clean_raw}");
    }
    let mut parts: Vec<String> = Vec::new();
    if !added_visuals.is_empty() {
        parts.push(format!("补充外观参考：{}", added_visuals.join("、")));
    }
    if !added_voices.is_empty() {
        parts.push(format!("角色音色参考：{}", added_voices.join("、")));
    }
    let ref_line = format!("{}。", parts.join("；"));
    if let Some(idx) = clean_raw.find("【镜头与时间轴】") {
        let head = clean_raw[..idx].trim_end();
        return format!("{head}\n{ref_line}\n{}", &clean_raw[idx..]);
    }
    format!("{ref_line}\n{clean_raw}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;
    use serde_json::json;

    #[test]
    fn test_enrich_video_block_adds_speaker_voice_and_unique_prop_mentions() {
        let drama_lib = json!({
            "characters": [
                { "id": "char-001", "name": "陆拾", "voiceClips": [{ "id": "clip-char-001-ref", "relativePath": "media/voice-char-001.mp3" }] },
                { "id": "char-003", "name": "座钟", "voiceClips": [{ "id": "clip-char-003-ref", "relativePath": "media/voice-char-003.mp3" }] },
                { "id": "char-narrator", "name": "旁白", "voiceClips": [{ "id": "clip-char-narrator-ref", "relativePath": "media/voice-narrator.mp3" }] }
            ],
            "scenes": [{ "id": "scene-001", "name": "凶宅客厅" }],
            "props": [
                { "id": "prop-001", "name": "超大号保温杯" }, { "id": "prop-006", "name": "门口剪刀" },
                { "id": "prop-009", "name": "陆拾的手机" }, { "id": "prop-010", "name": "螺丝刀" }
            ]
        });
        let block = json!({ "dialogue_lines": [{ "speaker": "陆拾", "line": "干了，明天房租有着落。" }] });
        let raw = "故事围绕接单展开。\n人物与空间：@drama{char-001:陆拾}站在@drama{scene-001:凶宅客厅}左侧。\n【镜头与时间轴】\n[00.0-03.0s] 手机屏幕余额47.80元，超大号不锈钢保温杯晃了晃，陆拾嘴部清楚说：“干了”，抽出一把锈剪刀推向老式座钟。\n【声音】\n无配乐、无旁白、无字幕、无水印。";
        let enriched = enrich_video_block_prompt(raw, &block, &drama_lib, &json!({ "character_sheets": [] }), resolve_video_model_spec("seedance_2_0"));

        assert!(enriched.starts_with("故事围绕接单展开。") && !enriched.contains("。。"));
        assert!(enriched.find("角色音色参考：").unwrap() < enriched.find("【镜头与时间轴】").unwrap());
        assert!(enriched.contains("@drama{char-001#voice/clip-char-001-ref:陆拾}") && !enriched.contains("#voice/clip-char-003-ref") && !enriched.contains("char-narrator"));
        assert!(enriched.contains("@drama{char-003:座钟}") && enriched.contains("@drama{prop-001:超大号保温杯}"));
        assert!(enriched.contains("@drama{prop-006:门口剪刀}") && enriched.contains("@drama{prop-009:陆拾的手机}") && !enriched.contains("prop-010"));
    }

    #[test]
    fn test_ambiguous_core_noun_is_not_mislinked() {
        let drama_lib = json!({ "characters": [], "scenes": [], "props": [{ "id": "prop-001", "name": "黑色长剑" }, { "id": "prop-002", "name": "银色长剑" }] });
        let raw = "侠客拔出长剑指向前方。";
        let enriched = enrich_video_block_prompt(raw, &json!({}), &drama_lib, &json!({}), resolve_video_model_spec("minimax_h3"));
        assert_eq!(enriched, raw);
    }
}
