//! 按本任务已选引用和计划场景预估增补风险，不删除引用。
#[cfg(test)]
use super::production_guards::assess_task_overload;
use super::video_prompt_adapter::VideoModelSpec;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn base(id: &str) -> &str {
    id.split("__").next().unwrap_or(id)
}

/// 同地换状态属于替换，只有尚未占槽的地点才新增预算。
pub(super) fn scene_reserve(block: &Value, ids: &[String]) -> usize {
    let mut present: BTreeSet<_> = ids.iter().map(|id| base(id)).collect();
    if ids.is_empty() {
        for id in block["expected_asset_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            present.insert(base(
                id.trim_start_matches("@drama{")
                    .split([':', '}'])
                    .next()
                    .unwrap_or(""),
            ));
        }
    }
    block["planned_scene_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(block["missing_entry_scenes"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|id| id.starts_with("scene-") && present.insert(base(id)))
        .count()
}

/// 复用终检的引用同步规则计算本地预算，只向有压力或多形态的任务发送摘要。
pub(super) fn add_budget(block: &Value, mut item: Value, spec: VideoModelSpec) -> Value {
    use std::sync::OnceLock;
    static TOKEN: OnceLock<regex::Regex> = OnceLock::new();
    let mut copy = json!({"prompt":block["prompt"],"referenced_assets":block["referenced_assets"],
        "continuity_mode":block["continuity_mode"],"planned_scene_ids":block["planned_scene_ids"],
        "expected_asset_ids":block["expected_asset_ids"],"missing_entry_scenes":block["missing_entry_scenes"]});
    super::plan_remap::prune_and_sync_unit_refs(
        &mut copy,
        TOKEN.get_or_init(|| regex::Regex::new(r"@drama\{[^}]+\}").unwrap()),
    );
    let risk = super::production_guards::assess_task_overload(
        &copy,
        spec.max_images,
        spec.max_audios,
        spec.max_total_refs,
    );
    let cap = spec.max_images.min(
        spec.max_total_refs
            .saturating_sub(risk["raw_audio_count"].as_u64().unwrap_or(0) as usize),
    );
    if risk["projected_image_count"].as_u64().unwrap_or(0) >= cap as u64
        || risk["multi_form_count"].as_u64().unwrap_or(0) > 0
    {
        item["image_budget"] = json!({"limit":cap,"relay":risk["relay_reserve"],"including_planned_scenes":risk["projected_image_count"],
            "excess":risk["projected_overflow"],"multi_form":risk["multi_form_count"]});
    }
    item
}

#[cfg(test)]
#[test]
fn slot_review_reserves_scene_before_critic_adds_it() {
    let mut b = json!({"continuity_mode":"continue_tail","planned_scene_ids":["scene-1__state-01"],
        "referenced_assets":["@drama{char-1:甲}","@drama{char-1__outfit-01:甲·夜}","@drama{char-1#voice/a:甲}"]});
    let r = assess_task_overload(&b, 3, 1, 4);
    assert_eq!(r["effective_image_budget"], 3); // 实际图数不含尚未绑定的场景
    assert_eq!(r["projected_image_count"], 4);
    assert_eq!(r["projected_overflow"], 1);
    let mut spec = super::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    spec.max_images = 3;
    assert_eq!(add_budget(&b, json!({}), spec)["image_budget"]["excess"], 1);
    b["referenced_assets"]
        .as_array_mut()
        .unwrap()
        .push(json!("@drama{scene-1:同地母场景}"));
    let r = assess_task_overload(&b, 3, 1, 4);
    assert_eq!(r["projected_image_count"], 4);
    b["continuity_mode"] = json!("independent");
    assert_eq!(assess_task_overload(&b, 3, 1, 4)["projected_overflow"], 0);
    assert_eq!(assess_task_overload(&b, 4, 1, 3)["projected_overflow"], 1);
}

/// 计划状态缺图与已绑定素材缺图分列。前者供终审选择，不把未采用的计划卡当成硬依赖。
pub(super) fn missing_states(ep: &Value, dir: &std::path::Path) -> Vec<Value> {
    let mut result = Vec::new();
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for id in b["planned_scene_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>()
        {
            if id.starts_with("scene-")
                && id.contains("__state-")
                && !super::scene_state_guard::locked(dir, id)
            {
                result.push(json!({"block_index":i+1,"planned_id":id,"kind":"planned_scene_image_missing",
                    "message":format!("S{:02} 计划场景 {id} 未锁图。核对已发生变化，无匹配图时报告缺口，不能用旧状态掩盖。", i+1)}));
            }
        }
    }
    result
}

#[cfg(test)]
#[test]
fn missing_planned_state_is_distinct_from_missing_bound_image() {
    let mut ep = json!({"video_15s_blocks":[{"row_id":"x","continuity_mode":"independent",
        "planned_scene_ids":["scene-023__state-01"],"referenced_assets":["@drama{scene-023:仓库}"]}]});
    let styled = json!({"scene_sheets":[{"asset_id":"scene-023","state_variants":[{"state_prompt":"仓库倒塌"}]}]});
    let report = super::episode_verifier::sync_and_verify_episode_refs(
        &mut ep,
        std::path::Path::new("missing-test-directory"),
        &styled,
        &json!({}),
        super::video_prompt_adapter::resolve_video_model_spec("minimax_h3"),
    );
    assert_eq!(report["missing_locked_images"], json!(["scene-023"]));
    assert_eq!(
        report["missing_planned_scene_states"][0]["planned_id"],
        "scene-023__state-01"
    );
}
