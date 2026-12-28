//! 全题材通用生成任务生产护栏（零 LLM Token、零剧集/角色硬编码）。
//! 1. 6 类通用声音来源分类（仅非具名环境广播/群声/设备提示音免克隆音色，具名/带人格后缀说话人一律严格阻断）；
//! 2. 同角色多形态引用检查（识别同一 `char-XXX` 多个视觉变体与多 `<Subject>` 身份重复风险）；
//! 3. 生成任务过载评估与自然安全拆分点计算（严禁切在 `avoid_during_action` 连续物理事件内部）；
//! 4. 故事圣经 `character_agency_anchors` 精简提取（辅助跨题材代词与主动性消歧）。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use crate::drama::video_prompt_adapter::VideoModelSpec;

fn collect_cast_names(styled_assets: &Value, voice_cast: Option<&Value>) -> HashSet<String> {
    let mut names = HashSet::new();
    for item in styled_assets.get("character_sheets").and_then(Value::as_array).into_iter().flatten() {
        names.extend(item["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str)
            .map(str::trim).filter(|s| !s.is_empty()).map(String::from));
        for f in ["name", "asset_id"] {
            if let Some(s) = item.get(f).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                names.insert(s.to_string());
                if let Some((head, _)) = s.split_once('·') { names.insert(head.trim().to_string()); }
            }
        }
    }
    if let Some(vc) = voice_cast {
        for c in vc.get("characters").and_then(Value::as_array).into_iter().flatten() {
            for f in ["name", "character_id"] {
                if let Some(s) = c.get(f).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    names.insert(s.to_string());
                }
            }
        }
    }
    names
}

/// 7 类通用声音来源分类，返回 `(voice_source_type, requires_clone_voice)`。
/// 严格优先级：已建档角色 / char-ID / 显式具名 / 人格角色后缀 一律优先于匿名标签。
pub fn classify_dialogue_voice_source(dl: &Value, cast_names: &HashSet<String>, prompt_hint: &str) -> (&'static str, bool) {
    static PERSON_SUFFIX_RE: OnceLock<Regex> = OnceLock::new();
    static PERSON_EN_RE: OnceLock<Regex> = OnceLock::new();
    static ANNOUNCER_ROLE_RE: OnceLock<Regex> = OnceLock::new();
    static ACOUSTIC_RE: OnceLock<Regex> = OnceLock::new();
    static PA_LABEL_RE: OnceLock<Regex> = OnceLock::new();
    static CROWD_LABEL_RE: OnceLock<Regex> = OnceLock::new();
    static DEV_LABEL_RE: OnceLock<Regex> = OnceLock::new();
    let person_re = PERSON_SUFFIX_RE.get_or_init(|| Regex::new(r"(?:员|人|者|长|师|哥|姐|叔|姨|总|官|兵|警|生|手|客|主)$").unwrap());
    let person_en_re = PERSON_EN_RE.get_or_init(|| Regex::new(r"(?i)\b(?:announcer|host|reporter|guard|driver|doctor|officer|clerk|captain|boss|worker|passenger|narrator)\b").unwrap());
    let ann_role_re = ANNOUNCER_ROLE_RE.get_or_init(|| Regex::new(r"(?i)播音|主持|announcer").unwrap());
    let ac_re = ACOUSTIC_RE.get_or_init(|| {
        Regex::new(r"(?i)公共扩声|公共广播|窄频|扩音|扬声器|大喇叭|系统提示|设备提示|电子提示音|人群|群声|围观|无口型|public\s+address|narrow-band\s+pa|\bpa\b|intercom|loudspeaker|system\s+tone|device\s+prompt|crowd\s+ambience").unwrap()
    });
    let pa_re = PA_LABEL_RE.get_or_init(|| Regex::new(r"(?i)广播|\bPA\b|扩音|扬声器|电台|播报").unwrap());
    let cr_re = CROWD_LABEL_RE.get_or_init(|| Regex::new(r"(?i)群声|人群|围观群众|\bcrowd\b").unwrap());
    let dv_re = DEV_LABEL_RE.get_or_init(|| Regex::new(r"(?i)提示音|系统音|电子音|机械提示|alarm|chime|system\s+prompt").unwrap());

    let sp = dl.get("speaker").or_else(|| dl.get("character")).and_then(Value::as_str).unwrap_or("").trim();
    let explicit = dl.get("voice_source_type").and_then(Value::as_str).unwrap_or("").trim();
    let is_cast = !sp.is_empty() && (sp.starts_with("char-") || cast_names.contains(sp) || cast_names.iter().any(|c| c.chars().count() >= 2 && sp.contains(c.as_str()) && c.starts_with("char-")));
    // 1. 具名已建档角色绝不允许通过任何标签绕过音色绑定
    if is_cast {
        return match explicit {
            "named_offscreen" => ("named_offscreen", true),
            "named_announcer" => ("named_announcer", true),
            _ => ("named_character", true),
        };
    }
    // 2. 显式具名类别一律保留音色绑定
    match explicit {
        "named_offscreen" => return ("named_offscreen", true),
        "named_announcer" => return ("named_announcer", true),
        "named_character" => return ("named_character", true),
        _ => {}
    }
    // 3. 人格角色后缀 / 英文具名职业词优先拦截（即便误标 anonymous_pa / crowd_ambience / device_prompt）
    if !sp.is_empty() && (person_re.is_match(sp) || person_en_re.is_match(sp)) {
        if pa_re.is_match(sp) || ann_role_re.is_match(sp) {
            return ("named_announcer", true);
        }
        return ("named_character", true);
    }
    // 4. 仅通过上述校验的非具名来源才允许豁免音色
    match explicit {
        "anonymous_radio" => return ("anonymous_radio", false),
        "anonymous_pa" => return ("anonymous_pa", false),
        "crowd_ambience" => return ("crowd_ambience", false),
        "device_prompt" => return ("device_prompt", false),
        _ => {}
    }
    if !sp.is_empty() {
        let meta = format!(
            "{} {} {}",
            dl.get("vocal_bracket").and_then(Value::as_str).unwrap_or(""),
            dl.get("note").and_then(Value::as_str).unwrap_or(""),
            prompt_hint
        );
        if ac_re.is_match(&meta) {
            if cr_re.is_match(sp) { return ("crowd_ambience", false); }
            if dv_re.is_match(sp) { return ("device_prompt", false); }
            if pa_re.is_match(sp) { return ("anonymous_pa", false); }
        }
    }
    ("named_character", true)
}

fn extract_visual_ref_ids(blk: &Value) -> Vec<String> {
    static TOK_RE: OnceLock<Regex> = OnceLock::new();
    let re = TOK_RE.get_or_init(|| Regex::new(r"@drama\{([^}:#]+)").unwrap());
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for tok in blk.get("referenced_assets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        if tok.contains("#voice/") { continue; }
        if let Some(c) = re.captures(tok) {
            let aid = c[1].trim().to_string();
            if !aid.is_empty() && seen.insert(aid.clone()) { ids.push(aid); }
        }
    }
    ids
}

/// 统一识别标准 `char-NNN` 以及已落盘历史 `char_cast_` / `char_new_` 角色资产编号。
pub fn is_character_asset_id(aid: &str) -> bool {
    aid.starts_with("char-") || aid.starts_with("char_cast_") || aid.starts_with("char_new_")
}
/// 检查同一基础角色 ID 在单镜内被挂入多个形态（如普通态 + 共鸣/变身态）的身份重复风险。
pub fn detect_multi_form_characters(blk: &Value, max_images: usize) -> Vec<Value> {
    let ids = extract_visual_ref_ids(blk);
    let mut by_base: HashMap<String, Vec<String>> = HashMap::new();
    for aid in &ids {
        if is_character_asset_id(aid) {
            let base = aid.split("__").next().unwrap_or(aid).to_string();
            by_base.entry(base).or_default().push(aid.clone());
        }
    }
    let prompt = blk.get("prompt").and_then(Value::as_str).unwrap_or("");
    let sd_line = prompt.lines().find(|l| l.trim_start().starts_with("subject_definitions:")).unwrap_or("");
    let body = super::h3_sections::picture_body(prompt).unwrap_or(prompt);
    static SUB_RE: OnceLock<Regex> = OnceLock::new();
    static TRANS_RE: OnceLock<Regex> = OnceLock::new();
    let sub_re = SUB_RE.get_or_init(|| Regex::new(r"(<Subject\s+\d+>)[^;@]*@drama\{([^}:#]+)").unwrap());
    let tr_re = TRANS_RE.get_or_init(|| Regex::new(r"(?i)\b(?:transforms?\s+into|fades?\s+back|transitions?\s+(?:from|back|into)|takes?\s+on|reverts?\s+to)\b|切换为|变回|消退回|恢复为|转为").unwrap());

    let mut sub_by_base: HashMap<String, Vec<String>> = HashMap::new();
    for c in sub_re.captures_iter(sd_line) {
        let aid = c[2].trim();
        if is_character_asset_id(aid) {
            let base = aid.split("__").next().unwrap_or(aid).to_string();
            sub_by_base.entry(base).or_default().push(c[1].trim().to_string());
        }
    }
    let has_transition = tr_re.is_match(body);
    let ev_count = blk.get("physical_events").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    let over_cap = ids.len() + usize::from(blk.get("continuity_mode").and_then(Value::as_str) == Some("continue_tail")) > max_images;
    let bkey = blk.get("row_id").and_then(Value::as_str).unwrap_or("").to_string();
    let mut issues = Vec::new();
    let mut bases: Vec<String> = by_base.into_iter().filter(|(_, v)| v.len() > 1).map(|(k, _)| k).collect();
    bases.sort();
    for base in bases {
        let forms: Vec<String> = ids.iter().filter(|x| x.split("__").next() == Some(base.as_str())).cloned().collect();
        let subj_tags = sub_by_base.get(&base).cloned().unwrap_or_default();
        let high_risk = (subj_tags.len() > 1 && !has_transition) || (ev_count >= 2 && over_cap);
        let kind = if high_risk { "multi_form_duplicate_identity_risk" } else { "same_char_multi_form_advisory" };
        let msg = if high_risk {
            format!("{bkey} 同角色 {base} 含多个形态（{}）及独立 Subject {:?}，高并发或缺少显式变身/恢复描写，易出现人物重复或身份漂移", forms.join(" + "), subj_tags)
        } else {
            format!("{bkey} 同角色 {base} 同镜引用多形态（{}，占用 {} 个图槽），建议在自然任务边界拆开过渡", forms.join(" + "), forms.len())
        };
        issues.push(json!({
            "kind": kind, "severity": if high_risk { "high" } else { "advisory" },
            "block_key": bkey, "base_character_id": base, "form_asset_ids": forms,
            "subject_tags": subj_tags, "has_explicit_transition": has_transition, "message": msg
        }));
    }
    issues
}

/// 计算单镜/蓝图截断前参考槽位需求、扫描线并发负载与严格安全拆分边界（严禁切在 `avoid_during_action` 内部）。
pub fn assess_task_overload(blk: &Value, max_images: usize, max_audios: usize, max_total_refs: usize) -> Value {
    let visual_ids = extract_visual_ref_ids(blk);
    let estimation_source = if visual_ids.is_empty() { "blueprint_estimate" } else { "referenced_assets" };
    let (raw_image_count, char_count, prop_count, multi_form_count) = if visual_ids.is_empty() {
        let est = crate::drama::plan_remap::estimate_blueprint_visual_refs(blk);
        (est.raw_image_count, est.char_bases.len(), est.prop_ids.len(), est.multi_form_count)
    } else {
        let mut char_bases = HashSet::new();
        let mut prop_ids = HashSet::new();
        let mut form_counts: HashMap<String, usize> = HashMap::new();
        for id in &visual_ids {
            if is_character_asset_id(id) {
                let b = id.split("__").next().unwrap_or(id).to_string();
                *form_counts.entry(b.clone()).or_insert(0) += 1;
                char_bases.insert(b);
            } else if id.starts_with("prop-") { prop_ids.insert(id.clone()); }
        }
        (visual_ids.len(), char_bases.len(), prop_ids.len(), form_counts.values().filter(|&&v| v > 1).count())
    };
    let raw_audio_count = blk.get("referenced_assets").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| s.contains("#voice/")).collect::<HashSet<_>>().len())
        .unwrap_or(0);
    let relay_reserve = usize::from(blk.get("continuity_mode").and_then(Value::as_str) == Some("continue_tail"));
    let eff_images = raw_image_count + relay_reserve;
    let available_non_relay = max_images.saturating_sub(relay_reserve);

    let phys = blk.get("physical_events").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let avoid_windows: Vec<(f64, f64)> = phys.iter().filter_map(|ev| {
        if ev.get("camera_cut_policy").and_then(Value::as_str) != Some("avoid_during_action") { return None; }
        let (s, e) = (ev.get("start_sec").and_then(Value::as_f64)?, ev.get("end_sec").and_then(Value::as_f64)?);
        if e > s { Some((s, e)) } else { None }
    }).collect();
    let avoid_cnt = avoid_windows.len();
    let overlapping_events = crate::drama::plan_remap::compute_max_overlapping_events(&avoid_windows);
    let motion_cnt = blk.get("motion_designs").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    let state_change_cnt = ["completed_events", "environment_damage", "world_physics"].iter()
        .map(|k| blk.get("exit_state").and_then(|e| e.get(*k)).and_then(Value::as_array).map(Vec::len).unwrap_or(0))
        .sum::<usize>();
    let mut safe_splits = crate::drama::plan_remap::compute_safe_split_boundaries(blk, &avoid_windows);
    // 任务拆分须真正分开高风险动作。动作前的空拍或全部动作后的余量不解决动作拥挤。
    let protected = phys.iter().filter(|ev| ev["camera_cut_policy"] == "avoid_during_action").count();
    let high_sequence = blk["action_feasibility"]["risk_level"] == "high" && (protected >= 2 || super::staging::motion::dense_protected_chain(phys));
    if high_sequence {
        let complete = protected == avoid_cnt;
        safe_splits.retain(|t| complete && avoid_windows.iter().any(|&(_,e)| e <= *t)
            && avoid_windows.iter().any(|&(s,_)| s >= *t) && !avoid_windows.iter().any(|&(s,e)| s < *t && *t < e));
    }
    let projected = eff_images + super::reference_review::scene_reserve(blk, &visual_ids);
    let excess = projected.saturating_sub(max_images.min(max_total_refs.saturating_sub(raw_audio_count)));
    let mut reasons = Vec::new();
    let slot_over = eff_images > max_images || raw_audio_count > max_audios || eff_images + raw_audio_count > max_total_refs;
    if eff_images > max_images { reasons.push(format!("image_slots_exceeded:{eff_images}>{max_images}")); }
    if raw_audio_count > max_audios { reasons.push(format!("audio_slots_exceeded:{raw_audio_count}>{max_audios}")); }
    if eff_images + raw_audio_count > max_total_refs { reasons.push(format!("total_refs_exceeded:{}>{max_total_refs}", eff_images + raw_audio_count)); }
    if !slot_over && excess > 0 { reasons.push(format!("planned_scene_overflow:{excess}")); }
    let overlap_over = overlapping_events >= 2;
    let dense_seq_over = char_count >= 4 && avoid_cnt >= 2 && state_change_cnt >= 3;
    if overlap_over { reasons.push(format!("overlapping_physical_events:{overlapping_events}")); }
    if dense_seq_over { reasons.push(format!("dense_multi_char_sequence:{char_count}chars/{avoid_cnt}events/{state_change_cnt}states")); }
    let mf_over = multi_form_count > 0 && (avoid_cnt >= 2 || state_change_cnt >= 3 || eff_images >= max_images);
    if mf_over { reasons.push(format!("multi_form_high_state_churn:{multi_form_count}mf/{state_change_cnt}states")); }
    if high_sequence { reasons.push("high_risk_action_sequence".into()); }
    let overloaded = slot_over || excess > 0 || overlap_over || dense_seq_over || mf_over || high_sequence;
    let split_recommended = overloaded && !safe_splits.is_empty();
    let level = if overloaded { "overloaded" } else if char_count >= 4 || motion_cnt >= 3 || multi_form_count > 0 { "moderate" } else { "low" };

    json!({
        "estimation_source": estimation_source, "overload_level": level, "split_recommended": split_recommended,
        "raw_image_count": raw_image_count, "relay_reserve": relay_reserve, "projected_image_count": projected, "projected_overflow": excess,
        "effective_image_budget": eff_images, "available_non_relay_slots": available_non_relay,
        "raw_audio_count": raw_audio_count, "char_count": char_count, "prop_count": prop_count,
        "motion_count": motion_cnt, "physical_event_count": phys.len(), "avoid_cut_event_count": avoid_cnt,
        "overlapping_event_count": overlapping_events, "state_change_count": state_change_cnt, "multi_form_count": multi_form_count,
        "safe_split_boundaries": safe_splits, "reasons": reasons,
        "action_mitigation": if high_sequence { blk["action_feasibility"]["mitigation"].as_str().unwrap_or("").chars().take(128).collect::<String>() } else { String::new() },
        "mitigation_steps": ["1. 移除非必要远景/背景参考（禁止删除必需主体）", "2. 简化次要并行动作或把余波/反应移至邻镜", if split_recommended { "3. 仍过载时沿 safe_split_boundaries 自然拆分" } else { "3. 保持连续动作，调整调度和画内主次" }],
    })
}

/// 从 `story_bible.json` 提取精简角色主动性锚点，辅助跨题材代词/主语消歧。
pub fn extract_bible_agency_anchors(bible: &Value) -> Vec<Value> {
    let arr = bible.get("characters").or_else(|| bible.get("character_profiles")).and_then(Value::as_array);
    arr.into_iter().flatten().filter_map(|c| {
        let name = c.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
        let clip = |k: &str| c.get(k).and_then(Value::as_str).map(|s| s.trim().chars().take(60).collect::<String>()).unwrap_or_default();
        Some(json!({ "name": name, "role": clip("role"), "save_the_cat_moment": clip("save_the_cat_moment"), "want_vs_need": clip("want_vs_need") }))
    }).collect()
}

/// 执行整集生产护栏汇总审计（过载、角色多形态、可选匿名环境声音）。
pub fn audit_episode_production_guards(ep: &Value, spec: VideoModelSpec, styled_assets: &Value, voice_cast: &Value) -> Value {
    let cast = collect_cast_names(styled_assets, Some(voice_cast));
    let (mut overload_blocks, mut multi_form_issues, mut opt_voices) = (Vec::new(), Vec::new(), Vec::new());
    let mut high_risk_mf = 0usize;
    for (i, blk) in ep.get("video_15s_blocks").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let bkey = blk.get("row_id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("shot-{:02}", i + 1));
        let ov = assess_task_overload(blk, spec.max_images, spec.max_audios, spec.max_total_refs);
        if ov["overload_level"] != "low" {
            overload_blocks.push(json!({"block_index": i + 1, "block_key": bkey, "assessment": ov}));
        }
        for mf in detect_multi_form_characters(blk, spec.max_images) {
            if mf["kind"].as_str() == Some("multi_form_duplicate_identity_risk") { high_risk_mf += 1; }
            multi_form_issues.push(mf);
        }
        let phint = blk.get("prompt").and_then(Value::as_str).unwrap_or("");
        for dl in blk.get("dialogue_lines").and_then(Value::as_array).into_iter().flatten() {
            let (vtype, req) = classify_dialogue_voice_source(dl, &cast, phint);
            if !req {
                opt_voices.push(json!({"block_index": i + 1, "block_key": bkey, "speaker": dl.get("speaker"), "voice_source_type": vtype, "line": dl.get("line")}));
            }
        }
    }
    json!({"overload_blocks": overload_blocks, "multi_form_issues": multi_form_issues, "high_risk_multi_form_count": high_risk_mf, "optional_ambient_voices": opt_voices})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_voice_source_taxonomy_and_negatives() {
        let cast: HashSet<String> = ["甲角色".into(), "char-001".into()].into_iter().collect();
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "甲角色", "voice_source_type": "anonymous_pa"}), &cast, ""), ("named_character", true));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "广播员", "voice_source_type": "anonymous_pa", "vocal_bracket": "公共扩声，无口型"}), &cast, ""), ("named_announcer", true));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "广播站长", "voice_source_type": "anonymous_pa", "vocal_bracket": "公共广播"}), &cast, ""), ("named_announcer", true));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "Station Announcer", "voice_source_type": "anonymous_pa"}), &cast, ""), ("named_announcer", true));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "车站广播", "vocal_bracket": "现场公共扩声，窄频带远响，无口型"}), &cast, ""), ("anonymous_pa", false));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "人群", "voice_source_type": "crowd_ambience"}), &cast, ""), ("crowd_ambience", false));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "门禁提示音", "voice_source_type": "device_prompt"}), &cast, ""), ("device_prompt", false));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "播音员甲", "voice_source_type": "named_announcer"}), &cast, ""), ("named_announcer", true));
        assert_eq!(classify_dialogue_voice_source(&json!({"speaker": "路人乙", "voice_source_type": "named_offscreen"}), &cast, ""), ("named_offscreen", true));
    }
    #[test]
    fn test_multi_form_and_overload_safe_splits() {
        let blk = json!({
            "row_id": "sh_x", "generation_duration_sec": 13, "continuity_mode": "continue_tail",
            "referenced_assets": ["@drama{char-001:A}", "@drama{char-001__outfit-01:A变身}", "@drama{char-002:B}", "@drama{char-003:C}", "@drama{char-004:D}", "@drama{prop-001:P1}", "@drama{prop-002:P2}", "@drama{prop-003:P3}", "@drama{scene-001:S}"],
            "camera_cut_points": [2.0, 4.2, 7.0, 11.8],
            "physical_events": [
                {"event_id": "e1", "start_sec": 0.2, "end_sec": 3.9, "camera_cut_policy": "avoid_during_action"},
                {"event_id": "e2", "start_sec": 4.3, "end_sec": 11.5, "camera_cut_policy": "avoid_during_action"}
            ],
            "exit_state": {"completed_events": ["a", "b"], "environment_damage": ["c"]},
            "prompt": "subject_definitions: <Subject 1> @drama{char-001:A}; <Subject 2> @drama{char-001__outfit-01:A变身}.\ndetailed_description: Both stand here."
        });
        let mf = detect_multi_form_characters(&blk, 9);
        assert_eq!(mf[0]["kind"], "multi_form_duplicate_identity_risk");
        let ov = assess_task_overload(&blk, 9, 3, 12);
        assert_eq!(ov["effective_image_budget"], 10);
        assert_eq!(ov["overlapping_event_count"], 1);
        assert_eq!(ov["split_recommended"], true);
        let splits: Vec<f64> = ov["safe_split_boundaries"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        assert!(!splits.contains(&2.0) && !splits.contains(&7.0));
        assert!(splits.contains(&4.2) && splits.contains(&11.8));
    }
}

/// 过载是风险级别。仅有安全切点时才建议拆任务。
pub(super) fn overload_hint(ov: &Value, factors: &mut Vec<String>, tips: &mut Vec<String>) -> u32 {
    if ov["overload_level"] != "overloaded" { return 0; }
    if ov["reasons"].as_array().is_some_and(|a| a.iter().any(|r| r == "high_risk_action_sequence")) {
        factors.push("high_risk_action_sequence".into());
        tips.push(format!("主动作从受力到落稳持续跟拍。{}。按自然进程标出中途可见结果，次要人物只在因果生效处展示关键动作，禁用长时间停姿填满余量。", ov["action_mitigation"].as_str().unwrap_or("")));
    }
    if ov["split_recommended"] == true {
        factors.push("task_overload_split_recommended".into());
        tips.push("优先减少次要参考或移走余波，仍过载时仅沿安全边界拆分。".into());
    } else {
        factors.push("task_overload_no_safe_split".into());
        tips.push("无安全拆点。保留连续动作，错开非必要并发或调整前后景，保持因果与必要参考。".into());
    }
    3
}
