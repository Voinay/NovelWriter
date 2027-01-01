//! 区分同时持有、状态变化和否定描述。只从明确的终态生成接力信息。
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

fn value<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or("").trim()
}

fn detached(text: &str) -> bool {
    static TERM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)脱手|脱落|松脱|下落|坠落|掉下|\b(?:dropped|detached|falling)\b").unwrap()
    });
    static NEG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:(?:没有|并非|不|未|无|避免|防止|尚未)(?:再|曾|发生|会|能|让)?\s*|\b(?:not|never|without|no|isn't|hasn't|won't)\s+(?:being\s+|been\s+|yet\s+)?)$"
    ).unwrap()
    });
    TERM.find_iter(text)
        .any(|m| !NEG.is_match(&text[..m.start()]))
}

fn nobody(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "" | "none" | "nobody" | "unheld" | "无人" | "无" | "无人持有"
    )
}

/// 新稿的 exit_holder/exit_physical_state 同属末态。旧稿只在持有与动作两栏都明确发生转移时区分先后。
pub(super) fn contradicts(item: &Value) -> bool {
    let holder = value(item, "holder");
    let end = value(item, "exit_holder");
    let state = value(item, "exit_physical_state");
    let last = if end.is_empty() { holder } else { end };
    if nobody(last) {
        return false;
    }
    if !state.is_empty() {
        return detached(state);
    }
    let fields = ["attachment", "usage_state", "physical_state"].map(|k| value(item, k));
    if !fields.iter().any(|s| detached(s)) {
        return false;
    }
    let change = |s: &str| {
        ["→", "->", "到", "移至", "转交给", " to "]
            .iter()
            .any(|sep| {
                s.split_once(sep).is_some_and(|(a, b)| {
                    !a.trim().is_empty() && !b.trim().is_empty() && a.trim() != b.trim()
                })
            })
    };
    let distinct = !end.is_empty()
        && !value(item, "entry_holder").is_empty()
        && end != value(item, "entry_holder");
    !((distinct || (end.is_empty() && change(holder))) && fields.iter().any(|s| change(s)))
}

/// 显式交接只传结果，避免把开场持有人和已完成的交接动作带到下一任务。
pub(super) fn relay(mut item: Value) -> Value {
    let Some(obj) = item.as_object_mut() else {
        return item;
    };
    obj.remove("entry_holder");
    let end = obj.remove("exit_holder");
    let state = obj.remove("exit_physical_state");
    if end.is_some() || state.is_some() {
        for key in [
            "transferred_to",
            "attachment",
            "usage_state",
            "physical_state",
        ] {
            obj.remove(key);
        }
        if let Some(v) = end {
            obj.insert("holder".into(), v);
        }
        if let Some(v) = state {
            obj.insert("physical_state".into(), v);
        }
    }
    item
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::drama::{continuity, director_payload};

    #[test]
    fn old_transitions_negation_and_real_conflicts() {
        for (holder, action, bad) in [
            ("雨桐", "镜片未脱落", false),
            ("左手", "扣住不再下落", false),
            ("左手", "not detached", false),
            ("甲", "not dropped but falling", true),
            ("甲", "未松脱，随后坠落", true),
            ("甲", "悬空后脱手", true),
            ("甲到地面", "从手中到坠落", false),
            ("甲到乙", "脱手", true),
            ("甲", "先悬空到坠落", true),
            ("none", "dropped", false),
        ] {
            let v = json!({"holder":holder,"physical_state":action});
            assert_eq!(custody::contradicts(&v), bad, "{v}");
        }
    }

    #[test]
    fn explicit_end_survives_relay_without_replaying_handoff() {
        let mut block = json!({"gear_states":[{"prop_id":"prop-010","instance_id":"red","entry_holder":"丙",
            "holder":"丙","physical_state":"脱手后接住","exit_holder":"丁","exit_physical_state":"贴紧掌心"}]});
        assert!(!custody::contradicts(&block["gear_states"][0]));
        let next = relay_gear_states(&block);
        assert_eq!(
            next[0],
            json!({"prop_id":"prop-010","instance_id":"red","holder":"丁","physical_state":"贴紧掌心"})
        );
        block["gear_states"][0]["exit_physical_state"] = json!("正在坠落");
        assert!(custody::contradicts(&block["gear_states"][0]));
        block["gear_states"][0]["exit_holder"] = json!("none");
        assert!(!custody::contradicts(&block["gear_states"][0]));
    }

    #[test]
    fn uncertain_asset_never_falls_back_to_a_similar_name() {
        let assets = json!({"prop_sheets":[{"asset_id":"prop-002","name":"帆布包","aliases":["包"]},
                                        {"asset_id":"prop-003","name":"皮包","aliases":["包"]}]});
        let mut plan = json!({"block_blueprints":[{"gear_states":[{"name":"包"},{"name":"皮包(第二件)"},{"prop_id":"prop-400","name":"皮包"},{"name":"皮包","instance_id":"备用"}]}]});
        bind_assets(&mut plan, &assets);
        let block = &mut plan["block_blueprints"][0];
        assert_eq!(
            active_gear_prop_ids(&block["gear_states"]),
            ["prop-400", "prop-003"]
        );
        let issues = resolve_and_validate_block_gear(block, &assets);
        assert_eq!(issues[0]["kind"], "ambiguous_gear_prop");
        assert_eq!(issues[1]["kind"], "unresolved_gear_prop");
        assert_eq!(issues[2]["kind"], "unresolved_gear_prop");
    }

    #[test]
    fn split_keeps_instances_and_translation_shares_one_image() {
        let gear = json!([{"prop_id":"prop-011","instance_id":"wet"},{"prop_id":"prop-011","instance_id":"dry"}]);
        let mut block = json!({"gear_states":[gear[0]],"source_gear_indices":[1,2]});
        continuity::project_source(&mut block, &json!({"gear_states":gear}), true);
        assert_eq!(block["gear_states"], gear);
        let mut ep = json!({"video_15s_blocks":[block]});
        let assets =
            json!({"prop_sheets":[{"asset_id":"prop-011","name":"木碗","aliases":["木钵"]}]});
        ep["video_15s_blocks"][0]["gear_states"][1]["prop_id"] = json!("木钵");
        bind_assets(&mut ep, &assets);
        let b = &mut ep["video_15s_blocks"][0];
        let payload = director_payload::task(0, b);
        assert_eq!(payload["active_gear_states"][1]["prop_id"], "prop-011");
        assert_eq!(payload["active_gear_states"][1]["instance_id"], "dry");
        assert_eq!(active_gear_prop_ids(&b["gear_states"]), ["prop-011"]);
        assert!(resolve_and_validate_block_gear(b, &assets)
            .iter()
            .any(|i| i["kind"] == "missing_active_gear_ref"));
        b["referenced_assets"] = json!(["@drama{prop-011:木碗}"]);
        assert!(resolve_and_validate_block_gear(b, &assets).is_empty());
    }
}
