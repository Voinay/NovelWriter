//! 叙事裁剪在分镜生成前建议一次，在终审后按最终动作重新校验。
//! 只撤销程序生成的建议。显式但不安全的裁剪必须阻断，不能暗改剪辑意图。
use serde_json::{json, Value};

fn has_dialogue(block: &Value) -> bool {
    block["dialogue_lines"]
        .as_array()
        .is_some_and(|lines| !lines.is_empty())
}

fn fits(event: &Value, start: f64, end: f64) -> bool {
    match (event["start_sec"].as_f64(), event["end_sec"].as_f64()) {
        (Some(lo), Some(hi)) => start - 0.001 <= lo && lo < hi && hi <= end + 0.001,
        _ => false,
    }
}

/// 显式裁剪的阻断条件与 RenderLab 的 unsafe_trim 一致。含对白或保留全长时不裁。
pub fn unsafe_trim(block: &Value) -> bool {
    let generated = block["generation_duration_sec"]
        .as_f64()
        .or_else(|| block["duration_sec"].as_f64())
        .unwrap_or_default();
    let target = block["target_duration_sec"]
        .as_f64()
        .or_else(|| block["duration_sec"].as_f64())
        .unwrap_or(generated);
    if generated <= target + 0.15 || has_dialogue(block) {
        return false;
    }
    let policy = block
        .pointer("/trim_hint/policy")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let start = match policy.as_str() {
        "keep_head" => 0.0,
        "keep_tail" => generated - target,
        _ => return false,
    };
    block["physical_events"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|ev| {
            ev["camera_cut_policy"] == "avoid_during_action" && !fits(ev, start, start + target)
        })
}

/// 只在全部已知动作都能在目标窗口内完成时自动保留前段。
pub fn set_trim(block: &mut Value, target: f64, generated: f64) {
    let auto = json!({"policy":"keep_head","source":"compiler"});
    if block["trim_hint"] == auto {
        block.as_object_mut().unwrap().remove("trim_hint");
    }
    if generated <= target + 0.15
        || target <= 0.
        || block.pointer("/trim_hint/policy").is_some()
        || has_dialogue(block)
    {
        return;
    }
    if block["physical_events"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|ev| fits(ev, 0., target))
    {
        block["trim_hint"] = auto;
    }
}

/// 终审修改事件或对白时，仅重新评估先前自动生成的策略，避免在提示词定稿后新增裁剪。
pub fn recheck(block: &mut Value) {
    if block.pointer("/trim_hint/source").and_then(Value::as_str) == Some("compiler") {
        let target = block["target_duration_sec"].as_f64().unwrap_or_default();
        let generated = block["generation_duration_sec"]
            .as_f64()
            .unwrap_or_default();
        set_trim(block, target, generated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_boundaries_and_late_edits() {
        let mut b = json!({"generation_duration_sec":4,"target_duration_sec":2.5,
            "physical_events":[{"start_sec":0.0,"end_sec":2.5,"camera_cut_policy":"avoid_during_action"}]});
        set_trim(&mut b, 2.5, 4.);
        assert_eq!(b["trim_hint"]["policy"], "keep_head");
        b["physical_events"][0]["end_sec"] = json!(2.8);
        assert!(unsafe_trim(&b));
        recheck(&mut b);
        assert!(b.get("trim_hint").is_none());
        b["trim_hint"] = json!({"policy":"keep_tail"});
        recheck(&mut b);
        assert!(unsafe_trim(&b));
        b["physical_events"][0]["start_sec"] = json!(1.5);
        assert!(!unsafe_trim(&b));
        b["physical_events"][0]["start_sec"] = Value::Null;
        assert!(unsafe_trim(&b));
        b["dialogue_lines"] = json!([{"line":"停"}]);
        assert!(!unsafe_trim(&b));
        b["dialogue_lines"] = json!([]);
        b["physical_events"][0]["camera_cut_policy"] = json!("allow_match_cut");
        assert!(!unsafe_trim(&b));
    }

    #[test]
    fn post_critic_gate_uses_final_events_and_preserves_invalid_ref_evidence() {
        use crate::drama::{
            episode_verifier::sync_and_verify_episode_refs,
            video_prompt_adapter::resolve_video_model_spec,
        };
        let mut ep = json!({"video_15s_blocks":[{"row_id":"a","target_duration_sec":2.5,
            "generation_duration_sec":4,"duration_sec":4,"production_mode":"dynamic_clip",
            "trim_hint":{"policy":"keep_tail"},"prompt":"A dancer turns.",
            "physical_events":[{"start_sec":0.2,"end_sec":2.5,"camera_cut_policy":"avoid_during_action"}]}]});
        let verify = |ep: &mut Value| {
            sync_and_verify_episode_refs(
                ep,
                &std::env::temp_dir(),
                &json!({}),
                &json!({}),
                resolve_video_model_spec("minimax_h3"),
            )
        };
        let report = verify(&mut ep);
        assert_eq!(report["technical_render_ready"], false);
        assert_eq!(report["continuity_issues"][0]["kind"], "unsafe_event_trim");
        ep["video_15s_blocks"][0]["trim_hint"] = json!({"policy":"keep_head","source":"compiler"});
        ep["video_15s_blocks"][0]["physical_events"][0]["end_sec"] = json!(3);
        let report = verify(&mut ep);
        assert!(ep["video_15s_blocks"][0].get("trim_hint").is_none());
        assert_eq!(report["technical_render_ready"], true, "{report}");
        ep["video_15s_blocks"][0]["referenced_assets"] = json!(["raw_name", 12]);
        for _ in 0..2 {
            let report = verify(&mut ep);
            assert_eq!(report["technical_render_ready"], false);
            assert_eq!(
                report["continuity_issues"][0]["kind"],
                "invalid_reference_token"
            );
            assert_eq!(
                ep["video_15s_blocks"][0]["invalid_reference_tokens"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
        }
    }
}
