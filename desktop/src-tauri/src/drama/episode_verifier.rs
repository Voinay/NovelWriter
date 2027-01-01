//! Pass-4 确定性资产引用同步与出厂前程序结构校验器（零 LLM Token）。
//! 严格区分三层状态：
//! 1. LLM 自报修改说明（`qa_audit_report.llm_self_notes`）；
//! 2. 程序确定性结构校验（`structural_verification`：正文 `@drama` 与 `referenced_assets` 100% 同步、
//!    资产存在性、锁定图/音色文件实查、含接力预留槽位在内的模型上限检查）；
//! 3. 真实视频渲染后验收（未渲染前固定标为 `storyboard_compiled_not_rendered`）。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use crate::drama::video_prompt_adapter::VideoModelSpec;

fn collect_known_asset_ids(styled_assets: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    for key in ["character_sheets", "scene_sheets", "prop_sheets"] {
        for item in styled_assets.get(key).and_then(Value::as_array).into_iter().flatten() {
            if let Some(aid) = item.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                ids.insert(aid.to_string());
                for (vi, v) in item.get("outfit_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
                    let vid = v.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty())
                        .map(String::from).unwrap_or_else(|| format!("{aid}__outfit-{:02}", vi + 1));
                    ids.insert(vid);
                }
                for (vi, v) in item.get("state_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
                    let vid = v.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty())
                        .map(String::from).unwrap_or_else(|| format!("{aid}__state-{:02}", vi + 1));
                    ids.insert(vid);
                }
            }
        }
    }
    ids
}

fn has_locked_image_on_disk(drama_dir: &Path, asset_id: &str) -> bool {
    let ri = drama_dir.join("reference_images");
    [ri.join(format!("{asset_id}.png")), ri.join(format!("{asset_id}.jpg")), ri.join(format!("{asset_id}.jpeg")), ri.join(format!("{asset_id}.webp")), drama_dir.join("renders/locked").join(format!("{asset_id}.png")), drama_dir.join("assets").join(format!("{asset_id}.png"))]
        .iter().any(|p| p.is_file())
}

/// 拆分素材身份与种类。导演预算和最终校验共用同一解析器。
pub(super) fn parse_token_id_and_kind(tok: &str) -> Option<(bool, String)> {
    let inner = tok.strip_prefix("@drama{")?.strip_suffix('}')?;
    let head = inner.split(':').next()?.trim();
    if head.is_empty() { return None; }
    if let Some((cid, _)) = head.split_once("#voice/") {
        Some((true, cid.trim().to_string()))
    } else {
        Some((false, head.split('#').next().unwrap_or(head).trim().to_string()))
    }
}
fn sync_one_unit_refs(unit: &mut Value, drama_re: &Regex) -> usize {
    let (added, _removed) = crate::drama::plan_remap::prune_and_sync_unit_refs(unit, drama_re);
    added
}

/// 扫描整集主镜与全部子镜正文 `@drama` 引用，确定性同步 `referenced_assets` 并产出程序结构校验报告。
pub fn sync_and_verify_episode_refs(
    ep: &mut Value,
    proj_dir: &Path,
    styled_assets: &Value,
    voice_cast: &Value,
    spec: VideoModelSpec,
) -> Value {
    let drama_re = Regex::new(r"@drama\{[^}]+\}").unwrap();
    let drama_dir = proj_dir.join("drama");
    let known_ids = collect_known_asset_ids(styled_assets);
    let roster = super::voice_requirements::VoiceRoster::new(styled_assets, voice_cast);

    let mut refs_synced_count = 0usize;
    let mut unknown_assets: HashSet<String> = HashSet::new();
    let mut missing_locked_images: HashSet<String> = HashSet::new();
    let mut missing_voice_files: HashSet<String> = HashSet::new();
    let mut slot_limit_violations: Vec<String> = Vec::new();
    let mut relay_key_errors: Vec<String> = Vec::new();
    let mut uncompiled_subshot_blocks: Vec<String> = Vec::new();

    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for (bi, blk) in blks.iter_mut().enumerate() {
            let b_label = format!("S{:02}", bi + 1);
            crate::drama::trim_policy::recheck(blk);
            refs_synced_count += sync_one_unit_refs(blk, &drama_re);
            if let Some(bad) = blk["invalid_reference_tokens"].as_array() {
                for tok in bad {unknown_assets.insert(format!("{b_label}: 非法素材引用 {tok}"));}
            }
            if let Some(p)=blk["prompt"].as_str().filter(|s| !s.trim().is_empty()).map(String::from) {
                if !blk["prompt_variants"].is_object(){blk["prompt_variants"]=json!({});}
                blk["prompt_variants"][spec.id]=json!(p);
            }
            let mode = blk.get("production_mode").and_then(Value::as_str).unwrap_or("single_15s").to_string();

            let mut check_refs = |label: &str, unit: &Value, reserve_relay: bool| {
                let refs = unit["referenced_assets"].as_array().map(Vec::as_slice).unwrap_or_default();
                let mut voices = roster.required(unit);
                let mut img_n = 0usize;
                for tok in refs.iter().filter_map(Value::as_str) {
                    if let Some((is_aud, aid)) = parse_token_id_and_kind(tok) {
                        if is_aud {
                            voices.insert(aid);
                        } else {
                            img_n += 1;
                            if !known_ids.contains(&aid) {
                                unknown_assets.insert(format!("{label}:{aid}"));
                            }
                            if !has_locked_image_on_disk(&drama_dir, &aid) {
                                missing_locked_images.insert(aid);
                            }
                        }
                    }
                }
                let aud_n = voices.len();
                for id in voices {
                    if !super::voice_requirements::available(&drama_dir, &id, voice_cast) {
                        missing_voice_files.insert(id);
                    }
                }
                let eff_imgs = img_n + usize::from(reserve_relay);
                if eff_imgs > spec.max_images {
                    slot_limit_violations.push(format!("{label}: 视觉参考({img_n})+接力预留({}) > 上限({})", usize::from(reserve_relay), spec.max_images));
                }
                if aud_n > spec.max_audios {
                    slot_limit_violations.push(format!("{label}: 音色参考({aud_n}) > 上限({})", spec.max_audios));
                }
                if eff_imgs + aud_n > spec.max_total_refs {
                    slot_limit_violations.push(format!("{label}: 总参考({}) > 上限({})", eff_imgs + aud_n, spec.max_total_refs));
                }
            };

            let cm = blk.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
            let om = blk.get("opening_frame_mode").and_then(Value::as_str).unwrap_or("");
            check_refs(&b_label, blk, cm == "continue_tail");
            if cm == "independent" && om == "relay_tail" {
                relay_key_errors.push(format!("{b_label}: independent 镜头禁止设 opening_frame_mode=relay_tail"));
            } else if cm == "continue_tail" {
                let rkey = blk.get("relay_from_block_key").and_then(Value::as_str).unwrap_or("").trim();
                let ok_ref = rkey.rsplit('-').next().and_then(|s| s.parse::<usize>().ok()).is_some_and(|n| n >= 1 && n <= bi);
                if rkey.is_empty() || !ok_ref { relay_key_errors.push(format!("{b_label}: continue_tail 的 relay_from_block_key 无效 ({rkey})")); }
            }
            if blk.get("prompt").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                uncompiled_subshot_blocks.push(b_label.clone());
            }

            if matches!(mode.as_str(), "relay_action" | "hybrid_cutaway") {
                let subs_len = blk.get("subshots").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                if subs_len == 0 {
                    uncompiled_subshot_blocks.push(b_label.clone());
                }
            }
            if let Some(subs) = blk.get_mut("subshots").and_then(Value::as_array_mut) {
                for (si, sub) in subs.iter_mut().enumerate() {
                    let sid = sub.get("subshot_id").and_then(Value::as_str).unwrap_or("").to_string();
                    let s_label = if sid.is_empty() { format!("{b_label}/s-{}", si + 1) } else { format!("{b_label}/{sid}") };
                    refs_synced_count += sync_one_unit_refs(sub, &drama_re);
                    let rmode = sub.get("relay_mode").and_then(Value::as_str).unwrap_or("initial");
                    check_refs(&s_label, sub, rmode == "continue_tail");
                }
            }
        }
    }

    slot_limit_violations.extend(relay_key_errors);
    let mut unk_v: Vec<String> = unknown_assets.into_iter().collect(); unk_v.sort();
    let mut miss_img_v: Vec<String> = missing_locked_images.into_iter().collect(); miss_img_v.sort();
    let mut miss_aud_v: Vec<String> = missing_voice_files.into_iter().collect(); miss_aud_v.sort();
    let passed = unk_v.is_empty() && slot_limit_violations.is_empty() && uncompiled_subshot_blocks.is_empty();

    let fidelity = crate::drama::plot_fidelity::verify_plot_fidelity(ep, styled_assets);
    if let Some(issues) = fidelity.get("issues").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        let mut qa: Vec<Value> = ep.get("qa_warnings").and_then(Value::as_array).cloned().unwrap_or_default();
        for iss in issues {
            let (bi, en, eid) = (iss["block_index"].as_u64().unwrap_or(0), iss["missing_entity_name"].as_str().unwrap_or(""), iss["missing_entity_id"].as_str().unwrap_or(""));
            let msg = if iss["kind"].as_str() == Some("offscreen_exemption_rejected") {
                format!("S{bi:02} 剧情保真告警（画外豁免被拒：{}）：「{en}」({eid}) 仍须出镜或补齐因果", iss["rejection_reason"].as_str().unwrap_or("涉及关键险情/动作"))
            } else {
                format!("S{bi:02} 剧情保真告警：must_keep_beats/beat_summary 提及「{en}」({eid})，但本镜及邻镜(±1)最终 prompt/引用均未出现")
            };
            if !qa.iter().any(|v| v.as_str() == Some(msg.as_str())) {
                qa.push(json!(msg));
            }
        }
        ep["qa_warnings"] = json!(qa);
    }
    let dup_scene_states = crate::drama::scene_state_guard::detect_duplicate_scene_state_images(ep, &drama_dir);
    let missing_states = super::reference_review::missing_states(ep, &drama_dir);
    let temp_scene_conflicts = crate::drama::scene_state_guard::detect_scene_state_temporal_conflicts(ep, styled_assets);
    let mut gear_issues: Vec<Value> = Vec::new();
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for blk in blks.iter_mut() { gear_issues.extend(crate::drama::asset_gear_policy::resolve_and_validate_block_gear(blk, styled_assets)); }
    }
    let h3_subject_issues = crate::drama::h3_subject_guard::verify_and_safely_bind_h3_subjects(ep, spec);
    let mut gaps = crate::drama::continuity::audit(ep);
    gaps.extend(crate::drama::asset_identity::legacy_conflicts(ep, styled_assets));
    let prod_guards = crate::drama::production_guards::audit_episode_production_guards(ep, spec, styled_assets, voice_cast);
    let load_summary = crate::drama::prompt_load_guard::analyze_episode_prompt_load(ep, spec);
    let mut qa: Vec<Value> = ep.get("qa_warnings").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut push_warn = |msg: String| { if !qa.iter().any(|v| v.as_str() == Some(msg.as_str())) { qa.push(json!(msg)); } };
    for msg in super::screenplay::v2_guard::visibility::review(ep) { push_warn(msg); }
    for msg in super::screenplay::scenes::unbound(ep) { push_warn(msg); }
    for gap in &gaps { push_warn(gap["message"].as_str().unwrap_or_default().to_string()); }
    for c in &dup_scene_states {
        let ids = c["asset_ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" == ")).unwrap_or_default();
        push_warn(format!("场景物理状态撞图阻断：不同状态资产文件内容完全一致 ({ids})，请为变化后状态生成独立差异图"));
    }
    for c in &missing_states { if let Some(m) = c["message"].as_str() { push_warn(m.to_string()); } }
    for c in &temp_scene_conflicts { if let Some(m) = c["message"].as_str() { push_warn(format!("场景时序状态冲突：{m}")); } }
    for g in &gear_issues { if let Some(m) = g["message"].as_str() { push_warn(format!("装备状态一致性告警：{m}")); } }
    for h in &h3_subject_issues { if let Some(m) = h["message"].as_str() { push_warn(format!("H3 主体绑定告警：{m}")); } }
    for mf in prod_guards["multi_form_issues"].as_array().into_iter().flatten() { if let Some(m) = mf["message"].as_str() { push_warn(format!("角色多形态告警：{m}")); } }
    if let Some(ov) = load_summary["overloaded_blocks"].as_array().filter(|a| !a.is_empty()) {
        push_warn(format!("提示词结构负载参考提醒：{} 被评估为 overloaded（仅供参考）", ov.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("、")));
    }
    let mut production_gaps=super::screenplay::scenes::gaps(ep);
    let over = super::video_prompt_adapter::length_gaps(ep,spec);
    let within_budget = over.is_empty(); production_gaps.extend(over);
    for message in super::screenplay::review::warnings(ep, &production_gaps) {
        push_warn(message);
    }
    ep["qa_warnings"] = json!(qa);
    let fidelity_ok = fidelity["passed"].as_bool().unwrap_or(true);
    let unknown_ver = super::screenplay::unknown_version_error(&ep["director_version"]);
    let is_locked_ver = super::screenplay::is_supported_version(&ep["director_version"]);
    let scene_ready = !is_locked_ver || temp_scene_conflicts.is_empty();
    let subj_ready = !h3_subject_issues.iter().any(|v| matches!(v["kind"].as_str(), Some("unbound_subject" | "h3_bare_subject_tag" | "h3_missing_subject_definition")));
    let technical_render_ready = unknown_ver.is_none() && scene_ready && production_gaps.is_empty() && passed && !gaps.iter().any(|g|g["kind"]=="unsafe_event_trim") && miss_img_v.is_empty() && miss_aud_v.is_empty() && dup_scene_states.is_empty() && subj_ready;
    let high_mf_ok = prod_guards["high_risk_multi_form_count"].as_u64().unwrap_or(0) == 0;
    let director_issues = super::screenplay::native::conflicts(ep);
    let quality_ok = super::screenplay::boundaries::meets_duration(ep) && unknown_ver.is_none() && within_budget && director_issues.is_empty() && gaps.is_empty() && fidelity_ok && temp_scene_conflicts.is_empty() && gear_issues.is_empty() && h3_subject_issues.is_empty() && high_mf_ok;
    let quality_gate_status = if quality_ok { "passed" } else { "needs_review" };
    ep["technical_render_ready"] = json!(technical_render_ready); ep["quality_gate_status"] = json!(quality_gate_status);
    let report = json!({
        "production_gaps":production_gaps,
        "director_issues": director_issues, "continuity_issues": gaps, "stage_status": "storyboard_compiled_not_rendered", "technical_render_ready": technical_render_ready,
        "preflight_notes":ep["qa_warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s|["拍前核图 · ","拍前对时 · ","拍前核文 · ","拍前核位 · "].iter().any(|prefix|s.starts_with(prefix))).collect::<Vec<_>>(),
        "quality_gate_status": quality_gate_status, "programmatic_passed": technical_render_ready && quality_ok,
        "refs_synced_count": refs_synced_count, "unknown_assets": unk_v, "missing_locked_images": miss_img_v,
        "missing_voice_files": miss_aud_v, "slot_limit_violations": slot_limit_violations,
        "uncompiled_subshot_blocks": uncompiled_subshot_blocks, "plot_fidelity_passed": fidelity_ok,
        "plot_fidelity_issues": fidelity.get("issues").cloned().unwrap_or_else(|| json!([])),
        "missing_planned_scene_states": missing_states,
        "duplicate_scene_state_images": dup_scene_states, "scene_state_temporal_conflicts": temp_scene_conflicts,
        "gear_consistency_issues": gear_issues, "h3_subject_binding_issues": h3_subject_issues,
        "multi_form_character_issues": prod_guards["multi_form_issues"], "overload_warnings": prod_guards["overload_blocks"],
        "optional_ambient_voices": prod_guards["optional_ambient_voices"], "load_summary": load_summary,
    });
    ep["structural_verification"] = report.clone();
    report
}

/// 按各镜头动态 `target_duration_sec` 与 `generation_duration_sec` 写入统一 `row_id`、`duration_sec`、`time_range` 并返回总目标时长。
pub fn assign_dynamic_clip_timings(ep: &mut Value, ep_num: u32, min_sec: u32, max_sec: u32) -> f64 {
    let mut acc = 0.0f64;
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for (idx, blk) in blks.iter_mut().enumerate() {
            let tgt = blk.get("target_duration_sec").and_then(Value::as_f64)
                .or_else(|| blk.get("duration_sec").and_then(Value::as_f64))
                .unwrap_or(6.0).clamp(1.5, max_sec as f64);
            let gen = blk.get("generation_duration_sec").and_then(Value::as_u64)
                .unwrap_or_default().max(tgt.ceil() as u64).clamp(min_sec as u64, max_sec as u64) as u32;
            crate::drama::trim_policy::set_trim(blk,tgt,gen as f64);
            blk["block_index"] = json!(idx + 1);
            blk["row_id"] = json!(format!("shot-ep{ep_num:02}-{:02}", idx + 1));
            blk["target_duration_sec"] = json!((tgt * 1000.0).round() / 1000.0);
            blk["generation_duration_sec"] = json!(gen);
            blk["duration_sec"] = json!(gen);
            let kept=super::screenplay::boundaries::task_ms(blk) as f64 / 1000.;
            blk["time_range"] = json!(format!("{acc:.1}-{:.1}s", acc + kept));
            blk["production_mode"] = json!("dynamic_clip");
            acc += kept;
        }
    }
    acc
}

/// 根据 Pass-2B / Pass-3 与确定性校验结果判定最终 `compile_status`，非 `completed` 时保存草稿并阻断覆盖旧稳定版。
pub fn finalize_episode_compile_status(
    ep: &mut Value,
    proj_dir: &Path,
    ep_num: u32,
    subshots_partial: bool,
    audit_pending: bool,
    compile_errors: &[String],
    sv: &Value,
) -> crate::response::AppResult<()> {
    let missing_subs = sv
        .get("uncompiled_subshot_blocks")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let status = if subshots_partial || missing_subs {
        "partial"
    } else if audit_pending {
        "audit_pending"
    } else {
        "completed"
    };
    ep["compile_status"] = json!(status);
    ep["compile_errors"] = json!(compile_errors);
    if status != "completed" {
        let draft_path = proj_dir.join("drama").join(format!("ep{ep_num:03}_{status}_draft.json"));
        let save_note = match crate::novel::storage::atomic_write_json(&draft_path, ep) {
            Ok(()) => format!("已保存草稿至 {} 供断点恢复，未覆盖原有稳定版本", draft_path.display()),
            Err(e) => format!("草稿写盘失败（{}），未保存草稿，已保留原有稳定版本", e.message),
        };
        return Err(crate::response::AppError::llm(format!(
            "EP{ep_num:03} 编译状态为 {status}（{save_note}）：{}",
            compile_errors.join("；")
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;

    #[test]
    fn test_sync_refs_and_reserved_relay_slot_limit() {
        let tmp = std::env::temp_dir().join(format!("nw_ev_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(tmp.join("drama"));
        let styled = json!({
            "character_sheets": [{"asset_id": "char-001", "name": "甲"}, {"asset_id": "char-002", "name": "乙"}],
            "scene_sheets": [{"asset_id": "scene-001", "name": "桥"}],
            "prop_sheets": [{"asset_id": "prop-003", "name": "罗盘"}]
        });
        let vc = json!({"characters": []});
        let mut ep = json!({
            "video_15s_blocks": [{
                "block_index": 1, "production_mode": "hybrid_cutaway",
                "referenced_assets": ["@drama{char-001:甲}"],
                "prompt": "@drama{char-001:甲}在@drama{scene-001:桥}",
                "subshots": [{
                    "subshot_id": "s-2", "relay_mode": "continue_tail",
                    "referenced_assets": ["@drama{char-001:甲}"],
                    "prompt": "<Subject 1> @drama{char-001:甲}; <Subject 2> @drama{char-002:乙}; <Subject 3> @drama{prop-003:罗盘}"
                }]
            }]
        });
        let report = sync_and_verify_episode_refs(&mut ep, &tmp, &styled, &vc, resolve_video_model_spec("minimax_h3"));
        assert_eq!(report["stage_status"], "storyboard_compiled_not_rendered");
        assert_eq!(report["programmatic_passed"], false);
        assert_eq!(report["technical_render_ready"], false);
        assert!(!report["missing_locked_images"].as_array().unwrap().is_empty() && report["refs_synced_count"].as_u64().unwrap() >= 3);
        let sub_refs = ep["video_15s_blocks"][0]["subshots"][0]["referenced_assets"].as_array().unwrap();
        assert!(sub_refs.iter().any(|v| v == "@drama{char-002:乙}") && sub_refs.iter().any(|v| v == "@drama{prop-003:罗盘}"));
        let err = finalize_episode_compile_status(&mut ep, &tmp, 1, true, false, &["Batch 1 timeout".into()], &report);
        assert!(err.is_err() && ep["compile_status"] == "partial" && tmp.join("drama").join("ep001_partial_draft.json").is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
