//! 本地零 Token 结构与提示词负载评估器（Pass-1 后预估 + Pass-2B 后分析 + Pass-4 终检）。
//!
//! 关键不变量：
//! 1. **三态切镜点语义**：字段缺失 = `unknown`；`[]` = `confirmed_zero`（已明确无切镜）；非空 = `explicit`；
//!    绝不把 `one take` 动作时间段边界当成摄影机切镜触发高置信 `physical_event_mid_cut`；
//! 2. **按参与者独立校核空间可达性**：绝不拼接其他角色的 `motion_designs` 抵消当前交互矛盾；
//! 3. 不同空间节点存在非空 `trajectory` 不自动证明可达，须包含位移/接近/接触/远程作用动词；
//! 4. 仅作结构性风险参考，不设固定词数/镜数硬门禁。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::drama::prompt_metrics::compute_prompt_metrics;
use crate::drama::video_prompt_adapter::VideoModelSpec;

/// 三态摄影机切镜点表示：区分未知、已确认无切镜与显式切点。
#[derive(Debug, Clone)]
pub enum CutPointsState {
    Unknown,
    ConfirmedNoCuts,
    Explicit(Vec<f64>),
}

impl CutPointsState {
    pub fn as_label(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::ConfirmedNoCuts => "confirmed_zero",
            Self::Explicit(_) => "explicit",
        }
    }
}

/// 从镜头 JSON 读取三态 `camera_cut_points`（严格区分缺失与空数组 `[]`）。
pub fn read_cut_points_state(blk: &Value) -> CutPointsState {
    match blk.get("camera_cut_points") {
        None | Some(Value::Null) => CutPointsState::Unknown,
        Some(Value::Array(arr)) if arr.is_empty() => CutPointsState::ConfirmedNoCuts,
        Some(Value::Array(arr)) => {
            let mut cuts: Vec<f64> = arr.iter().filter_map(Value::as_f64).collect();
            cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if cuts.is_empty() { CutPointsState::Unknown } else { CutPointsState::Explicit(cuts) }
        }
        _ => CutPointsState::Unknown,
    }
}

pub use super::spatial_checks::check_spatial_contradictions;


/// 按三态切镜点精确核验受保护物理事件 `(start_sec, end_sec)`（未知切点绝不产生高置信误报）。
fn check_physical_event_cuts(phys: &[Value], cut_state: &CutPointsState, prompt_explicit_cuts: usize) -> (Vec<String>, Vec<String>, u32) {
    let mut factors = Vec::new();
    let mut suggestions = Vec::new(); let mut risk = 0u32;
    for ev in phys {
        if ev.get("camera_cut_policy").and_then(Value::as_str) != Some("avoid_during_action") {
            continue;
        }
        let eid = ev.get("event_id").and_then(Value::as_str).unwrap_or("event");
        match cut_state {
            CutPointsState::ConfirmedNoCuts => continue,
            CutPointsState::Explicit(cuts) => {
                if let (Some(st), Some(en)) = (ev.get("start_sec").and_then(Value::as_f64), ev.get("end_sec").and_then(Value::as_f64)) {
                    if en > st {
                        if let Some(&c) = cuts.iter().find(|&&cp| cp > st + 0.15 && cp < en - 0.15) {
                            factors.push(format!("physical_event_mid_cut:{eid}@{c:.1}s"));
                            suggestions.push(format!("显式切点 {c:.1}s 落入受保护事件 {eid}({st:.1}-{en:.1}s) 内部，建议移至事件前后或改 allow_match_cut"));
                            risk += 2;
                        }
                        continue;
                    }
                }
                factors.push(format!("low_confidence_event_timing_missing:{eid}"));
                suggestions.push(format!("事件 {eid} 未标 start_sec/end_sec（低置信提醒），请人工核对切点未切断动作"));
            }
            CutPointsState::Unknown => {
                if prompt_explicit_cuts > 0 {
                    factors.push(format!("low_confidence_cut_unknown:{eid}"));
                    suggestions.push(format!("事件 {eid} 未声明显式 camera_cut_points 但正文含 {prompt_explicit_cuts} 处切镜词（低置信提醒），建议显式标注切点或确认 []"));
                }
            }
        }
    }
    (factors, suggestions, risk)
}

/// Pass-1 后本地结构负载预估（零 LLM Token）：紧凑喂给 Pass-2B。
pub fn assess_plan_structural_load(plan: &Value, max_images: usize) -> Value {
    assess_blocks(plan["block_blueprints"].as_array().map(Vec::as_slice).unwrap_or_default(), max_images, 3, max_images+3)
}

/// 对蓝图或拆分重排后的完整序列计算软风险。
pub(super) fn assess_blocks(blueprints: &[Value], max_images: usize, max_audio: usize, total: usize) -> Value {
    let mut block_reports: Vec<Value> = Vec::new();
    let mut overall_score = 0u32;
    for (idx, bp) in blueprints.iter().enumerate() {
        let bidx = bp.get("block_index").and_then(Value::as_u64).unwrap_or((idx + 1) as u64);
        let dur = bp.get("generation_duration_sec").and_then(Value::as_u64).unwrap_or(6).max(1);
        let cmode = bp.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
        let omode = bp.get("opening_frame_mode").and_then(Value::as_str).unwrap_or("");
        let scene_type = bp.get("scene_type").and_then(Value::as_str).unwrap_or("dialogue");
        let phys = bp.get("physical_events").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let motions = bp.get("motion_designs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let spatial = bp.get("spatial_interactions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let gears = bp.get("gear_states").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let chars_n = bp.pointer("/entry_state/characters").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
        let props_n = gears.len().max(bp.pointer("/entry_state/weapons_props").and_then(Value::as_array).map(Vec::len).unwrap_or(0));

        let (mut factors, mut suggestions, mut risk) = super::staging::assess(blueprints, idx);
        if cmode == "continue_tail" && matches!(omode, "in_medias_res" | "establishing_empty") {
            factors.push(format!("opening_mode_mismatch:{cmode}+{omode}")); suggestions.push("continue_tail 必须用 relay_tail 继承尾帧".into()); risk += 2;
        }
        if cmode == "independent" && omode == "establishing_empty" && matches!(scene_type, "action" | "rescue" | "dialogue") {
            factors.push("empty_opening_for_active_scene".into()); suggestions.push("动作/对话独立镜宜用 in_medias_res".into()); risk += 1;
        }
        for (code, msg) in check_spatial_contradictions(spatial, motions) {
            risk += super::spatial_checks::weight(&code);
            factors.push(code); suggestions.push(msg);
        }
        let (ef, es, er) = check_physical_event_cuts(phys, &read_cut_points_state(bp), 0);
        factors.extend(ef); suggestions.extend(es); risk += er;
        if chars_n >= 3 && props_n >= 3 { factors.push(format!("high_entity_concurrency:{chars_n}c+{props_n}p")); suggestions.push("仅保留直接互动对象".into()); risk += 1; }
        if motions.len() >= 3 && dur <= 6 { factors.push(format!("dense_motion_count:{}_in_{dur}s", motions.len())); suggestions.push("短镜聚焦 1 个核心运动".into()); risk += 1; }
        if chars_n + props_n > max_images { factors.push(format!("ref_pressure:{}_vs_cap_{max_images}", chars_n + props_n)); suggestions.push("仅挂必要核心参考".into()); risk += 1; }

        let ov = crate::drama::production_guards::assess_task_overload(bp, max_images, max_audio, total);
        risk += super::production_guards::overload_hint(&ov, &mut factors, &mut suggestions);
        let level = if risk >= 3 { "overloaded" } else if risk >= 1 { "moderate" } else { "low" };
        if risk >= 3 { overall_score = overall_score.max(2); } else if risk >= 1 { overall_score = overall_score.max(1); }
        if !factors.is_empty() {
            block_reports.push(json!({"block_index": bidx, "level": level, "factors": factors, "suggestions": suggestions, "split_recommended": ov["split_recommended"], "estimation_source": ov["estimation_source"], "effective_image_budget": ov["effective_image_budget"], "available_non_relay_slots": ov["available_non_relay_slots"], "overlapping_event_count": ov["overlapping_event_count"], "multi_form_count": ov["multi_form_count"], "safe_split_boundaries": ov["safe_split_boundaries"], "reasons": ov["reasons"]}));
        }
    }
    json!({ "overall_level": match overall_score { 2 => "overloaded", 1 => "moderate", _ => "low" }, "blocks": block_reports })
}

/// Pass-2B 后与 Pass-4 终检：对真实提示词执行精确多方言统计、三态切镜检查与空间矛盾分析。
pub fn analyze_episode_prompt_load(ep: &mut Value, spec: VideoModelSpec) -> Value {
    let neg_re = Regex::new(r"(?i)\b(NEVER|MUST NOT|DO NOT|NO second|NO weapon)\b|绝不|严禁").unwrap();
    let mut per_block_summary = Vec::new();
    let mut overloaded_blocks = Vec::new();
    let mut issue_counts: HashMap<String, usize> = HashMap::new();

    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for idx in 0..blks.len() {
            let (mut factors, mut suggestions, mut risk) = super::staging::assess(blks, idx);
            for kind in factors.iter().filter_map(|f| f.split(':').next()) { *issue_counts.entry(kind.to_owned()).or_default() += 1; }
            let blk = &mut blks[idx];
            let bidx = blk.get("block_index").and_then(Value::as_u64).unwrap_or((idx + 1) as u64);
            let label = format!("S{bidx:02}");
            let prompt = blk.get("prompt").and_then(Value::as_str).unwrap_or("");
            let dur = blk.get("generation_duration_sec").or_else(|| blk.get("duration_sec")).and_then(Value::as_u64).unwrap_or(6).max(1);
            let dialect = blk.get("prompt_dialect").and_then(Value::as_str).unwrap_or(spec.id);
            let m = compute_prompt_metrics(prompt, dialect, dur);
            let cut_state = read_cut_points_state(blk);
            if !m.prompt_cut_times.is_empty() && !matches!(cut_state,CutPointsState::Unknown) &&
                !blk["camera_cut_points"].as_array().is_some_and(|a|a.iter().filter_map(Value::as_f64).eq(m.prompt_cut_times.iter().copied())) {
                factors.push("camera_cut_mismatch".into()); suggestions.push(format!("正文切点 {:?} 与导演计划不一致",m.prompt_cut_times)); risk+=1;
            }
            let resolved_cuts = match &cut_state {
                CutPointsState::ConfirmedNoCuts => 0,
                CutPointsState::Explicit(v) => v.len(),
                CutPointsState::Unknown => m.prompt_explicit_cut_count,
            };
            let cmode = blk.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
            let omode = blk.get("opening_frame_mode").and_then(Value::as_str).unwrap_or("");
            let ref_imgs = blk.get("referenced_assets").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(|s| !s.contains("#voice/")).count()).unwrap_or(0);
            let neg_hits: Vec<String> = neg_re.find_iter(prompt).map(|x| x.as_str().to_string()).collect();
            let phys = blk.get("physical_events").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
            let motions = blk.get("motion_designs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
            let spatial = blk.get("spatial_interactions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
            if !m.merged_cross_section_repeats.is_empty() {
                factors.push(format!("cross_section_redundancy:{}", m.merged_cross_section_repeats.len()));
                suggestions.push(format!("合并去重跨段重复表述：{}", m.merged_cross_section_repeats.join(" / ")));
                *issue_counts.entry("cross_section_redundancy".into()).or_insert(0) += 1; risk += 1;
            }
            if let Some(sd_w) = m.section_tokens.get("subject_definitions").and_then(Value::as_u64) {
                if sd_w > ref_imgs.max(m.subject_def_ref_count).max(1) as u64 * 12 {
                    factors.push(format!("verbose_subject_definitions:{sd_w}w")); suggestions.push("subject_definitions 仅留短签与引用".into()); risk += 1;
                }
            }
            if !neg_hits.is_empty() {
                factors.push(format!("negative_constraint_leak:{}", neg_hits.len())); suggestions.push("将负面禁令词转译为正向可见画面".into());
                *issue_counts.entry("negative_constraint_leak".into()).or_insert(0) += 1; risk += 1;
            }
            if cmode == "continue_tail" && matches!(omode, "in_medias_res" | "establishing_empty") {
                factors.push(format!("opening_mode_mismatch:{cmode}+{omode}")); suggestions.push("接力镜须用 relay_tail 衔接尾帧".into());
                *issue_counts.entry("opening_mode_mismatch".into()).or_insert(0) += 1; risk += 2;
            } else if cmode == "independent" && omode == "relay_tail" {
                factors.push("opening_mode_mismatch:independent+relay_tail".into()); suggestions.push("独立镜禁止设 opening_frame_mode=relay_tail".into());
                *issue_counts.entry("opening_mode_mismatch".into()).or_insert(0) += 1; risk += 2;
            }
            for (code, msg) in check_spatial_contradictions(spatial, motions) {
                let score=super::spatial_checks::weight(&code);
                let kind=if score==0 {"spatial_review"} else {"spatial_contradiction"};
                factors.push(code); suggestions.push(msg); *issue_counts.entry(kind.into()).or_insert(0) += 1; risk += score;
            }
            let (ef, es, er) = check_physical_event_cuts(phys, &cut_state, m.prompt_explicit_cut_count);
            if er > 0 { *issue_counts.entry("physical_event_mid_cut".into()).or_insert(0) += 1; }
            factors.extend(ef); suggestions.extend(es); risk += er;
            if ref_imgs >= 5 && resolved_cuts >= 4 && dur <= 15 {
                factors.push(format!("high_concurrency_load:{ref_imgs}imgs/{resolved_cuts}cuts"));
                suggestions.push("并发偏高，优先：①去重 → ②简化接触 → ③去非必要参考 → ④再邻镜分担".into()); risk += 1;
            }
            if ref_imgs + usize::from(cmode == "continue_tail") > spec.max_images { factors.push("slot_pressure_over_model_limit".into()); risk += 2; }
            let ov = crate::drama::production_guards::assess_task_overload(blk, spec.max_images, spec.max_audios, spec.max_total_refs);
            risk += super::production_guards::overload_hint(&ov, &mut factors, &mut suggestions);
            for mf in crate::drama::production_guards::detect_multi_form_characters(blk, spec.max_images) {
                factors.push(mf["kind"].as_str().unwrap_or("same_char_multi_form").into());
                if let Some(ms) = mf["message"].as_str() { suggestions.push(ms.into()); }
                if mf["kind"].as_str() == Some("multi_form_duplicate_identity_risk") { risk += 2; } else { risk += 1; }
            }

            let level = if risk >= 3 { "overloaded" } else if risk >= 1 { "moderate" } else { "low" };
            if level == "overloaded" { overloaded_blocks.push(label.clone()); }
            let assessment = json!({
                "level": level, "whitespace_tokens": m.whitespace_tokens, "effective_units": m.effective_units, "char_count": m.char_count,
                "section_tokens": m.section_tokens, "image_ref_count": ref_imgs, "total_timecode_mentions": m.total_timecode_mentions,
                "unique_action_segments": m.unique_action_segments, "prompt_explicit_cut_count": m.prompt_explicit_cut_count, "prompt_cut_times":m.prompt_cut_times,
                "camera_cut_count": resolved_cuts, "camera_cut_points_state": cut_state.as_label(),
                "merged_repeats": m.merged_cross_section_repeats, "factors": factors, "suggestions": suggestions, "advisory_only": true,
            });
            blk["load_assessment"] = assessment.clone();
            per_block_summary.push(json!({"block_index": bidx, "label": label, "level": level, "whitespace_tokens": m.whitespace_tokens, "unique_action_segments": m.unique_action_segments, "camera_cut_count": resolved_cuts, "camera_cut_points_state": cut_state.as_label(), "factors": assessment["factors"], "suggestions": assessment["suggestions"], "split_recommended": ov["split_recommended"], "safe_split_boundaries": ov["safe_split_boundaries"], "effective_image_budget": ov["effective_image_budget"], "available_non_relay_slots": ov["available_non_relay_slots"], "overlapping_event_count": ov["overlapping_event_count"]}));
        }
    }
    json!({ "overloaded_blocks": overloaded_blocks, "issue_counts": issue_counts, "blocks": per_block_summary, "note": "结构性与表达负载风险仅供参考。" })
}

/// 精简版负载反馈（仅保留有风险的镜头与修改建议）。
pub fn build_compact_load_brief(report: &Value) -> Value {
    let flagged: Vec<Value> = report.get("blocks").and_then(Value::as_array).map(|arr| {
        arr.iter().filter(|b| b.get("factors").and_then(Value::as_array).is_some_and(|f| !f.is_empty()))
            .map(|b| json!({"block_index": b.get("block_index"), "level": b.get("level"), "split_recommended": b.get("split_recommended"), "safe_split_boundaries": b.get("safe_split_boundaries"), "effective_image_budget": b.get("effective_image_budget"), "available_non_relay_slots": b.get("available_non_relay_slots"), "overlapping_event_count": b.get("overlapping_event_count"), "factors": b.get("factors"), "suggestions": b.get("suggestions")})).collect()
    }).unwrap_or_default();
    json!({ "flagged_blocks": flagged })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;

    #[test]
    fn test_confirmed_empty_cut_points_never_falls_back_to_action_boundaries() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut ep = json!({ "video_15s_blocks": [{
            "block_index": 1, "duration_sec": 14, "referenced_assets": ["@drama{char-001:A}"],
            "camera_cut_points": [],
            "physical_events": [{"event_id": "ev_08", "start_sec": 1.5, "end_sec": 6.0, "camera_cut_policy": "avoid_during_action"}],
            "prompt": "subject_definitions: <Subject 1> (coat) is @drama{char-001:A}.\ndetailed_description: 9:16, 14s, one take. From 1.5-6s action one. From 7-10.5s action two."
        }]});
        analyze_episode_prompt_load(&mut ep, spec);
        let la = &ep["video_15s_blocks"][0]["load_assessment"];
        assert_eq!(la["camera_cut_points_state"], "confirmed_zero");
        assert_eq!(la["camera_cut_count"], 0);
        assert_eq!(la["unique_action_segments"], 2);
        assert_eq!(la["level"], "low");
    }

    #[test]
    fn test_per_participant_spatial_and_disconnected_node_verbs() {
        let spatial = json!([
            {"actor": "甲", "target": "乙", "relative_position": "behind", "actor_node": "P1", "target_node": "P2", "trajectory": "视线相对", "contact_possible": true}
        ]);
        // 无关角色丙的折返动作不得抵消甲与乙的矛盾
        let motions = json!([
            {"subject": "甲", "direction": "甲 charges past 乙", "follow_through": ""},
            {"subject": "丙", "direction": "turn around and catch up", "follow_through": ""}
        ]);
        let hits = check_spatial_contradictions(spatial.as_array().unwrap(), motions.as_array().unwrap());
        assert!(hits.iter().any(|(c, _)| c.starts_with("spatial_node_disconnected")));
        assert!(hits.iter().any(|(c, _)| c.starts_with("spatial_behind_overtake_conflict")));
    }

    #[test]
    fn test_explicit_cut_inside_event_flags_mid_cut_and_unknown_stays_low_conf() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut ep = json!({ "video_15s_blocks": [
            {"block_index": 1, "duration_sec": 10, "referenced_assets": ["@drama{char-001:A}"], "camera_cut_points": [7.0],
             "physical_events": [{"event_id": "fall", "start_sec": 5.0, "end_sec": 9.0, "camera_cut_policy": "avoid_during_action"}],
             "prompt": "subject_definitions: <Subject 1> (coat) is @drama{char-001:A}.\ndetailed_description: 5-9s fall."},
            {"block_index": 2, "duration_sec": 10, "referenced_assets": ["@drama{char-001:A}"],
             "physical_events": [{"event_id": "ev_u", "start_sec": 5.0, "end_sec": 9.0, "camera_cut_policy": "avoid_during_action"}],
             "prompt": "subject_definitions: <Subject 1> (coat) is @drama{char-001:A}.\ndetailed_description: 0-5s prep. 5-9s action."}
        ]});
        analyze_episode_prompt_load(&mut ep, spec);
        assert!(ep["video_15s_blocks"][0]["load_assessment"]["factors"].to_string().contains("physical_event_mid_cut:fall@7.0s"));
        assert_eq!(ep["video_15s_blocks"][1]["load_assessment"]["camera_cut_points_state"], "unknown");
        assert_eq!(ep["video_15s_blocks"][1]["load_assessment"]["level"], "low");
    }
}
