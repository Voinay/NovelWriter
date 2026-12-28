//! 按每次生成的入场事实选择参考。只查锁图是否存在，绝不把未来状态当作开场。
use crate::drama::{scene_state_guard as guard, shotlist_postprocess::collect_visual_asset_tokens};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn id(token: &str) -> &str {
    token
        .trim_start_matches("@drama{")
        .split([':', '}'])
        .next()
        .unwrap_or("")
}
fn base(s: &str) -> &str {
    s.split("__").next().unwrap_or(s)
}
fn scenes(t: &Value) -> BTreeSet<&str> {
    ["expected_asset_ids", "referenced_assets"]
        .iter()
        .flat_map(|k| t[*k].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(id)
        .filter(|s| s.starts_with("scene-"))
        .collect()
}

/// 编译缓存与筛选器共享同一锁图判定，不读取媒体内容。
pub(super) fn locked_ids(styled: &Value, dir: &Path) -> BTreeSet<String> {
    collect_visual_asset_tokens(styled)
        .iter()
        .map(|t| id(t))
        .filter(|s| s.starts_with("scene-") && guard::locked(dir, s))
        .map(String::from)
        .collect()
}

/// 将卡名未表达的状态前置到导演输入，避免靠名称猜内容。
pub(super) fn brief(styled: &Value, dir: &Path) -> String {
    let mut hints = vec![];
    for s in styled["scene_sheets"].as_array().into_iter().flatten() {
        let Some(key) = s["asset_id"].as_str() else {
            continue;
        };
        for (i, v) in s["state_variants"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let vid = v["asset_id"]
                .as_str()
                .filter(|x| !x.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("{key}__state-{:02}", i + 1));
            let desc = format!(
                "{} {}",
                v["variant_name"].as_str().unwrap_or(""),
                v["state_prompt"].as_str().unwrap_or("")
            );
            let cats = guard::detect_categories(&desc);
            if !cats.is_empty() || !guard::locked(dir, &vid) {
                hints.push(json!([vid, cats, guard::locked(dir, &vid)]));
            }
        }
    }
    if hints.is_empty() {
        String::new()
    } else {
        format!("\n状态图[ID,图中已发生的变化,已锁图]，仅当入场已满足全部变化时可用；未锁只能做制作计划。{}",json!(hints))
    }
}

/// 在编译提示词之前同步纠正蓝图、任务引用和预算。未匹配的后状态只留制作缺口。
pub(in crate::drama) fn select(ep: &mut Value, plan: &mut Value, styled: &Value, dir: &Path) {
    let tokens = collect_visual_asset_tokens(styled);
    let index: BTreeMap<_, _> = tokens
        .iter()
        .filter(|s| id(s).starts_with("scene-"))
        .map(|t| (id(t), t))
        .collect();
    let locked = locked_ids(styled, dir);
    let mut probe = ep.clone();
    for t in probe["video_15s_blocks"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        let targets = scenes(t);
        let refs: Vec<_> = index
            .iter()
            .filter(|(k, _)| targets.iter().any(|s| base(s) == base(k)))
            .map(|(_, v)| v)
            .collect();
        t["referenced_assets"] = json!(refs);
    }
    let bad = guard::detect_scene_state_temporal_conflicts(&probe, styled);
    for (i, t) in ep["video_15s_blocks"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut allowed = BTreeSet::new();
        let mut blocked = vec![];
        let mut changes = vec![];
        let mut replace = BTreeMap::new();
        let rejected = |s: &str| {
            bad.iter()
                .any(|r| r["block_index"] == i + 1 && r["scene_asset_id"] == s)
        };
        for key in scenes(t) {
            let root = base(key);
            if locked.contains(key) && !rejected(key) {
                allowed.insert(key.to_owned());
                continue;
            }
            // 不能仅因缺图退回母场景；只有明确超前时才考虑中性入场图。
            let neutral = bad.iter().any(|r| {
                r["block_index"] == i + 1
                    && r["scene_asset_id"] == key
                    && r["kind"] == "premature_post_state"
                    && r["established_categories"] == json!([])
            }) && locked.contains(root)
                && !rejected(root)
                && styled["scene_sheets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|s| {
                        s["asset_id"] == root
                            && guard::detect_categories(
                                s["four_view_prompt"].as_str().unwrap_or(""),
                            )
                            .is_empty()
                    });
            let alt = neutral.then_some(root);
            if neutral {
                allowed.insert(root.to_string());
            } else {
                blocked.push(key.to_string());
            }
            changes.push(json!({"requested":key,"selected":alt,"reason":if rejected(key){"temporal_conflict"}else{"missing_lock"}}));
            replace.insert(key.to_string(), alt.map(String::from));
        }
        for field in ["expected_asset_ids", "referenced_assets"] {
            if let Some(a) = t[field].as_array_mut() {
                let mut used = BTreeSet::new();
                a.retain_mut(|v| {
                    let Some(tok) = v.as_str() else { return true };
                    let key = id(tok);
                    if !key.starts_with("scene-") {
                        return true;
                    }
                    if let Some(next) = replace.get(key) {
                        let Some(next) = next else { return false };
                        *v = if field == "expected_asset_ids" {
                            json!(next)
                        } else {
                            json!(index[next.as_str()])
                        };
                    }
                    used.insert(id(v.as_str().unwrap()).to_string())
                });
            }
        }
        t["entry_scene_ids"] = json!(allowed);
        t["planned_scene_ids"] = json!(allowed);
        t["scene_selection"] = json!(changes);
        t["missing_entry_scenes"] = json!(blocked);
        for field in [
            "expected_asset_ids",
            "referenced_assets",
            "planned_scene_ids",
            "entry_scene_ids",
        ] {
            plan["block_blueprints"][i][field] = t[field].clone();
        }
    }
}

/// 批次素材只列本批实际可用的地点；任务仍按自身清单限用。
pub(in crate::drama) fn tokens(all: &[String], items: &[Value]) -> String {
    if items.iter().any(|t| !t["entry_scene_ids"].is_array()) {
        return all.join(", ");
    }
    all.iter()
        .filter(|tok| {
            !id(tok).starts_with("scene-")
                || items.iter().any(|t| {
                    t["entry_scene_ids"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v == id(tok))
                })
        })
        .cloned()
        .collect::<Vec<_>>()
        .join(", ")
}

/// 已有入场候选被整组省略时提示人工核验，允许有意只拍局部或用接力帧。
pub(in crate::drama) fn unbound(ep: &Value) -> Vec<String> {
    if !super::is_supported_version(&ep["director_version"]) {
        return vec![];
    }
    ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, t)| {
            let available = t["entry_scene_ids"].as_array()?;
            let bound = t["referenced_assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|tok| available.iter().any(|key| key == id(tok)));
            (!available.is_empty() && !bound && t["continuity_mode"] != "continue_tail")
                .then(|| format!("拍前核图 · S{:02} 有入场场景候选但未绑定，核实景别与空间依据", i + 1))
        })
        .collect()
}

/// 终审之后再查一次，防止批内串图和未锁状态被跳过。
pub(in crate::drama) fn gaps(ep: &Value) -> Vec<Value> {
    if !super::is_supported_version(&ep["director_version"]) {
        return vec![];
    }
    let mut out = ep["screenplay_review"]["production_gaps"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (i, t) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(allowed) = t["entry_scene_ids"].as_array() else {
            continue;
        };
        for key in t["missing_entry_scenes"].as_array().into_iter().flatten() {
            let reason = t["scene_selection"].as_array().into_iter().flatten()
                .find(|row| row["requested"] == *key).and_then(|row|row["reason"].as_str());
            let why = match reason {
                Some("temporal_conflict") => "入场状态与场景时序冲突，请核对事件发生先后",
                Some("missing_lock") => "场景未锁图或锁图不可用",
                _ => "缺少适配入场状态的场景图",
            };
            out.push(json!({"block_index":i+1,"reason":format!("{why}，不能使用 {key}")}));
        }
        for key in outside(t, allowed) {
            out.push(json!({"block_index":i+1,"reason":format!("引用 {key} 超出本任务入场候选")}));
        }
    }
    out
}

/// 共享补丁试写与最终放行的场景范围检查。
pub(super) fn outside<'a>(t: &'a Value, allowed: &'a [Value]) -> impl Iterator<Item = &'a str> {
    t["referenced_assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(id)
        .filter(move |s| s.starts_with("scene-") && !allowed.iter().any(|a| a == s))
}
