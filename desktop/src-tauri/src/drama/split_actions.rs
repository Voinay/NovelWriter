//! 按蓝图内的一基序号分配拆分任务的动作与空间关系。不得按镜号或角色名猜测归属。
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
const SOURCES: [(&str, &str); 2] = [
    ("motion_designs", "source_motion_indices"),
    ("spatial_interactions", "source_spatial_indices"),
];

/// 首次补齐缺省数组。已有的局部改写或终审修正优先，重复同步不得把旧动作补回。
pub(super) fn project_source(child: &mut Value, parent: &Value) {
    for (field, key) in SOURCES {
        let (Some(source), Some(ids)) = (parent[field].as_array(), child[key].as_array()) else {
            continue;
        };
        if child[field].as_array().is_some_and(|a| !a.is_empty()) {
            continue;
        }
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            if !seen.insert(id.as_u64()) {
                continue;
            }
            if let Some(value) = id
                .as_u64()
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|idx| source.get(idx))
            {
                out.push(value.clone());
            }
        }
        child[field] = Value::Array(out);
    }
}

/// 校验显式来源索引与落地数组。无索引的旧项目沿用旧版全组缺失检查。
pub(super) fn coverage(parent: &Value, children: &[&Value], mut report: impl FnMut(String)) {
    for (field, key) in SOURCES {
        if !children.iter().any(|child| child.get(key).is_some()) {
            continue;
        }
        let count = parent[field].as_array().map_or(0, Vec::len);
        let mut seen = vec![false; count];
        for (pos, child) in children.iter().enumerate() {
            let Some(ids) = child[key].as_array() else {
                report(format!("子任务 {} 缺少有效 {key}", pos + 1));
                continue;
            };
            let mut local = std::collections::HashSet::new();
            for id in ids {
                let idx = id
                    .as_u64()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| usize::try_from(n).ok());
                if let Some(idx) = idx.filter(|&n| n < count && local.insert(n)) {
                    seen[idx] = true;
                } else {
                    report(format!("子任务 {} 的 {key} 存在越界或重复序号", pos + 1));
                    break;
                }
            }
            if child[field].as_array().map_or(0, Vec::len) < local.len() {
                report(format!("子任务 {} 的 {field} 少于已分配的条目", pos + 1));
            }
        }
        let lost: Vec<_> = seen
            .iter()
            .enumerate()
            .filter_map(|(i, hit)| (!hit).then_some(i + 1))
            .collect();
        if !lost.is_empty() {
            report(format!("{field} 未覆盖原序号 {lost:?}"));
        }
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    #[test]
    fn maps_only_requested_actions_and_preserves_critic_corrections() {
        let bp = json!({"motion_designs":[{"subject":"甲"},{"subject":"乙"}],
                       "spatial_interactions":[{"actor":"乙","target":"秤盘"}]});
        let mut child = json!({"source_motion_indices":[2],"source_spatial_indices":[1]});
        super::super::continuity::project_source(&mut child, &bp, true);
        assert_eq!(child["motion_designs"], json!([{"subject":"乙"}]));
        assert_eq!(child["spatial_interactions"], bp["spatial_interactions"]);
        child["motion_designs"][0]["direction"] = json!("向后撤");
        super::super::continuity::project_source(&mut child, &bp, true);
        assert_eq!(
            child["motion_designs"],
            json!([{"subject":"乙","direction":"向后撤"}])
        );
    }
}

#[cfg(test)]
#[test]
fn audit_detects_partial_and_out_of_range_coverage() {
    let mut ep = json!({"director_cinematography_plan":{"block_blueprints":[{"block_index":1,
      "motion_designs":[{"subject":"甲"},{"subject":"乙"}]}]},
      "video_15s_blocks":[
        {"source_blueprint_index":1,"motion_designs":[{"subject":"甲"}],"source_motion_indices":[1]},
        {"source_blueprint_index":1,"source_motion_indices":[3]}]});
    let check = |ep: &Value| {
        super::continuity::audit(ep)
            .iter()
            .any(|v| v["kind"] == "continuity_gap")
    };
    assert!(check(&ep));
    ep["video_15s_blocks"][1]["source_motion_indices"] = json!([]);
    assert!(check(&ep));
    ep["video_15s_blocks"][1]["source_motion_indices"] = json!([2]);
    ep["video_15s_blocks"][1]["motion_designs"] = json!([{"subject":"乙"}]);
    assert!(!check(&ep));
}

/// 终审仅可随完整局部数组一起收窄已有来源。全组漏项仍由 coverage 报告。
pub(super) fn revise_sources(child: &mut Value, revision: &Value) {
    for (field, key) in SOURCES {
        let (Some(old), Some(ids), Some(items)) = (
            child[key].as_array(),
            revision[key].as_array(),
            revision[field].as_array(),
        ) else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        // 只承认原分配序列的子序列，不能改序后让同一动作冒用另一个来源。
        let mut remaining = old.iter();
        if !items.is_empty()
            && items.len() == ids.len()
            && ids.iter().all(|id| {
                id.as_u64().is_some_and(|n| n > 0 && seen.insert(n)) && remaining.any(|prior| prior == id)
            })
        {
            child[key] = revision[key].clone();
        }
    }
}
