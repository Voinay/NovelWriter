//! 动态时长分镜拆分重映射、蓝图级槽位估算、扫描线并发与严格安全拆分点（零 LLM、零硬编码）。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Default)]
pub struct BlueprintRefEstimate {
    pub raw_image_count: usize,
    pub char_bases: HashSet<String>,
    pub prop_ids: HashSet<String>,
    pub scene_ids: HashSet<String>,
    pub multi_form_count: usize,
}

fn norm_base_name(raw: &str) -> String {
    let s = raw.trim();
    let s = s.split('·').next().unwrap_or(s);
    let s = s.split('(').next().unwrap_or(s);
    s.split('（').next().unwrap_or(s).trim().to_string()
}

/// 当蓝图尚无 `referenced_assets` 时，从 `expected_asset_ids` 或状态/运动/空间/装备字段估算视觉槽位与多形态需求。
pub fn estimate_blueprint_visual_refs(bp: &Value) -> BlueprintRefEstimate {
    static MF_RE: OnceLock<Regex> = OnceLock::new();
    let mf_re = MF_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:transforms?\s+into|reverts?\s+to|switches?\s+form|de-?transforms?)\b|形态|变身|换装|恢复常|退回常|常服|战甲|共鸣态").unwrap()
    });
    let mut est = BlueprintRefEstimate::default();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut forms_by_base: HashMap<String, usize> = HashMap::new();
    let mut has_expected = false;

    if let Some(arr) = bp.get("expected_asset_ids").and_then(Value::as_array) {
        for raw in arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            has_expected = true;
            let aid = raw.strip_prefix("@drama{").and_then(|x| x.strip_suffix('}')).unwrap_or(raw).split(':').next().unwrap_or(raw).split('#').next().unwrap_or(raw).trim().to_string();
            if aid.is_empty() || !seen_ids.insert(aid.clone()) { continue; }
            if crate::drama::production_guards::is_character_asset_id(&aid) {
                let b = aid.split("__").next().unwrap_or(&aid).to_string();
                *forms_by_base.entry(b.clone()).or_insert(0) += 1; est.char_bases.insert(b);
            } else if aid.starts_with("prop-") { est.prop_ids.insert(aid); }
            else if aid.starts_with("scene-") { est.scene_ids.insert(aid); }
        }
        est.multi_form_count = forms_by_base.values().filter(|&&v| v > 1).count();
    }
    if !has_expected {
        for st in ["entry_state", "exit_state"].iter().filter_map(|k| bp.get(*k)) {
            for c in st.get("characters").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let b = norm_base_name(c);
                if !b.is_empty() && b != "无" && !b.eq_ignore_ascii_case("none") { est.char_bases.insert(b); }
            }
            for p in st.get("weapons_props").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                let b = norm_base_name(p);
                if !b.is_empty() && b != "无" && !b.eq_ignore_ascii_case("none") { est.prop_ids.insert(b); }
            }
        }
        for m in bp.get("motion_designs").and_then(Value::as_array).into_iter().flatten() {
            if let Some(s) = m.get("subject").and_then(Value::as_str).map(norm_base_name).filter(|s| !s.is_empty()) { est.char_bases.insert(s); }
        }
        for sp in bp.get("spatial_interactions").and_then(Value::as_array).into_iter().flatten() {
            for b in ["actor", "target"].iter().filter_map(|k| sp.get(*k).and_then(Value::as_str)).map(norm_base_name).filter(|s| !s.is_empty()) {
                if b.starts_with("prop-") { est.prop_ids.insert(b); } else { est.char_bases.insert(b); }
            }
        }
        for g in bp.get("gear_states").and_then(Value::as_array).into_iter().flatten() {
            if let Some(pid) = g.get("prop_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) { est.prop_ids.insert(pid.to_string()); }
        }
        if est.scene_ids.is_empty() { est.scene_ids.insert("scene-est-01".into()); }
        seen_ids = est.char_bases.iter().chain(est.prop_ids.iter()).chain(est.scene_ids.iter()).cloned().collect();
    }
    let mut form_text = bp.get("beat_goal").and_then(Value::as_str).unwrap_or("").to_string();
    for s in bp.get("must_keep_beats").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) { form_text.push(' '); form_text.push_str(s); }
    for st in ["entry_state", "exit_state"].iter().filter_map(|k| bp.get(*k)) {
        for s in ["characters", "world_physics", "completed_events"].iter().flat_map(|ak| st.get(*ak).and_then(Value::as_array).into_iter().flatten()).filter_map(Value::as_str) {
            form_text.push(' '); form_text.push_str(s);
        }
    }
    let text_mf = mf_re.is_match(&form_text);
    let extra_mf_slot = usize::from(text_mf && est.multi_form_count == 0);
    if text_mf && est.multi_form_count == 0 { est.multi_form_count = 1; }
    est.raw_image_count = seen_ids.len() + extra_mf_slot;
    est
}

/// 标准扫描线算法：返回真正时间重叠的 `avoid_during_action` 事件最大并发数（端点相接不算重叠）。
pub fn compute_max_overlapping_events(windows: &[(f64, f64)]) -> usize {
    let mut pts: Vec<(f64, i32)> = Vec::with_capacity(windows.len() * 2);
    for &(s, e) in windows { if e > s { pts.push((s, 1)); pts.push((e, -1)); } }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let (mut cur, mut best) = (0i32, 0i32);
    for (_, d) in pts { cur += d; if cur > best { best = cur; } }
    best.max(0) as usize
}

/// 严格计算安全拆分边界：必须满足 `0.5 <= t <= task_dur - 0.5` 且严禁落入任何 `avoid_during_action` 开区间内部。
pub fn compute_safe_split_boundaries(blk: &Value, avoid_windows: &[(f64, f64)]) -> Vec<f64> {
    let task_dur = blk.get("generation_duration_sec").or_else(|| blk.get("duration_sec")).or_else(|| blk.get("target_duration_sec")).and_then(Value::as_f64).unwrap_or(0.0);
    let mut cands: Vec<f64> = blk.get("camera_cut_points").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect();
    for ev in blk.get("physical_events").and_then(Value::as_array).into_iter().flatten() {
        if let Some(v) = ev.get("end_sec").and_then(Value::as_f64) { cands.push(v); }
    }
    cands.sort_by(|a, b| a.total_cmp(b));
    let mut safe: Vec<f64> = Vec::new();
    for t in cands {
        if t < 0.5 || (task_dur > 0.0 && t > task_dur - 0.5) || avoid_windows.iter().any(|&(s, e)| t > s && t < e) { continue; }
        let rounded = (t * 100.0).round() / 100.0;
        if safe.last().is_none_or(|prev| (rounded - prev).abs() > 0.25) { safe.push(rounded); }
    }
    safe
}

/// 按 `source_blueprint_index` 重映射 Pass-2A 拆分后的 `block_index`、`row_id`、`relay_from_block_key` 与 BGM 区间。
/// 返回 `(is_split_child, resolved_src_bp_idx)`，防止父蓝图覆盖拆分后的子块状态。
pub fn remap_split_episode_blocks(ep: &mut Value, director_plan: Option<&Value>) -> (Vec<bool>, Vec<Option<usize>>) {
    let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(1);
    let bp_by_idx: HashMap<usize, Value> = director_plan
        .and_then(|p| p.get("block_blueprints"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|b| Some((b.get("block_index")?.as_u64()? as usize, b.clone()))).collect())
        .unwrap_or_default();
    let bp_count = bp_by_idx.len();

    let cues_mapped = ep.pointer("/bgm_cue_sheet/task_keys_resolved").and_then(Value::as_bool)==Some(true);
    let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) else {
        return (vec![], vec![]);
    };
    let n = blks.len();
    let any_src = blks.iter().any(|b| b.get("source_blueprint_index").and_then(Value::as_u64).is_some());
    let mut src_bp_ids: Vec<Option<usize>> = Vec::with_capacity(n);
    let mut orig_to_new: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, blk) in blks.iter().enumerate() {
        let src = blk.get("source_blueprint_index").and_then(Value::as_u64).map(|v| v as usize)
            .filter(|&v| v >= 1 && (bp_count == 0 || bp_by_idx.contains_key(&v)))
            .or_else(|| if !any_src && n == bp_count { Some(i + 1) } else { None });
        src_bp_ids.push(src);
        if let Some(s) = src { orig_to_new.entry(s).or_default().push(i + 1); }
    }

    let mut is_split_child = vec![false; n];
    let mut pos_seen: HashMap<usize, usize> = HashMap::new();
    for (i, blk) in blks.iter_mut().enumerate() {
        let new_idx = i + 1;
        blk["block_index"] = json!(new_idx);
        blk["row_id"] = json!(format!("shot-ep{ep_num:02}-{new_idx:02}"));
        let src = src_bp_ids[i];
        let pos_in_src = src.map(|s| { let e = pos_seen.entry(s).or_insert(0); let p = *e; *e += 1; p }).unwrap_or(0);
        if let Some(s) = src {
            blk["source_blueprint_index"] = json!(s);
            if orig_to_new.get(&s).is_some_and(|v| v.len() > 1) { is_split_child[i] = true; }
        }

        let cur_rkey = blk.get("relay_from_block_key").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let cmode = blk.get("continuity_mode").and_then(Value::as_str).unwrap_or("");
        if let Some(ridx) = blk.get("relay_from_block_index").and_then(Value::as_u64).map(|v| v as usize).filter(|&v| v >= 1 && v < new_idx) {
            blk["relay_from_block_key"] = json!(format!("shot-ep{ep_num:02}-{ridx:02}"));
        } else if is_split_child[i] && pos_in_src > 0 && cmode == "continue_tail" && cur_rkey.is_empty() {
            blk["relay_from_block_index"] = json!(new_idx - 1);
            blk["relay_from_block_key"] = json!(format!("shot-ep{ep_num:02}-{:02}", new_idx - 1));
        } else if pos_in_src == 0 {
            if let Some(bp) = src.and_then(|s| bp_by_idx.get(&s)) {
                if let Some(prev_bp) = bp.get("relay_from_block_index").and_then(Value::as_u64).map(|v| v as usize) {
                    if let Some(&mapped_last) = orig_to_new.get(&prev_bp).and_then(|v| v.last()).filter(|&&m| m >= 1 && m < new_idx) {
                        let old_key = format!("shot-ep{ep_num:02}-{prev_bp:02}");
                        if cur_rkey.is_empty() || cur_rkey == old_key {
                            blk["relay_from_block_index"] = json!(mapped_last);
                            blk["relay_from_block_key"] = json!(format!("shot-ep{ep_num:02}-{mapped_last:02}"));
                        }
                    }
                }
            }
        }
    }

    if !cues_mapped && n != bp_count && !orig_to_new.is_empty() && ep["bgm_cue_sheet"].is_object() {
        ep["bgm_cue_sheet"]["task_keys_resolved"] = json!(true);
        let ep_prefix = format!("shot-ep{ep_num:02}-");
        if let Some(cues) = ep.pointer_mut("/bgm_cue_sheet/cues").and_then(Value::as_array_mut) {
            for cue in cues.iter_mut() {
                let Some(bks) = cue.get("block_keys").and_then(Value::as_array) else { continue };
                let mut expanded: Vec<String> = Vec::new();
                let mut nums: Vec<usize> = Vec::new();
                for k in bks.iter().filter_map(Value::as_str) {
                    if let Some(orig) = k.strip_prefix(&ep_prefix).and_then(|s| s.parse::<usize>().ok()) {
                        if let Some(new_list) = orig_to_new.get(&orig) {
                            for &ni in new_list {
                                let nk = format!("{ep_prefix}{ni:02}");
                                if !expanded.contains(&nk) { expanded.push(nk); nums.push(ni); }
                            }
                            continue;
                        }
                    }
                    if !expanded.contains(&k.to_string()) { expanded.push(k.to_string()); }
                }
                if !expanded.is_empty() {
                    cue["block_keys"] = json!(expanded);
                    if let (Some(&lo), Some(&hi)) = (nums.iter().min(), nums.iter().max()) {
                        cue["block_id"] = json!(if lo == hi { format!("S{lo:02}") } else { format!("S{lo:02}-S{hi:02}") });
                    }
                }
            }
        }
    }
    crate::drama::cue_timing::align(ep);
    (is_split_child, src_bp_ids)
}

fn parse_tok_id(tok: &str) -> Option<(bool, String)> {
    let inner = tok.strip_prefix("@drama{")?.strip_suffix('}')?;
    let head = inner.split(':').next()?.trim();
    if head.is_empty() { return None; }
    if let Some((cid, _)) = head.split_once("#voice/") { Some((true, cid.trim().to_string())) }
    else { Some((false, head.split('#').next().unwrap_or(head).trim().to_string())) }
}

/// 同步并清理单元 `referenced_assets`：当 `prompt` 已替换场景或删除角色多余形态时剔除陈旧残留，并补齐新增引用。
pub fn prune_and_sync_unit_refs(unit: &mut Value, drama_re: &Regex) -> (usize, usize) {
    let prompt = unit.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
    let mut prompt_vis_ids: HashSet<String> = HashSet::new();
    let mut prompt_tokens: Vec<((bool, String), String)> = Vec::new();
    for m in drama_re.find_iter(&prompt) {
        let tok = m.as_str();
        if let Some(key) = parse_tok_id(tok) {
            if !key.0 { prompt_vis_ids.insert(key.1.clone()); }
            prompt_tokens.push((key, tok.to_string()));
        }
    }
    let prompt_scenes: HashSet<&str> = prompt_vis_ids.iter().map(String::as_str).filter(|s| s.starts_with("scene-")).collect();
    let has_sd = prompt.lines().any(|l| l.trim_start().starts_with("subject_definitions:"));
    let prompt_char_bases: HashSet<&str> = prompt_vis_ids.iter().filter(|s| s.starts_with("char-")).map(|s| s.split("__").next().unwrap_or(s.as_str())).collect();

    let orig = match unit.get("referenced_assets") {
        Some(Value::Array(a)) => a.clone(),
        None | Some(Value::Null) => Vec::new(),
        Some(v) => vec![json!({"invalid_list":v})],
    };
    let mut refs: Vec<String> = Vec::with_capacity(orig.len());
    let mut seen_keys: HashSet<(bool, String)> = HashSet::new();
    let mut removed = 0usize;
    let mut invalid = Vec::new();
    for raw in orig {
        let Value::String(r) = raw else {
            invalid.push(raw.to_string());
            removed += 1;
            continue;
        };
        let drop_stale = if let Some((false, ref id)) = parse_tok_id(&r) {
            (!prompt_scenes.is_empty() && id.starts_with("scene-") && !prompt_scenes.contains(id.as_str()))
                || (has_sd && id.starts_with("char-") && {
                    let base = id.split("__").next().unwrap_or(id.as_str());
                    prompt_char_bases.contains(base) && !prompt_vis_ids.contains(id.as_str())
                })
        } else { false };
        if drop_stale { removed += 1; continue; }
        if let Some(k) = parse_tok_id(&r) {
            if seen_keys.insert(k) { refs.push(r); }
        } else {
            invalid.push(r);
            removed += 1;
        }
    }
    if !invalid.is_empty() {unit["invalid_reference_tokens"]=json!(invalid);}
    let mut added = 0usize;
    for (k, tok) in prompt_tokens {
        if seen_keys.insert(k) { refs.push(tok); added += 1; }
    }
    if added > 0 || removed > 0 { unit["referenced_assets"] = json!(refs); }
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_strict_split_boundaries_and_overlap_sweep_line() {
        let blk = json!({
            "generation_duration_sec": 8,
            "camera_cut_points": [0.0, 1.1, 8.0, 9.0],
            "physical_events": [{"start_sec": 1.0, "end_sec": 8.0, "camera_cut_policy": "avoid_during_action"}]
        });
        assert_eq!(compute_safe_split_boundaries(&blk, &[(1.0, 8.0)]), Vec::<f64>::new());
        assert_eq!(compute_max_overlapping_events(&[(0.2, 3.9), (4.3, 11.5)]), 1);
        assert_eq!(compute_max_overlapping_events(&[(1.0, 5.0), (5.0, 8.0)]), 1);
        assert_eq!(compute_max_overlapping_events(&[(1.0, 5.0), (3.0, 7.0)]), 2);
    }

    #[test]
    fn test_blueprint_overload_split_remap_and_pass3_scene_swap() {
        // 1. 无 referenced_assets 的高负载蓝图必须被识别为 split_recommended=true
        let bp8 = json!({
            "block_index": 8, "scene_type": "action", "continuity_mode": "continue_tail",
            "generation_duration_sec": 15, "camera_cut_points": [4.2, 11.0],
            "beat_goal": "角色由共鸣态切换回常服并脱险",
            "physical_events": [
                {"event_id": "e1", "start_sec": 0.2, "end_sec": 3.9, "camera_cut_policy": "avoid_during_action"},
                {"event_id": "e2", "start_sec": 4.4, "end_sec": 10.6, "camera_cut_policy": "avoid_during_action"}
            ],
            "entry_state": {"characters": ["角色A(共鸣态)", "角色B", "角色C", "角色D", "角色E"], "weapons_props": ["道具1", "道具2", "道具3"]},
            "exit_state": {"characters": ["角色A(常服)"], "completed_events": [" ev1", "ev2"], "environment_damage": ["dmg1"], "world_physics": ["wp1"]}
        });
        let plan_load = crate::drama::prompt_load_guard::assess_plan_structural_load(&json!({"block_blueprints": [bp8.clone()]}), 9);
        let b0 = &plan_load["blocks"][0];
        assert_eq!(b0["split_recommended"], true);
        assert_eq!(b0["estimation_source"], "blueprint_estimate");
        let ss: Vec<f64> = b0["safe_split_boundaries"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        assert!(ss.contains(&4.2) && ss.contains(&11.0));

        // 2. Pass-2A 将 BP08 拆为 2 块且 BP09 接力自 BP08：lint_and_enrich 不覆盖子块且正确重映射接力与 BGM
        let mut bps: Vec<Value> = (1..=7).map(|i| json!({"block_index": i, "scene_type": "dialogue", "target_duration_sec": 5.0, "generation_duration_sec": 5, "continuity_mode": "independent", "shot_size": "中景", "camera_movement": "固定"})).collect();
        bps.push(json!({"block_index": 8, "scene_type": "action", "target_duration_sec": 15.0, "generation_duration_sec": 15, "continuity_mode": "continue_tail", "relay_from_block_index": 7, "shot_size": "全景", "camera_movement": "横移", "physical_events": [{"event_id": "parent_full"}]}));
        bps.push(json!({"block_index": 9, "scene_type": "transition", "target_duration_sec": 6.0, "generation_duration_sec": 6, "continuity_mode": "continue_tail", "relay_from_block_index": 8, "shot_size": "近景", "camera_movement": "缓推"}));
        let plan = json!({"block_blueprints": bps});
        let mut ep_blks: Vec<Value> = (1..=7).map(|i| json!({"block_index": i, "source_blueprint_index": i, "duration_sec": 5, "prompt": "p"})).collect();
        ep_blks.push(json!({"block_index": 8, "source_blueprint_index": 8, "target_duration_sec": 6.0, "generation_duration_sec": 6, "continuity_mode": "continue_tail", "relay_from_block_index": 7, "physical_events": [{"event_id": "child_a"}], "prompt": "pa"}));
        ep_blks.push(json!({"block_index": 9, "source_blueprint_index": 8, "target_duration_sec": 7.0, "generation_duration_sec": 7, "continuity_mode": "continue_tail", "physical_events": [{"event_id": "child_b"}], "prompt": "pb"}));
        ep_blks.push(json!({"block_index": 10, "source_blueprint_index": 9, "target_duration_sec": 6.0, "generation_duration_sec": 6, "continuity_mode": "continue_tail", "prompt": "pc"}));
        let mut ep = json!({"episode_num": 1, "video_15s_blocks": ep_blks, "bgm_cue_sheet": {"cues": [{"block_id": "S08-S09", "block_keys": ["shot-ep01-08", "shot-ep01-09"]}]}});
        crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        let ob = ep["video_15s_blocks"].as_array().unwrap();
        assert_eq!(ob[7]["generation_duration_sec"], 6);
        assert_eq!(ob[7]["physical_events"][0]["event_id"], "child_a");
        assert_eq!(ob[8]["generation_duration_sec"], 7);
        assert_eq!(ob[8]["relay_from_block_key"], "shot-ep01-08");
        assert_eq!(ob[9]["relay_from_block_key"], "shot-ep01-09");
        assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["block_keys"], json!(["shot-ep01-08", "shot-ep01-09", "shot-ep01-10"]));
        assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["block_id"], "S08-S10");

        // 3. Pass-3 仅在 prompt 替换场景状态且保留旧 referenced_assets -> 清理陈旧引用并同步 prompt_variants
        let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
        let mut swap_blk = json!({
            "row_id": "shot-ep01-01", "duration_sec": 6,
            "referenced_assets": ["@drama{scene-001__state-01:终态}", "@drama{char-001:甲}", "@drama{char-001__outfit-01:甲变身}"],
            "prompt": "subject_definitions: <Subject 1> @drama{scene-001__state-01:终态}; <Subject 2> @drama{char-001__outfit-01:甲变身}.\ndetailed_description: Initial."
        });
        let rev = json!({
            "prompt": "subject_definitions: <Subject 1> @drama{scene-001:主景}; <Subject 2> @drama{char-001:甲}.\ndetailed_description: Clean single state scene and base form."
        });
        crate::drama::storyboard_critic::apply_pass3_block_revision(&mut swap_blk, &rev, &json!({"characters": []}), &[], spec);
        let refs_str = swap_blk["referenced_assets"].to_string();
        assert!(refs_str.contains("scene-001:主景") && !refs_str.contains("state-01"), "{refs_str}");
        assert!(refs_str.contains("char-001:甲") && !refs_str.contains("outfit-01"), "{refs_str}");
        assert!(swap_blk["prompt_variants"]["minimax_h3"].as_str().unwrap().contains("scene-001:主景"));
    }
}
