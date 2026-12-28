//! 只沿明确的尾帧接力关系补全入场状态，保留非相邻父镜及闪回的时间边界。
use serde_json::Value;
use std::collections::HashMap;

const FIELDS: [&str; 5] = [
    "characters",
    "weapons_props",
    "completed_events",
    "environment_damage",
    "world_physics",
];

/// 与 RenderLab 保持相同的状态对象结构，允许省略没有变化的子字段。
pub fn valid(state: &Value) -> bool {
    FIELDS.iter().any(|k| state[*k].is_array())
        && FIELDS.iter().all(|k| {
            state
                .get(*k)
                .is_none_or(|v| v.as_array().is_some_and(|a| a.iter().all(Value::is_string)))
        })
}

fn sequential(b: &Value) -> bool {
    matches!(b["narrative_time"].as_str(), None | Some("" | "sequential"))
}

/// 规划阶段只有已经声明的顺叙父任务可以提供缺省入场记录。
pub fn may_inherit(plan: &[Value], i: usize) -> bool {
    let b = &plan[i];
    b["continuity_mode"] == "continue_tail"
        && sequential(b)
        && (b["entry_state"].is_null()
            || b["entry_state"].as_object().is_some_and(|v| v.is_empty()))
        && b["relay_from_block_index"]
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| plan[..i].get(n as usize))
            .is_some_and(|parent| sequential(parent) && valid(&parent["exit_state"]))
}

/// 重复补全时更新已继承的记录，显式状态始终优先。严禁把缺失的出场结果推测为无变化。
pub fn inherit_entries(blocks: &mut [Value]) {
    let mut exits = HashMap::new();
    for b in blocks {
        if b["entry_state_source"] == "relay" {
            b.as_object_mut().unwrap().remove("entry_state_source");
            b.as_object_mut().unwrap().remove("entry_state");
        }
        if !sequential(b) {
            continue;
        }
        let omitted = b["entry_state"].is_null()
            || b["entry_state"].as_object().is_some_and(|o| o.is_empty());
        if omitted && b["continuity_mode"] == "continue_tail" {
            if let Some(exit) = b["relay_from_block_key"]
                .as_str()
                .and_then(|key| exits.get(key))
            {
                b["entry_state"] = Value::clone(exit);
                b["entry_state_source"] = Value::from("relay");
            }
        }
        if let Some(key) = b["row_id"].as_str().filter(|s| !s.is_empty()) {
            if valid(&b["exit_state"]) {
                exits.insert(key.to_owned(), b["exit_state"].clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn relay_uses_actual_parent_and_refreshes_after_critic() {
        let mut blocks = vec![
            json!({"row_id":"a","exit_state":{"characters":["甲"]}}),
            json!({"row_id":"b","exit_state":{"characters":["乙"]}}),
            json!({"row_id":"c","continuity_mode":"continue_tail","relay_from_block_key":"a"}),
            json!({"row_id":"d","continuity_mode":"independent","relay_from_block_key":"b"}),
            json!({"row_id":"e","continuity_mode":"continue_tail","relay_from_block_key":"b","narrative_time":"flashback"}),
            json!({"row_id":"f","continuity_mode":"continue_tail","relay_from_block_key":"a","entry_state":{"characters":["丙"]}}),
        ];
        inherit_entries(&mut blocks);
        assert_eq!(blocks[2]["entry_state"]["characters"][0], "甲");
        blocks[0]["exit_state"]["characters"][0] = json!("丁");
        inherit_entries(&mut blocks);
        assert_eq!(blocks[2]["entry_state"]["characters"][0], "丁");
        assert!(blocks[3]["entry_state"].is_null());
        assert!(blocks[4]["entry_state"].is_null());
        assert_eq!(blocks[5]["entry_state"]["characters"][0], "丙");
    }
}
