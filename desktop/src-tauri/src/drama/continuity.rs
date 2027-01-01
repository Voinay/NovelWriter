//! 分镜拆分契约。保留原始叙事依据，无法归属的动作或装备交给质量复核，不猜测分配。
use serde_json::{json, Value};

/// 给已有模型阶段的共同约束，必须与落盘和 RenderLab 使用的字段一致。
pub const PROMPT_RULES: &str = "每个动作明确发起者、受力/接触对象、空间路径、结果与下一拍的关系。结合 planned_scene_ids 和入场状态选择场景，已完成事件及离场物跨镜持续有效，勿用旧参考复原。仅为有有效 @drama 图片的资产定义 <Subject N>，每个编号唯一且只绑定一图。临时物件、路人用稳定自然语言名称，保留关键动作；角色附属配件写入 weapons_props，需独立跨镜追踪的道具缺图须报告。referenced_assets 只用 @drama 胶囊。trim_hint 为 keep_head 时，须在 target_duration_sec 内完成动作，剩余生成时间只保持尾姿；keep_tail 则先延持起姿。不得裁掉对白或连续动作。";

/// 使用 1 基索引将蓝图原文分配到子任务，避免在摘要时重写行为主体。
pub fn project_source(blk: &mut Value, bp: &Value, split: bool) {
    for key in ["entry_state", "exit_state"] {
        if blk.get(key).is_some_and(|v| !v.is_object() && !v.is_null()) {
            blk[format!("{key}_note")] = blk[key].clone();
            blk[key] = Value::Null;
        }
        if !split
            && blk
                .get(key)
                .and_then(Value::as_object)
                .is_none_or(|o| o.is_empty())
            && bp[key].is_object()
        {
            blk[key] = bp[key].clone();
        }
    }
    let scenes: Vec<_> = items(bp, "expected_asset_ids")
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| id.starts_with("scene-"))
        .collect();
    if !scenes.is_empty() {
        blk["planned_scene_ids"] = json!(scenes);
    }
    if !split {
        return;
    }
    super::split_actions::project_source(blk,bp);
    for (field, indices) in [
        ("must_keep_beats", "source_beat_indices"),
        ("gear_states", "source_gear_indices"),
    ] {
        let Some(ids) = blk[indices].as_array() else {
            continue;
        };
        let Some(parent) = bp[field].as_array() else {
            continue;
        };
        let mut local = blk[field].as_array().cloned().unwrap_or_default();
        for id in ids
            .iter()
            .filter_map(Value::as_u64)
            .filter_map(|n| n.checked_sub(1))
        {
            if let Some(item) = parent.get(id as usize) {
                let present = local.iter().any(|v| {
                    v == item
                        || (field == "gear_states"
                            && item["prop_id"].is_string()
                            && v["prop_id"] == item["prop_id"] && v["instance_id"] == item["instance_id"])
                });
                if !present {
                    local.push(item.clone());
                }
            }
        }
        blk[field] = json!(local);
    }
}

fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// 质量报告检查源材料覆盖，不把模型自报的拆分成功当作剧情完整的证据。
pub fn audit(ep: &Value) -> Vec<Value> {
    let plan = &ep["director_cinematography_plan"];
    let blocks = items(ep, "video_15s_blocks");
    let mut issues: Vec<Value> = items(&ep["qa_audit_report"], "source_conflicts")
        .iter()
        .filter(|item| item["kind"] == "source_action_conflict")
        .cloned()
        .collect();
    let plans = items(plan, "block_blueprints");
    for b in blocks {
        if b["continuity_mode"] == "independent" && b["narrative_time"] != "flashback" {
            for sid in items(b, "planned_scene_ids")
                .iter()
                .filter_map(Value::as_str)
            {
                if let Some((base, _)) = sid.split_once("__state-") {
                    let neutral = format!("@drama{{{base}:");
                    let short = format!("@drama{{{base}}}");
                    if items(b, "referenced_assets")
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|r| r.starts_with(&neutral) || r == short)
                    {
                        issues.push(json!({"kind":"scene_state_fallback","block_key":b["row_id"],
                                "message":format!("{} 独立任务从 {sid} 回退母场景，需确认历史状态",b["row_id"])}));
                    }
                }
            }
        }

        if !items(b, "invalid_reference_tokens").is_empty() {
            issues.push(
                json!({"kind":"invalid_reference_token","block_key":b["row_id"],
            "message":format!("{} 存在未解析的素材引用，请核对素材身份",b["row_id"])}),
            );
        }
        if crate::drama::trim_policy::unsafe_trim(b) {
            issues.push(json!({"kind":"unsafe_event_trim","block_key":b["row_id"],"message":format!("{} 裁剪窗口无法保留受保护动作",b["row_id"])}));
        }
        for field in ["entry_state", "exit_state"] {
            if (b.get(field).is_some() || !plans.is_empty())
                && !crate::drama::storyboard_state::valid(&b[field])
            {
                issues.push(
                    json!({"kind":"invalid_storyboard_state","block_key":b["row_id"],"field":field,
                    "message":format!("{} 缺少有效 {field}",b["row_id"])}),
                );
            }
        }
    }
    if !plans.is_empty() {
        for b in blocks {
            if !plans
                .iter()
                .any(|p| p["block_index"] == b["source_blueprint_index"])
            {
                issues.push(json!({"kind":"missing_source","block_key":b["row_id"],"message":format!("{} 无有效来源蓝图",b["row_id"])}));
            }
        }
    }
    for bp in plans {
        let src = &bp["block_index"];
        let children: Vec<_> = blocks
            .iter()
            .filter(|b| &b["source_blueprint_index"] == src)
            .collect();
        let mut report = |why: String| {
            issues.push(json!({"source_blueprint_index":src,"kind":"continuity_gap","message":format!("蓝图 {src}：{why}")}))
        };
        if children.is_empty() {
            report("没有对应生成任务".into());
            continue;
        }
        if children.len() > 1 {
            super::split_actions::coverage(bp, &children, &mut report);
            for field in ["physical_events", "motion_designs", "spatial_interactions"] {
                if !items(bp, field).is_empty()
                    && children.iter().all(|c| items(c, field).is_empty())
                {
                    report(format!("所有子任务缺少 {field}"));
                }
            }
        }
        if children.len() < 2 {
            continue;
        }
        for ev in items(bp, "physical_events")
            .iter()
            .filter(|ev| ev["camera_cut_policy"] == "avoid_during_action")
        {
            if let Some(id) = ev["event_id"].as_str() {
                let count = children
                    .iter()
                    .flat_map(|c| items(c, "physical_events"))
                    .filter(|v| {
                        v["event_id"] == id && v["camera_cut_policy"] == "avoid_during_action"
                    })
                    .count();
                if count != 1 {
                    report(format!("受保护事件 {id} 归属 {count} 次"));
                }
            }
        }
        let lost: Vec<_> = items(bp, "must_keep_beats")
            .iter()
            .filter(|beat| {
                children
                    .iter()
                    .filter(|c| items(c, "must_keep_beats").contains(beat))
                    .count()
                    != 1
            })
            .collect();
        let gears: Vec<_> = children.iter().flat_map(|c| items(c, "gear_states")).collect();
        let missing: Vec<_> = items(bp, "gear_states").iter().filter_map(|g| {
            let id = g["prop_id"].as_str().filter(|id| !id.is_empty())?;
            let instance = g["instance_id"].as_str();
            let found = gears.iter().any(|v| v["prop_id"] == id
                && instance.is_none_or(|key| v["instance_id"] == key));
            (!found).then(|| instance.map_or_else(|| id.to_owned(), |key| format!("{id}#{key}")))
        }).collect();
        let mut boundary = 0.0;
        for child in &children[..children.len() - 1] {
            boundary += child["target_duration_sec"].as_f64().unwrap_or_default();
            if items(bp, "physical_events").iter().any(|ev| {
                ev["camera_cut_policy"] == "avoid_during_action"
                    && ev["start_sec"].as_f64().is_some_and(|t| t < boundary)
                    && ev["end_sec"].as_f64().is_some_and(|t| t > boundary)
            }) {
                report(format!("任务边界 {boundary}s 切断连续动作"));
            }
        }
        if !lost.is_empty() || !missing.is_empty() {
            let keys: Vec<_> = children.iter().map(|c| &c["row_id"]).collect();
            issues.push(json!({"kind":"split_coverage_gap","source_blueprint_index":src,
                "block_keys":keys,"beats":lost,"props":missing,
                "message":format!("蓝图 {src} 拆分后关键拍归属异常 {} 项，装备缺失 {} 项",lost.len(),missing.len())}));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::{
        director_plan::lint_and_enrich_episode_blocks,
        episode_verifier::assign_dynamic_clip_timings,
    };

    #[test]
    fn split_preserves_ownership_and_repeated_lint_keeps_timing() {
        let plan = json!({"block_blueprints":[
            {"block_index":1,"must_keep_beats":["放下工具","转身"],"gear_states":[{"prop_id":"prop-017","holder":"甲"}],
             "physical_events":[{"start_sec":0.0,"end_sec":5.0,"camera_cut_policy":"avoid_during_action"}]},
            {"block_index":2,"entry_state":{"characters":["乙"]},"exit_state":{"characters":["甲"]},"relay_from_block_index":1}
        ]});
        let mut ep = json!({"episode_num":1,"bgm_cue_sheet":{"cues":[
            {"block_keys":["shot-ep01-01"],"time_range":"00:00-00:08"},
            {"block_keys":["shot-ep01-02"],"time_range":"00:08-00:14"}]},
            "video_15s_blocks":[
            {"source_blueprint_index":1,"target_duration_sec":5.5,"physical_events":[{"start_sec":0.0,"end_sec":5.0}],"source_beat_indices":[1],"source_gear_indices":[1],"entry_state":{"characters":["甲"]},"exit_state":{"completed_events":["放下工具"]}},
            {"source_blueprint_index":1,"target_duration_sec":2.5,"source_beat_indices":[2],"source_gear_indices":[],"entry_state":{"completed_events":["放下工具"]},"exit_state":{"characters":["甲"]}},
            {"source_blueprint_index":2,"target_duration_sec":6,"entry_state":"旧格式","continuity_mode":"continue_tail"}]});
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        assert_eq!(assign_dynamic_clip_timings(&mut ep, 1, 4, 15), 14.);
        let cues = ep["bgm_cue_sheet"].clone();
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        assert_eq!(ep["bgm_cue_sheet"], cues);
        assert_eq!(cues["cues"][1]["block_id"], "S03");
        let b = &ep["video_15s_blocks"];
        assert_eq!(b[1]["trim_hint"]["policy"], "keep_head");
        assert_eq!(b[1]["generation_duration_sec"], 4);
        assert_eq!(b[2]["entry_state"]["characters"][0], "乙");
        assert_eq!(b[2]["relay_from_block_key"], "shot-ep01-02");
        assert_eq!(b[0]["gear_states"][0]["prop_id"], "prop-017");
        assert_eq!(b[1]["must_keep_beats"], json!(["转身"]));
        assert!(audit(&ep).is_empty(), "{:?}", audit(&ep));
        ep["video_15s_blocks"][0]["gear_states"] = json!([]);
        ep["video_15s_blocks"][1]["must_keep_beats"] = json!([]);
        ep["video_15s_blocks"][0]["target_duration_sec"] = json!(4);
        let gaps = audit(&ep);
        assert_eq!(gaps.len(), 2);
        assert!(gaps[0]["message"]
            .as_str()
            .unwrap()
            .contains("切断连续动作"));
        assert_eq!(gaps[1]["kind"], "split_coverage_gap");
        assert_eq!(gaps[1]["beats"], json!(["转身"]));
        assert_eq!(gaps[1]["props"], json!(["prop-017"]));
    }

    #[test]
    fn independent_scene_check_exempts_flashbacks() {
        let mut ep = json!({"director_cinematography_plan":{"block_blueprints":[{"block_index":1}]},
            "video_15s_blocks":[{"row_id":"a","source_blueprint_index":1,"continuity_mode":"independent",
            "planned_scene_ids":["scene-001__state-02"],"referenced_assets":["@drama{scene-001}"],
            "entry_state":{"characters":[]},"exit_state":{"characters":[]}}]});
        assert_eq!(audit(&ep).len(), 1);
        ep["video_15s_blocks"][0]["narrative_time"] = json!("flashback");
        assert!(audit(&ep).is_empty());
    }

    #[test]
    fn unlabeled_image_is_valid_but_voice_is_not_an_image() {
        use crate::drama::{
            h3_subject_guard::verify_and_safely_bind_h3_subjects,
            video_prompt_adapter::resolve_video_model_spec,
        };
        for (token, expected) in [("char-003", 0), ("char-003#voice/base", 1)] {
            let mut ep = json!({"video_15s_blocks":[{"prompt":format!("subject_definitions: <Subject 1> is @drama{{{token}}}; <Subject 2> is @drama{{scene-001}}.\ndetailed_description: <Subject 1> waves.")}]});
            let issues =
                verify_and_safely_bind_h3_subjects(&mut ep, resolve_video_model_spec("minimax_h3"));
            assert_eq!(issues.len(), expected, "{issues:?}");
        }
    }

    #[test]
    fn preserve_dialogue_and_events() {
        for mut blk in [
            json!({"dialogue_lines":[{"line":"等一下"}]}),
            json!({"physical_events":[{"end_sec":3.0}]}),
        ] {
            crate::drama::trim_policy::set_trim(&mut blk, 2., 4.);
            assert!(blk.get("trim_hint").is_none());
        }
    }

    #[test]
    fn reject_unbound_subjects_without_erasing_action() {
        let mut ep = json!({"video_15s_blocks":[{"prompt":"subject_definitions: <Subject 1> is the distant passerby.\ndetailed_description: <Subject 1> catches a ball."}]});
        let orig = ep.clone();
        let issues = crate::drama::h3_subject_guard::verify_and_safely_bind_h3_subjects(
            &mut ep,
            crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3"),
        );
        assert_eq!(issues[0]["kind"], "unbound_subject");
        assert_eq!(ep, orig);
    }
}
