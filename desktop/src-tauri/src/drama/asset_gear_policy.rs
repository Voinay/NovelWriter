//! 角色基础身份与可变装备解耦策略 + 多维装备状态注册表解析与一致性校验（全题材通用）。
//!
//! 职责：
//! 1. 角色基础图保留固定标志性配件，可变化/可转移装备交由独立道具卡挂载；
//! 2. `normalize_gear_states` 统一中英文可选多维字段；
//! 3. `resolve_and_validate_block_gear` 基于 `styled_assets.prop_sheets` 精确匹配唯一 ID/名称/别名
//!    （歧义或未解析一律告警、绝不猜测），检查内部矛盾，并真实调用 `active_gear_prop_ids` 核验
//!    `referenced_assets` 引用完整性。

mod custody;
mod concealed;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// 为角色定妆设定图生成简洁通用的「固定配件保留 · 可变装备解耦」提示句。
pub fn character_gear_decoupling_note(raw: &Value) -> String {
    let has_weapon = raw.get("weapon_ids").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let blob = format!(
        "{} {} {}",
        raw.get("role").and_then(Value::as_str).unwrap_or(""),
        raw.get("wardrobe_default").and_then(Value::as_str).unwrap_or(""),
        raw.get("signature_anchors").and_then(Value::as_str).unwrap_or("")
    );
    let has_detachable = ["武器", "刀", "剑", "枪", "弓", "匕首", "法器", "背囊", "背包", "头盔", "面具", "鞘", "枪套"]
        .iter()
        .any(|k| blob.contains(k));
    if has_weapon || has_detachable {
        "装备解耦：保留耳饰/发饰/常戴眼镜等固定特征，剧情中需取出/转移的可变装备（如武器、随身包袋、可摘面具）不永久画死在手持或满装鞘内（收纳位留空或交由独立道具卡挂载）。".to_string()
    } else {
        "装备解耦：保留耳饰/发饰/常戴眼镜等固定特征，剧情中会摘脱或转移的独立道具交由道具卡管理。".to_string()
    }
}

/// 将多维 `gear_states` 或旧版 `weapon_prop_states` 归一化为统一的可选多维装备状态数组。
pub fn normalize_gear_states(raw: &Value) -> Vec<Value> {
    let Some(arr) = raw.as_array() else { return Vec::new(); };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let mut out = Map::new();
            for k in ["prop_id", "instance_id", "entry_holder", "exit_holder", "exit_physical_state", "name", "owner", "holder", "attachment", "visibility", "exit_visibility", "usage_state", "physical_state", "condition", "transferred_to"] {
                if let Some(s) = obj.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    out.insert(k.to_string(), json!(s));
                }
            }
            if let Some(q) = obj.get("quantity").and_then(Value::as_u64) {
                out.insert("quantity".to_string(), json!(q));
            }
            if !out.contains_key("usage_state") {
                if let Some(st) = obj.get("state").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    out.insert("usage_state".to_string(), json!(st));
                }
            }
            if let Some(tx) = out.get("transferred_to").and_then(Value::as_str).map(String::from) {
                out.insert("holder".to_string(), json!(tx));
            }
            (!out.is_empty()).then_some(Value::Object(out))
        })
        .collect()
}

fn is_inactive_gear(item: &Value) -> bool {
    let vis = item.get("visibility").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let usage = item.get("usage_state").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let vis_raw = item.get("visibility").and_then(Value::as_str).unwrap_or("");
    let usage_raw = item.get("usage_state").and_then(Value::as_str).unwrap_or("");
    let qty_zero = item.get("quantity").and_then(Value::as_u64) == Some(0);
    let hidden_vis = matches!(vis.as_str(), "hidden" | "offscreen" | "invisible")
        || ["隐藏", "不可见", "画外", "消失", "离场"].iter().any(|k| vis_raw.contains(k));
    let inactive_use = matches!(usage.as_str(), "lost" | "stowed_away" | "removed" | "stowed")
        || ["丢失", "遗失", "收起", "已丢", "销毁"].iter().any(|k| usage_raw.contains(k))
        || (usage_raw.contains("离场") && !item["holder"].as_str().is_some_and(|holder|
            usage_raw.trim_end_matches('。').ends_with(&format!("随{holder}离场"))));
    qty_zero || hidden_vis || inactive_use
}

/// 过滤出当前镜真正活跃可见的装备状态（兼容中英文枚举）。
pub fn filter_active_gear_states(raw: &Value) -> Vec<Value> {
    normalize_gear_states(raw).into_iter().filter(|item| !is_inactive_gear(item)).collect()
}

/// 本镜出现与退出画面分开核算。旧账本只有使用描述和持有人终态一致时才推断离场。
pub(super) fn relay_gear_states(block: &Value) -> Vec<Value> {
    let exits = block["exit_state"]["characters"].as_array();
    filter_active_gear_states(&block["gear_states"]).into_iter().filter(|item| {
        match item["exit_visibility"].as_str() {
            Some("offscreen" | "hidden" | "removed") => return false,
            Some(_) => return true,
            None => {}
        }
        let Some(holder) = item["exit_holder"].as_str().or_else(|| item["holder"].as_str()) else { return true };
        let usage = item["usage_state"].as_str().unwrap_or("").trim_end_matches('。');
        !["撤离", "离场", "出画"].iter().any(|verb| {
            let end = format!("{holder}{verb}");
            let Some(prefix) = usage.strip_suffix(&format!("随{end}")) else { return false };
            (prefix.is_empty() || prefix.ends_with(['后', '，', '；']))
                && exits.into_iter().flatten().filter_map(Value::as_str)
                    .any(|s| s.trim_end_matches('。') == end)
        })
    }).map(custody::relay).collect()
}

/// 提取活跃装备状态中的规范 `prop-XXX` ID 列表。
pub fn active_gear_prop_ids(raw: &Value) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for item in filter_active_gear_states(raw) {
        if let Some(pid) = item.get("prop_id").and_then(Value::as_str).map(str::trim).filter(|s| s.starts_with("prop-")) {
            if !ids.iter().any(|x| x == pid) {
                ids.push(pid.to_string());
            }
        }
    }
    ids
}

fn resolve_prop_registry_id(key: &str, props: &[Value]) -> Result<String, &'static str> {
    let k = key.trim();
    if k.is_empty() { return Err("unresolved"); }
    if props.iter().any(|p| p.get("asset_id").and_then(Value::as_str) == Some(k)) {
        return Ok(k.to_string());
    }
    let mut hits: Vec<String> = Vec::new();
    for p in props {
        let Some(pid) = p.get("asset_id").and_then(Value::as_str) else { continue };
        let exact_name = p.get("name").and_then(Value::as_str).map(str::trim) == Some(k);
        let exact_alias = p.get("aliases").and_then(Value::as_array)
            .is_some_and(|a| a.iter().filter_map(Value::as_str).any(|al| al.trim() == k));
        if (exact_name || exact_alias) && !hits.iter().any(|x| x == pid) {
            hits.push(pid.to_string());
        }
    }
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => Err("unresolved"),
        _ => Err("ambiguous"),
    }
}

/// 在转写之前解析唯一的登记名称。只变更资产键，不合并实例，不猜测变体。
pub(super) fn bind_assets(ep: &mut Value, styled: &Value) {
    let Some(props) = styled["prop_sheets"].as_array() else {return};
    let groups = if ep["block_blueprints"].is_array() {"block_blueprints"} else {"video_15s_blocks"};
    for block in ep.get_mut(groups).and_then(Value::as_array_mut).into_iter().flatten() {
        for gear in block.get_mut("gear_states").and_then(Value::as_array_mut).into_iter().flatten() {
            let Some(key) = gear["prop_id"].as_str().filter(|s| !s.trim().is_empty()).or_else(||gear["name"].as_str()) else {continue};
            if let Ok(id) = resolve_prop_registry_id(key, props) {
                if gear["name"].is_null() && key != id {gear["name"] = json!(key);}
                gear["prop_id"] = json!(id);
            }
        }
    }
}

/// 解析单镜装备的规范 `prop_id`（仅唯一精确匹配）、检查内部状态矛盾并核验 `referenced_assets` 绑定。
pub fn resolve_and_validate_block_gear(blk: &mut Value, styled_assets: &Value) -> Vec<Value> {
    let Some(raw_g) = blk.get("gear_states").cloned() else { return Vec::new(); };
    let mut normalized = normalize_gear_states(&raw_g);
    if normalized.is_empty() { return Vec::new(); }

    let props = styled_assets.get("prop_sheets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let label = blk.get("row_id").and_then(Value::as_str).unwrap_or("block").to_string();
    let mut issues: Vec<Value> = Vec::new();

    for (idx, item) in normalized.iter_mut().enumerate() {
        let key_opt = item.get("prop_id").or_else(|| item.get("name")).and_then(Value::as_str).map(String::from);
        if let Some(k) = key_opt.as_deref() {
            match resolve_prop_registry_id(k, props) {
                Ok(canon) => {
                    if let Some(obj) = item.as_object_mut() {
                        if !obj.contains_key("name") && k != canon { obj.insert("name".into(), json!(k)); }
                        obj.insert("prop_id".into(), json!(canon));
                    }
                }
                Err(kind) => issues.push(json!({
                    "kind": if kind == "ambiguous" { "ambiguous_gear_prop" } else { "unresolved_gear_prop" },
                    "block_key": label, "gear_key": k,
                    "message": format!("{label} 装备「{k}」在道具库中{kind}，未作猜测映射"),
                })),
            }
        }
        if key_opt.is_none() && !is_inactive_gear(item) {
            issues.push(json!({"kind":"missing_gear_identity","block_key":label,"gear_index":idx+1,
                "message":format!("{label} 第 {} 条在画装备缺少 prop_id 或 name，无法核验参考图",idx+1)}));
        }
        // 检查内部矛盾：有明确持有人却同时标为脱手/下落/坠落，或数量为 0 却标可见
        let holder = item.get("exit_holder").or_else(|| item.get("holder")).and_then(Value::as_str).unwrap_or("").trim();
        let state_blob = item["exit_physical_state"].as_str().map(String::from).unwrap_or_else(|| format!(
            "{} {} {}",
            item.get("attachment").and_then(Value::as_str).unwrap_or(""),
            item.get("usage_state").and_then(Value::as_str).unwrap_or(""),
            item.get("physical_state").and_then(Value::as_str).unwrap_or("")
        ));
        // 悬空仅描述相对位置，持有物也可离地。明确脱手或下落仍与持有人冲突。
        if custody::contradicts(item) {
            let pid = item.get("prop_id").or_else(|| item.get("name")).and_then(Value::as_str).unwrap_or("prop");
            issues.push(json!({
                "kind": "gear_state_contradiction", "block_key": label, "prop_id": pid,
                "message": format!("{label} 装备「{pid}」同时记录 holder=「{holder}」与脱手/下落状态({state_blob})"),
            }));
        }
        let qty0 = item.get("quantity").and_then(Value::as_u64) == Some(0);
        let vis = item.get("visibility").and_then(Value::as_str).unwrap_or("");
        if qty0 && matches!(vis, "visible" | "清晰" | "可见") {
            let pid = item.get("prop_id").or_else(|| item.get("name")).and_then(Value::as_str).unwrap_or("prop");
            issues.push(json!({
                "kind": "gear_state_contradiction", "block_key": label, "prop_id": pid,
                "message": format!("{label} 装备「{pid}」quantity=0 却标为可见({vis})"),
            }));
        }
    }

    blk["gear_states"] = json!(normalized);
    let active_ids = active_gear_prop_ids(&blk["gear_states"]);
    let ref_ids: HashSet<String> = blk.get("referenced_assets").and_then(Value::as_array)
        .into_iter().flatten().filter_map(Value::as_str)
        .filter_map(|tok| {
            let inner = tok.strip_prefix("@drama{")?.strip_suffix('}')?;
            let head = inner.split(':').next()?.trim();
            if head.contains("#voice/") { None } else { Some(head.split("__").next().unwrap_or(head).to_string()) }
        }).collect();

    for pid in active_ids {
        if !ref_ids.contains(&pid) && !concealed::off_camera(blk, props, &pid) {
            issues.push(json!({
                "kind": "missing_active_gear_ref", "block_key": label, "prop_id": pid,
                "message": format!("{label} 活跃装备 {pid} 未绑定到 referenced_assets"),
            }));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_gear_must_have_an_identity() {
        let mut b=json!({"gear_states":[{"holder":"甲"},{"holder":"乙","visibility":"hidden"}]});
        let issues=resolve_and_validate_block_gear(&mut b,&json!({}));
        assert_eq!(issues.len(),1);
        assert_eq!(issues[0]["kind"],"missing_gear_identity");
    }

    #[test]
    fn test_chinese_inactive_filter_and_registry_resolution() {
        let styled = json!({ "prop_sheets": [
            {"asset_id": "prop-001", "name": "旧怀表", "aliases": ["铜表"]},
            {"asset_id": "prop-002", "name": "铁钥匙", "aliases": ["门钥匙"]},
            {"asset_id": "prop-003", "name": "铁钥匙", "aliases": []}
        ]});
        let mut blk = json!({
            "row_id": "s1",
            "referenced_assets": ["@drama{char-001:甲}"],
            "gear_states": [
                {"prop_id": "铜表", "holder": "甲", "visibility": "可见", "usage_state": "手中查看"},
                {"prop_id": "铁钥匙", "holder": "甲", "usage_state": "使用"},
                {"prop_id": "不存在的道具", "holder": "甲", "visibility": "清晰"},
                {"prop_id": "prop-009", "holder": "甲", "usage_state": "已收起"}
            ]
        });
        let issues = resolve_and_validate_block_gear(&mut blk, &styled);
        assert_eq!(blk["gear_states"][0]["prop_id"], "prop-001");
        assert!(issues.iter().any(|i| i["kind"] == "missing_active_gear_ref" && i["prop_id"] == "prop-001"));
        assert!(issues.iter().any(|i| i["kind"] == "ambiguous_gear_prop" && i["gear_key"] == "铁钥匙"));
        assert!(issues.iter().any(|i| i["kind"] == "unresolved_gear_prop" && i["gear_key"] == "不存在的道具"));
        assert!(!issues.iter().any(|i| i["prop_id"] == "prop-009"));
    }

    #[test]
    fn height_does_not_define_custody() {
        let styled = json!({"prop_sheets":[{"asset_id":"prop-008","name":"提灯"}]});
        for (state, conflict) in [
            ("被拉起悬空", false), ("suspended above the step", false),
            ("悬空后脱手", true), ("detached and suspended", true), ("已经坠落", true),
        ] {
            let mut block = json!({"referenced_assets":["@drama{prop-008:提灯}"],
                "gear_states":[{"prop_id":"prop-008","holder":"乙","attachment":"五指扣住灯柄","physical_state":state}]});
            let issues = resolve_and_validate_block_gear(&mut block, &styled);
            assert_eq!(issues.iter().any(|i| i["kind"] == "gear_state_contradiction"), conflict, "{state}");
        }
    }

    #[test]
    fn test_detects_holder_vs_dropped_contradiction() {
        let styled = json!({ "prop_sheets": [{"asset_id": "prop-001", "name": "透明盒"}] });
        let mut blk = json!({
            "row_id": "s2", "referenced_assets": ["@drama{prop-001:透明盒}"],
            "gear_states": [{"prop_id": "prop-001", "holder": "甲", "attachment": "挂带松脱", "usage_state": "锁断后下落"}]
        });
        let issues = resolve_and_validate_block_gear(&mut blk, &styled);
        assert!(issues.iter().any(|i| i["kind"] == "gear_state_contradiction"));
    }
}

#[cfg(test)]
#[test]
fn relay_only_carries_equipment_still_present_on_exit() {
    let mut ep = json!({"video_15s_blocks":[
        {"row_id":"a","gear_states":[
            {"prop_id":"prop-001","holder":"甲","usage_state":"使用后随甲撤离"},
            {"prop_id":"prop-002","holder":"乙","usage_state":"未随乙撤离"},
            {"prop_id":"prop-003","holder":"乙","usage_state":"展示后随乙离场","exit_visibility":"offscreen"},
            {"prop_id":"prop-004","holder":"甲","usage_state":"交给乙","transferred_to":"乙"}],
         "exit_state":{"characters":["甲撤离","乙留在原地"]}},
        {"row_id":"b","continuity_mode":"continue_tail","relay_from_block_index":1,
         "exit_state":{"characters":["乙离场"],"weapons_props":["包随乙离场"]}},
        {"row_id":"c","continuity_mode":"continue_tail","relay_from_block_index":2},
        {"row_id":"d","continuity_mode":"continue_tail","relay_from_block_index":1,"gear_states":[]}
    ]});
    super::director_plan::lint_and_enrich_episode_blocks(&mut ep,None);
    let b = &ep["video_15s_blocks"];
    assert_eq!(filter_active_gear_states(&b[0]["gear_states"]).len(),4);
    assert_eq!(active_gear_prop_ids(&b[1]["gear_states"]),["prop-002","prop-004"]);
    assert_eq!(b[3]["gear_states"],json!([]));
}
