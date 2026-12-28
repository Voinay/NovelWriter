//! 将本批实际涉及的空间节点与尺度透传给分镜和终审，避免重复投递整份蓝图。
use serde_json::Value;

/// 只向有空间关系的任务提供相关节点和全局机位约束。
pub(crate) fn blocking_brief(plan: Option<&Value>, batch: &[Value]) -> String {
    use super::{field, items};
    let Some(map) = plan.and_then(|p| p.get("spatial_blocking_map")) else {
        return String::new();
    };
    let ids: std::collections::HashSet<_> = batch
        .iter()
        .flat_map(|b| items(b, "spatial_interactions"))
        .flat_map(|link| [field(link, "actor_node"), field(link, "target_node")])
        .filter(|id| !id.is_empty())
        .collect();
    if ids.is_empty() {
        return String::new();
    }
    let mut brief = serde_json::Map::new();
    let mut locations = serde_json::Map::new();
    for node in items(map, "nodes") {
        let id = field(node, "node_id");
        let name = field(node, "location");
        if ids.contains(id) && !name.is_empty() {
            locations.insert(
                id.to_owned(),
                Value::String(name.chars().take(72).collect()),
            );
        }
    }
    if !locations.is_empty() {
        brief.insert("nodes".into(), Value::Object(locations));
    }
    for k in ["elevation_note", "camera_axis_rule"] {
        let text = field(map, k);
        if !text.is_empty() {
            brief.insert(k.into(), Value::String(text.chars().take(160).collect()));
        }
    }
    if brief.is_empty() {
        return String::new();
    }
    format!(
        "【空间参照，仅适用于对应地点和在场人物】{}\n",
        Value::Object(brief)
    )
}

#[cfg(test)]
#[test]
fn spatial_brief_uses_only_referenced_nodes_and_preserves_scale() {
    let plan = serde_json::json!({"spatial_blocking_map":{
      "elevation_note":"平台高约两米","camera_axis_rule":"从内向外",
      "nodes":[{"node_id":"A","location":"窗台"},{"node_id":"B","location":"架空钢平台"},
               {"node_id":"B1","location":"无关办公室"}]}});
    let item = serde_json::json!({"spatial_interactions":[{"actor_node":"A","target_node":"B"}]});
    let text = blocking_brief(Some(&plan), &[item.clone(), item]);
    assert!(text.contains("两米") && text.contains("窗台") && text.contains("从内向外"));
    assert_eq!(text.matches("架空钢平台").count(), 1);
    assert!(!text.contains("办公室"));
    assert!(blocking_brief(Some(&plan), &[serde_json::json!({})]).is_empty());
    assert!(blocking_brief(None, &[]).is_empty());
}

/// 独立起镜不重置同场环境。仅给相邻顺叙镜头提供核对依据，不回填场记，不覆盖显式空数组。
pub(super) fn add_context(blocks: &[Value], i: usize, item: &mut Value) {
    use super::{field, items};
    let current = &blocks[i];
    // 只用真实切点和已结束的事件。空数组、未知切点及切点后的终态不做推断。
    let mut carry = Vec::new();
    let duration = current["generation_duration_sec"]
        .as_f64()
        .or_else(|| current["duration_sec"].as_f64());
    for cut in items(current, "camera_cut_points")
        .iter()
        .filter_map(Value::as_f64)
    {
        if cut <= 0.0 || duration.is_some_and(|d| cut >= d) {
            continue;
        }
        for event in items(current, "physical_events") {
            let Some(end) = event["end_sec"].as_f64() else {
                continue;
            };
            let result = field(event, "end_state");
            if result.is_empty() || end <= 0.0 || !(0.0..=0.15).contains(&(cut - end)) {
                continue;
            }
            let state = serde_json::json!({"cut_sec":cut,"result":result.chars().take(80).collect::<String>()});
            if !carry.contains(&state) {
                carry.push(state);
            }
        }
    }
    if !carry.is_empty() {
        item["carry_after_cut"] = Value::Array(carry);
    }
    // 形态绑定、变身时机等可执行指令也可能在低、中风险镜，只透传本镜短注。
    let note = field(&current["action_feasibility"], "mitigation");
    if !matches!(note, "" | "无" | "N/A" | "none") {
        item["action_mitigation"] = Value::String(note.chars().take(128).collect());
    }
    if i == 0 || current["entry_state"].get("world_physics").is_some() {
        return;
    }
    let previous = &blocks[i - 1];
    if [previous, current]
        .iter()
        .any(|b| !matches!(field(b, "narrative_time"), "" | "sequential"))
    {
        return;
    }
    if current["continuity_mode"] == "continue_tail" {
        let parent = field(current, "relay_from_block_key");
        if parent.is_empty() || parent != field(previous, "row_id") {
            return;
        }
    }
    fn single_scene(block: &Value) -> Option<&str> {
        let [id] = items(block, "planned_scene_ids") else {
            return None;
        };
        id.as_str()?
            .split("__state-")
            .next()
            .filter(|s| s.starts_with("scene-"))
    }
    let Some(scene) = single_scene(current) else {
        return;
    };
    if single_scene(previous) != Some(scene) {
        return;
    }
    let context: Vec<_> = items(&previous["exit_state"], "world_physics")
        .iter()
        .filter_map(Value::as_str)
        .filter(|v| !v.is_empty())
        .take(4)
        .map(|v| Value::String(v.chars().take(64).collect()))
        .collect();
    if !context.is_empty() {
        item["prior_world_physics"] = Value::Array(context);
    }
}

/// H3 分栏提示词的词面复核。方向修饰的对象只在声场出现时提醒，不据此推断画面或自动写词。
pub(super) fn review_direction(
    block: &Value,
    factors: &mut Vec<String>,
    tips: &mut Vec<String>,
) -> u32 {
    use regex::Regex;
    use std::sync::LazyLock;
    if ["entry_state", "exit_state"]
        .iter()
        .all(|k| super::items(&block[*k], "world_physics").is_empty())
    {
        return 0;
    }
    let prompt = super::field(block, "prompt");
    let Some((head, sound)) = prompt.split_once("overall_soundscape:") else {
        return 0;
    };
    let Some((_, body)) = head.split_once("detailed_description:") else {
        return 0;
    };
    let sound = sound
        .split("non_diegetic_music:")
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let body = body.to_ascii_lowercase();
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:up|down|left|right|back)ward[s]?\s+([a-z]+)\b").unwrap()
    });
    for cap in CUE.captures_iter(&sound) {
        let noun = &cap[1];
        if matches!(
            noun,
            "pitch"
                | "tone"
                | "note"
                | "scale"
                | "glissando"
                | "sound"
                | "shift"
                | "sweep"
                | "slide"
        ) || body.contains(noun)
        {
            continue;
        }
        factors.push(format!("direction_only_in_sound:{noun}"));
        tips.push(format!("声场写了 {}，动作正文未找到同一对象。核对方向是否属于可见环境，若是，在对应时刻写清参照物与轨迹。",&cap[0]));
        return 1;
    }
    0
}

#[cfg(test)]
#[test]
fn medium_form_direction_survives_compaction() {
    let block = serde_json::json!({"action_feasibility":{
        "risk_level":"medium","mitigation":"换形时只绑定终态卡，保持动作。"
    }});
    let item = super::with_openings(&[block], 0, serde_json::json!({}));
    assert_eq!(item["action_mitigation"], "换形时只绑定终态卡，保持动作。");
}
