//! 角色和道具共用一份身份判定。只过滤新增候选，不删除旧资产、不重写已有 ID。
use serde_json::{json, Value};
use std::collections::HashSet;

fn named(card: &Value, name: &str) -> bool {
    std::iter::once(&card["name"])
        .chain(card["aliases"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .any(|s| s.trim() == name)
}

// 旧卡经常缺少器物标志。要求两份描述共享足够长、连续且具体的外观片段。
fn shared_appearance(a: &str, b: &str) -> bool {
    let terms = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<Vec<_>>();
    let (a, b) = (terms(a), terms(b));
    let width = if a.iter().any(|c| ('一'..='鿿').contains(c)) {
        10
    } else {
        24
    };
    let spans: HashSet<_> = a.windows(width).collect();
    b.windows(width).any(|w| spans.contains(w))
}

/// 只认唯一全名或别名，并要求器物身份或外观佐证。同名武器和独立形态保留给人工复核。
pub(super) fn matching_character<'a>(chars: &'a [Value], prop: &Value, name: &str) -> Option<&'a Value> {
    let name = name.trim();
    if name.is_empty()
        || prop["is_weapon"] == true
        || prop["is_hero_product"] == true
        || prop["state_variants"].as_array().is_some_and(|a| !a.is_empty())
    {
        return None;
    }
    let mut hits = chars.iter().filter(|c| named(c, name));
    let c = hits.next()?;
    if hits.next().is_some() || c["name"].as_str()?.trim().is_empty() {
        return None;
    }
    let desc = prop["description"].as_str().unwrap_or_default();
    let looks = c["appearance"].as_str().unwrap_or_default();
    (shared_appearance(looks, desc)
        || (c["is_object_speaker"] == true
            && (looks.is_empty() || desc.is_empty() || looks.contains(desc) || desc.contains(looks))))
    .then_some(c)
}

/// 新增道具若与角色重复，出场账本只保留角色身份。已有独立道具及未决同名项保持原样。
pub(super) fn reconcile_roster(delta: &mut Value, chars: &[Value], props: &[Value]) {
    let mut names = Vec::new();
    let mut actors = Vec::new();
    for p in delta["new_props"].as_array().into_iter().flatten() {
        for n in p["name"]
            .as_str()
            .unwrap_or_default()
            .split(['／', '/'])
            .map(str::trim)
        {
            if props.iter().any(|existing| named(existing, n)) {
                continue;
            }
            if let Some(c) = matching_character(chars, p, n) {
                names.push(n.to_string());
                actors.push(c["name"].clone());
            }
        }
    }
    if names.is_empty() {
        return;
    }
    if let Some(arr) = delta.get_mut("present_prop_names").and_then(Value::as_array_mut) {
        arr.retain(|v| !v.as_str().is_some_and(|s| names.iter().any(|n| n == s.trim())));
    }
    if !delta["present_character_names"].is_array() {
        delta["present_character_names"] = json!([]);
    }
    if let Some(arr) = delta["present_character_names"].as_array_mut() {
        for name in actors {
            if !arr.contains(&name) {
                arr.push(name);
            }
        }
    }
}

/// 旧项目保留原卡，实际使用的冲突引用进入质量复核，不能自动拿角色图顶替道具图。
pub(super) fn legacy_conflicts(ep: &Value, styled: &Value) -> Vec<Value> {
    let mut issues = Vec::new();
    let Some(chars) = styled["character_sheets"].as_array() else {
        return issues;
    };
    for p in styled["prop_sheets"].as_array().into_iter().flatten() {
        let Some(id) = p["asset_id"].as_str() else {
            continue;
        };
        let Some(c) = matching_character(chars, p, p["name"].as_str().unwrap_or_default()) else {
            continue;
        };
        let keys: Vec<_> = ep["video_15s_blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| {
                b["referenced_assets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .any(|r| {
                        r.strip_prefix("@drama{")
                            .and_then(|s| s.strip_suffix('}'))
                            .and_then(|s| s.split(':').next())
                            == Some(id)
                    })
            })
            .map(|b| &b["row_id"])
            .collect();
        if !keys.is_empty() {
            issues.push(json!({"kind":"character_prop_collision","block_keys":keys,
                "prop_id":id,"character_id":c["asset_id"],
                "message":format!("{} 与 {id} 可能是同一主体，请核对角色与道具图后再绑定",c["asset_id"].as_str().unwrap_or_default())}));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_name_needs_visual_evidence_and_unique_character() {
        let actor = json!({"asset_id":"char-003","name":"小弦","aliases":["报时鸟"],"appearance":"蓝釉木鸟，左翼嵌两颗琥珀与白色瓷片。"});
        let prop = json!({"asset_id":"prop-022","name":"报时鸟","description":"掌心大的木鸟，左翼嵌两颗琥珀与白色瓷片，能发声。"});
        let cast = std::slice::from_ref(&actor);
        let mut delta = json!({"new_props":[prop],"present_prop_names":["报时鸟","挂钟"]});
        reconcile_roster(&mut delta, cast, &[]);
        assert_eq!(delta["present_character_names"], json!(["小弦"]));
        assert_eq!(delta["present_prop_names"], json!(["挂钟"]));
        assert!(matching_character(cast, &prop, "小弦的鸟笼").is_none());
        assert!(matching_character(cast, &json!({"description":"普通金属徽章"}), "小弦").is_none());
        assert!(matching_character(&[actor.clone(), actor.clone()], &prop, "报时鸟").is_none());
        let ep = json!({"video_15s_blocks":[{"row_id":"a","referenced_assets":["@drama{prop-022:报时鸟}"]},{"row_id":"b","referenced_assets":["@drama{prop-0221}"]}]});
        let mut product = prop.clone();
        product["is_hero_product"] = json!(true);
        assert!(matching_character(cast, &product, "报时鸟").is_none());
        let old = json!({"character_sheets":cast,"prop_sheets":[prop]});
        assert_eq!(legacy_conflicts(&ep, &old)[0]["block_keys"], json!(["a"]));
        assert_eq!(old["prop_sheets"][0]["asset_id"], "prop-022");
    }
}

#[cfg(test)]
#[test]
fn passive_equipment_does_not_join_cast_or_duplicate_props() {
    let mut d = json!({"present_character_names":["记录员","报时钟","刻纹怀表","木偶"],
        "new_characters":[{"name":"记录员","gender_age":"不详","is_object_speaker":false},
          {"name":"报时钟","is_object_speaker":true,"role":"会说话的随身物件"},
          {"name":"刻纹怀表","gender_age":"不适用（非说话器物）","appearance":"黄铜表壳","is_object_speaker":false},
          {"name":"木偶","gender_age":"非人类","role":"无台词，自主行动","is_object_speaker":false}]});
    route_passive_props(&mut d, &[], &[]);
    assert_eq!(d["new_characters"].as_array().unwrap().len(), 3);
    assert_eq!(d["present_character_names"], json!(["记录员", "报时钟", "木偶"]));
    assert_eq!(d["present_prop_names"], json!(["刻纹怀表"]));
    assert_eq!(d["new_props"][0]["description"], "黄铜表壳");
    assert!(super::asset_dedup::should_admit_prop(&d["new_props"][0]));
    d["new_characters"] = json!([{"name":"刻纹怀表","entity_kind":"prop","is_object_speaker":false}]);
    route_passive_props(&mut d, &[], &[]);
    assert_eq!(d["new_props"].as_array().unwrap().len(), 1);
    assert_eq!(d["present_prop_names"].as_array().unwrap().len(), 1);
}

fn passive_object(card: &Value) -> bool {
    if card["is_object_speaker"] == true || card["has_agency"] == true {
        return false;
    }
    let label = card["gender_age"].as_str().unwrap_or("").to_lowercase();
    let role = card["role"].as_str().unwrap_or("");
    if [
        "自主行动",
        "独立行动",
        "拟人角色",
        "器物角色",
        "有台词",
        "开口说话的角色",
    ]
    .iter()
    .any(|word| role.contains(word))
    {
        return false;
    }
    if matches!(
        card["entity_kind"].as_str(),
        Some("character" | "person" | "creature" | "object_actor")
    ) {
        return false;
    }
    matches!(
        card["entity_kind"].as_str(),
        Some("prop" | "equipment" | "passive_object")
    ) || [
        "非说话器物",
        "不发声器物",
        "非角色道具",
        "无自主行为的物件",
        "inanimate object",
        "non-speaking prop",
    ]
    .iter()
    .any(|word| label.contains(word))
        || (card["is_object_speaker"] == false
            && label.contains("不适用")
            && ["随身物件", "随身装备", "佩戴物", "被动道具"]
                .iter()
                .any(|word| role.contains(word)))
}

/// 在分配角色 ID 和音色前纠正明确的被动物件。既有角色、同名歧义和有自主行动者不迁移。
pub(super) fn route_passive_props(delta: &mut Value, chars: &[Value], props: &[Value]) {
    let Some(candidates) = delta.get_mut("new_characters").and_then(Value::as_array_mut) else {
        return;
    };
    let mut protected: Vec<_> = chars.iter().collect();
    let input = std::mem::take(candidates);
    protected.extend(input.iter().filter(|v| !passive_object(v)));
    let mut moves = Vec::new();
    for card in &input {
        let name = card["name"].as_str().unwrap_or("").trim();
        if name.is_empty() || !passive_object(card) || protected.iter().any(|c| named(c, name)) {
            candidates.push(card.clone());
            continue;
        }
        moves.push((name, card));
    }
    for (name, card) in moves {
        if let Some(cast) = delta["present_character_names"].as_array_mut() {
            cast.retain(|v| v.as_str().map(str::trim) != Some(name));
        }
        let existing = props
            .iter()
            .chain(delta["new_props"].as_array().into_iter().flatten())
            .find(|p| named(p, name));
        let canonical = existing
            .and_then(|p| p["name"].as_str())
            .unwrap_or(name)
            .to_string();
        if existing.is_none() {
            let mut prop = json!({"name":name,"description":card["description"].as_str().filter(|s|!s.is_empty()).or_else(||card["appearance"].as_str()).unwrap_or_default()});
            for k in [
                "aliases",
                "is_recurring",
                "importance",
                "scale_cm_note",
                "owner_name",
                "is_weapon",
                "placement",
                "anchored_scene_name",
            ] {
                if let Some(v) = card.get(k) {
                    prop[k] = v.clone();
                }
            }
            if !delta["new_props"].is_array() {
                delta["new_props"] = json!([]);
            }
            if let Some(arr) = delta["new_props"].as_array_mut() {
                arr.push(prop);
            }
        }
        if !delta["present_prop_names"].is_array() {
            delta["present_prop_names"] = json!([]);
        }
        if let Some(arr) = delta["present_prop_names"].as_array_mut() {
            if !arr.iter().any(|v| v.as_str() == Some(&canonical)) {
                arr.push(json!(canonical));
            }
        }
    }
}
