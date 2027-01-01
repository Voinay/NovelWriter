//! Pass-4 全题材通用剧情保真校验器（零 LLM Token，零硬编码剧情词）。
//!
//! 核验导演蓝图 `must_keep_beats` 与分镜 `beat_summary` 中明确提到的关键角色/道具，
//! 是否真正出现在本镜或紧邻（±1）镜头的最终 `prompt` / `referenced_assets` 中，
//! 防止编译瘦身或改写时将受威胁人物、关键目标物抽象成模糊地点词而丢失戏剧动机。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const GENERIC_ALIASES: &[&str] = &[
    "人物", "主角", "配角", "角色", "道具", "场景", "物品", "背景", "画面", "镜头", "状态",
    "造型", "服装", "外套", "女孩", "男孩", "女人", "男人", "少年", "少女", "老人", "青年",
    "路人", "司机", "猎手", "客人", "店员", "老板", "助手", "保安", "医生", "护士", "警察",
    "学生", "老师", "家长", "朋友", "对手", "反派", "手机", "钥匙", "门口", "房间", "桌子",
];

#[derive(Clone, Debug)]
struct EntitySpec {
    asset_id: String,
    name: String,
    terms: Vec<String>,
}

fn is_distinctive_term(term: &str) -> bool {
    let t = term.trim();
    if t.is_empty() || GENERIC_ALIASES.contains(&t) {
        return false;
    }
    let has_cjk = t.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    if has_cjk {
        t.chars().count() >= 2
    } else {
        t.len() >= 4
    }
}

fn build_unique_entity_catalog(styled_assets: &Value) -> Vec<EntitySpec> {
    let mut raw: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut term_counts: HashMap<String, usize> = HashMap::new();

    for key in ["character_sheets", "prop_sheets"] {
        for item in styled_assets.get(key).and_then(Value::as_array).into_iter().flatten() {
            let Some(aid) = item.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(name) = item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let mut cands: HashSet<String> = HashSet::new();
            if is_distinctive_term(name) {
                cands.insert(name.to_string());
            }
            // Extract noun suffix after '的' (e.g. descriptive role/prop names -> concise noun)
            if let Some((_, tail)) = name.rsplit_once('的') {
                let tail = tail.trim();
                if tail.chars().count() >= 2 && !matches!(tail, "人" | "物" | "东西" | "样子" | "状态") {
                    cands.insert(tail.to_string());
                }
            }
            // Split middle-dot qualifiers if present (take head name)
            if let Some((head, _)) = name.split_once('·') {
                let head = head.trim();
                if is_distinctive_term(head) {
                    cands.insert(head.to_string());
                }
            }
            for t in &cands {
                *term_counts.entry(t.clone()).or_insert(0) += 1;
            }
            let mut terms: Vec<String> = cands.into_iter().collect();
            terms.sort_by_key(|s| std::cmp::Reverse(s.len()));
            raw.push((aid.to_string(), name.to_string(), terms));
        }
    }

    raw.into_iter()
        .filter_map(|(aid, name, terms)| {
            let unique_terms: Vec<String> = terms
                .into_iter()
                .filter(|t| term_counts.get(t).copied().unwrap_or(0) == 1)
                .collect();
            if unique_terms.is_empty() {
                None
            } else {
                Some(EntitySpec { asset_id: aid, name, terms: unique_terms })
            }
        })
        .collect()
}

fn block_mentions_entity(blk: &Value, ent: &EntitySpec) -> bool {
    let prompt = blk.get("prompt").and_then(Value::as_str).unwrap_or("");
    if prompt.contains(&format!("@drama{{{}:", ent.asset_id))
        || prompt.contains(&format!("@drama{{{}__", ent.asset_id))
    {
        return true;
    }
    if let Some(refs) = blk.get("referenced_assets").and_then(Value::as_array) {
        for r in refs.iter().filter_map(Value::as_str) {
            if r.contains(&format!("@drama{{{}:", ent.asset_id))
                || r.contains(&format!("@drama{{{}__", ent.asset_id))
            {
                return true;
            }
        }
    }
    ent.terms.iter().any(|t| prompt.contains(t.as_str()))
}

fn collect_required_text(blk: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(beats) = blk.get("must_keep_beats").and_then(Value::as_array) {
        for b in beats.iter().filter_map(Value::as_str) {
            if !b.trim().is_empty() {
                parts.push(b.trim().to_string());
            }
        }
    }
    if let Some(bs) = blk.get("beat_summary").and_then(Value::as_str) {
        if !bs.trim().is_empty() {
            parts.push(bs.trim().to_string());
        }
    }
    parts.join("；")
}

fn entity_matches_text(raw: &str, ent: &EntitySpec) -> bool {
    let t = raw.trim();
    if t.is_empty() { return false; }
    t == ent.asset_id || t == ent.name || t.contains(&ent.asset_id) || ent.terms.iter().any(|x| t.contains(x.as_str()))
}

fn offscreen_exemption_forbidden(blk: &Value, ent: &EntitySpec, matched_term: &str, req_text: &str) -> Option<String> {
    if blk.get("scene_type").and_then(Value::as_str).unwrap_or("").trim() == "rescue" {
        return Some("scene_type=rescue 不允许画外豁免".into());
    }
    if blk["camera_shots"].as_array().is_some_and(|shots|shots.iter().any(|shot|
        shot["visible"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|s|entity_matches_text(s,ent)))) {
        return Some("摄影镜头中该角色可见".into());
    }
    static VO_RE: OnceLock<Regex> = OnceLock::new();
    let vo_re = VO_RE.get_or_init(|| Regex::new(r"(?i)画外音|画外|\b(?:OS|VO|offscreen)\b").unwrap());
    for dl in blk.get("dialogue_lines").and_then(Value::as_array).into_iter().flatten() {
        let sp = dl.get("speaker").or_else(|| dl.get("character")).and_then(Value::as_str).unwrap_or("");
        if entity_matches_text(sp, ent) {
            if dl["voice_source_type"]=="named_offscreen" || dl["vocal_bracket"].as_str().is_some_and(|s|vo_re.is_match(s)){continue;}
            let meta = format!(
                "{} {} {}",
                dl.get("line").and_then(Value::as_str).unwrap_or(""),
                dl.get("vocal_tag").and_then(Value::as_str).unwrap_or(""),
                dl.get("note").and_then(Value::as_str).unwrap_or("")
            );
            if !vo_re.is_match(&meta) {
                return Some("该实体为本镜画内发声角色".into());
            }
        }
    }
    for md in blk.get("motion_designs").and_then(Value::as_array).into_iter().flatten() {
        if md.get("subject").and_then(Value::as_str).is_some_and(|s| entity_matches_text(s, ent)) {
            return Some("该实体出现在 motion_designs.subject 中".into());
        }
    }
    for si in blk.get("spatial_interactions").and_then(Value::as_array).into_iter().flatten() {
        for f in ["actor", "target"] {
            if si.get(f).and_then(Value::as_str).is_some_and(|s| entity_matches_text(s, ent)) {
                return Some(format!("该实体出现在 spatial_interactions.{f} 中"));
            }
        }
    }
    for g in crate::drama::asset_gear_policy::filter_active_gear_states(blk.get("gear_states").unwrap_or(&Value::Null)) {
        let is_char = ent.asset_id.starts_with("char-");
        let matched = if is_char {
            g.get("holder").and_then(Value::as_str).is_some_and(|s| entity_matches_text(s, ent))
        } else {
            g.get("prop_id").and_then(Value::as_str).is_some_and(|s| entity_matches_text(s, ent))
                || g.get("name").and_then(Value::as_str).is_some_and(|s| entity_matches_text(s, ent))
        };
        if matched {
            return Some("该实体出现在活跃 gear_states 中".into());
        }
    }
    static CN_PERIL_RE: OnceLock<Regex> = OnceLock::new();
    static EN_PERIL_RE: OnceLock<Regex> = OnceLock::new();
    let cn_re = CN_PERIL_RE.get_or_init(|| {
        Regex::new(r"砸向|飞向|冲向|撞向|压向|劈向|砍向|刺向|射向|逼近|坠落|坍塌|倒塌|被困|卡在|救|护住|挡在|扑向|抬头|尖叫|奔跑|闪避|跌倒|摔倒|抓住|推开|拉住|特写|近景|表情|眼神|落泪|点头|摇头|转身|朝[^。；;，,]{0,12}(?:飞|砸|冲|撞|压|倒|落|劈|砍|刺)").unwrap()
    });
    let en_re = EN_PERIL_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:hurtl\w*|toward|smash\w*|crash\w*|crush\w*|strik\w*|slash\w*|trapped|rescue\w*|shield\w*|looks?\s+up|screams?|runs?|dodges?|falls?|grabs?|pushes?|pulls?|close[- ]?up|reacts?|turns?)\b").unwrap()
    });
    for clause in req_text.split(['。', '；', ';', '！', '？', '!', '?', '\n']) {
        if clause.contains(matched_term) && (cn_re.is_match(clause) || en_re.is_match(clause)) {
            return Some(format!("关键子句含险情/物理动作/反应词: {}", clause.trim().chars().take(48).collect::<String>()));
        }
    }
    None
}

/// 确定性核验每镜 `must_keep_beats` / `beat_summary` 中出现的唯一角色与道具是否进入了本镜或 ±1 邻镜的最终提示词/引用。
/// 对 `offscreen_entity_ids` 执行反滥用校验：救人镜、画内发声、动作/空间/装备参与或险情反应子句一律禁止画外豁免。
pub fn verify_plot_fidelity(ep: &Value, styled_assets: &Value) -> Value {
    let entities = build_unique_entity_catalog(styled_assets);
    let blocks = match ep.get("video_15s_blocks").and_then(Value::as_array) {
        Some(a) => a,
        None => return json!({"passed": true, "issue_count": 0, "issues": []}),
    };

    let mut issues: Vec<Value> = Vec::new();
    for (i, blk) in blocks.iter().enumerate() {
        let req_text = collect_required_text(blk);
        if req_text.is_empty() { continue; }
        let bkey = blk.get("row_id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("sh{:02}", i + 1));
        let offscreen_ids: HashSet<&str> = blk.get("offscreen_entity_ids").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        for ent in &entities {
            let Some(matched_term) = ent.terms.iter().find(|t| req_text.contains(t.as_str())
                && !(ent.asset_id.starts_with("prop-") && super::screenplay::v2_guard::visibility::only_trace(&req_text,t))) else { continue; };
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(blocks.len().saturating_sub(1));
            if (lo..=hi).any(|j| block_mentions_entity(&blocks[j], ent)) { continue; }
            if offscreen_ids.contains(ent.asset_id.as_str()) {
                if let Some(reason) = offscreen_exemption_forbidden(blk, ent, matched_term, &req_text) {
                    issues.push(json!({
                        "kind": "offscreen_exemption_rejected", "rejection_reason": reason,
                        "block_index": i + 1, "block_key": bkey,
                        "missing_entity_id": ent.asset_id, "missing_entity_name": ent.name,
                        "matched_term": matched_term, "source_excerpt": req_text.chars().take(120).collect::<String>(),
                    }));
                }
                continue;
            }
            issues.push(json!({
                "kind": "missing_entity", "block_index": i + 1, "block_key": bkey,
                "missing_entity_id": ent.asset_id, "missing_entity_name": ent.name,
                "matched_term": matched_term, "source_excerpt": req_text.chars().take(120).collect::<String>(),
            }));
        }
    }

    json!({
        "passed": issues.is_empty(),
        "issue_count": issues.len(),
        "issues": issues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_assets() -> Value {
        json!({
            "character_sheets": [
                {"asset_id": "char-001", "name": "沈青"},
                {"asset_id": "char-011", "name": "卡在车门里的幼童"}
            ],
            "prop_sheets": [
                {"asset_id": "prop-002", "name": "青铜罗盘"}
            ]
        })
    }

    #[test]
    fn test_catches_dropped_entity_in_final_prompt() {
        let ep = json!({
            "video_15s_blocks": [
                {"row_id": "shot-ep01-01", "must_keep_beats": ["沈青跑过走廊"], "prompt": "@drama{char-001:沈青} runs.", "referenced_assets": ["@drama{char-001:沈青}"]},
                {"row_id": "shot-ep01-02", "must_keep_beats": ["物体飞向幼童"], "beat_summary": "击偏飞向幼童的杂物", "prompt": "@drama{char-001:沈青} deflects debris toward an empty lane.", "referenced_assets": ["@drama{char-001:沈青}"]},
                {"row_id": "shot-ep01-03", "must_keep_beats": ["沈青收手"], "prompt": "@drama{char-001:沈青} stops.", "referenced_assets": ["@drama{char-001:沈青}"]}
            ]
        });
        let report = verify_plot_fidelity(&ep, &sample_assets());
        assert_eq!(report["passed"], false);
        assert_eq!(report["issue_count"], 1);
        assert_eq!(report["issues"][0]["missing_entity_id"], "char-011");
    }

    #[test]
    fn test_passes_when_present_in_prompt_or_adjacent_cutaway() {
        let ep = json!({
            "video_15s_blocks": [
                {"row_id": "shot-ep01-01", "must_keep_beats": ["沈青警戒"], "prompt": "@drama{char-001:沈青} with @drama{prop-002:青铜罗盘}.", "referenced_assets": []},
                {"row_id": "shot-ep01-02", "must_keep_beats": ["杂物朝幼童飞去，青铜罗盘发光"], "prompt": "@drama{char-001:沈青} watches the glow.", "referenced_assets": ["@drama{char-001:沈青}"]},
                {"row_id": "shot-ep01-03", "must_keep_beats": ["幼童抬头"], "prompt": "@drama{char-011:卡在车门里的幼童} looks up.", "referenced_assets": ["@drama{char-011:卡在车门里的幼童}"]}
            ]
        });
        let report = verify_plot_fidelity(&ep, &sample_assets());
        assert_eq!(report["passed"], true);
        assert_eq!(report["issue_count"], 0);
    }

    #[test]
    fn test_legitimate_offscreen_motivation_allowed() {
        let ep = json!({
            "video_15s_blocks": [{
                "row_id": "shot-ep01-01", "scene_type": "dialogue",
                "must_keep_beats": ["沈青提起远方未归的青铜罗盘作为线索"],
                "offscreen_entity_ids": ["prop-002"],
                "dialogue_lines": [{"speaker": "沈青", "line": "那件东西还在北城。"}],
                "prompt": "@drama{char-001:沈青} speaks calmly in the room.",
                "referenced_assets": ["@drama{char-001:沈青}"]
            }]
        });
        let report = verify_plot_fidelity(&ep, &sample_assets());
        assert_eq!(report["passed"], true);
        assert_eq!(report["issue_count"], 0);
    }

    #[test]
    fn test_abused_offscreen_exemption_rejected_for_peril_or_onscreen_action() {
        let ep = json!({
            "video_15s_blocks": [{
                "row_id": "shot-ep01-02", "scene_type": "action",
                "must_keep_beats": ["碎木朝幼童方向飞去，幼童抬头"],
                "offscreen_entity_ids": ["char-011"],
                "prompt": "@drama{char-001:沈青} deflects debris away.",
                "referenced_assets": ["@drama{char-001:沈青}"]
            }]
        });
        let report = verify_plot_fidelity(&ep, &sample_assets());
        assert_eq!(report["passed"], false);
        assert_eq!(report["issue_count"], 1);
        assert_eq!(report["issues"][0]["kind"], "offscreen_exemption_rejected");
        assert_eq!(report["issues"][0]["missing_entity_id"], "char-011");
    }
}
