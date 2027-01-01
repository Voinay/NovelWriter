//! 在最终参考核验中区分持有与入画。只读证据，不移除已绑定的参考，不改后续接力状态。
use super::*;
use regex::Regex;
use std::sync::LazyLock;

/// 同一唯一道具同时有藏放位置、未取用状态、入场佐证，且逐镜无相反证据，才可免当前镜的视觉引用。
pub(super) fn off_camera(block: &Value, props: &[Value], id: &str) -> bool {
    static STOWED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(藏在|藏于|收在|收于|放在|装在)([\p{Han}]{1,12}(?:内|里|中))$").unwrap()
    });
    if !block["camera_shots"]
        .as_array()
        .is_some_and(|s| !s.is_empty() && s.iter().all(|t| t["visible"].is_array()))
    {
        return false;
    }
    let mut matches = block["gear_states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["prop_id"] == id);
    let Some(gear) = matches.next() else {
        return false;
    };
    if matches.next().is_some()
        || [
            "visibility",
            "entry_visibility",
            "exit_visibility",
            "exit_physical_state",
            "usage_state",
            "exit_holder",
        ]
        .iter()
        .any(|k| gear.get(*k).is_some())
    {
        return false;
    }
    let state = gear["physical_state"].as_str().unwrap_or_default().trim();
    let place = gear["attachment"].as_str().unwrap_or_default().trim();
    if !matches!(
        state,
        "未取出" | "尚未取出" | "未拿出" | "未露出" | "全程未取出" | "全程未露出"
    ) {
        return false;
    }
    let Some(location) = STOWED.captures(place) else {
        return false;
    };
    let Some(prop) = props.iter().find(|p| p["asset_id"] == id) else {
        return false;
    };
    let Some(name) = prop["name"].as_str().filter(|s| !s.trim().is_empty()) else {
        return false;
    };
    if resolve_prop_registry_id(name, props).as_deref() != Ok(id) {
        return false;
    }
    let direct = format!("{name}{place}");
    let owned = gear["holder"]
        .as_str()
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .map(|holder| format!("{name}{}{holder}{}", &location[1], &location[2]));
    let entry = block["entry_state"]["weapons_props"].as_array();
    if !entry.is_some_and(|a| {
        a.iter().any(|s| {
            s.as_str()
                .map(str::trim)
                .is_some_and(|s| s == direct || owned.as_deref() == Some(s))
        })
    }) {
        return false;
    }
    let staged = [
        "camera_shots",
        "physical_events",
        "motion_designs",
        "spatial_interactions",
        "exit_state",
        "prompt",
    ]
    .map(|k| block[k].to_string())
    .join(" ");
    if staged.contains(id)
        || staged.contains(name)
        || prop["aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|s| !s.is_empty() && staged.contains(s))
    {
        return false;
    }
    let context = format!("{} {gear} {staged}", block["entry_state"]);
    ![
        "透明",
        "剖面",
        "透视",
        "显露",
        "露出一",
        "可见一",
        "取出来",
        "抽出",
        "伸出",
        "transparent",
        "see-through",
        "cutaway",
    ]
    .iter()
    .any(|s| context.contains(s))
}

#[test]
fn custody_is_not_an_automatic_reveal() {
    let props = [json!({"asset_id":"prop-017","name":"钥匙","aliases":["铜匙"]})];
    let draft = json!({"gear_states":[{"prop_id":"prop-017","attachment":"藏在外套里","physical_state":"未取出"}],
        "entry_state":{"weapons_props":["钥匙藏在外套里"]},"camera_shots":[{"visible":["侦探"],"frame":"她在等车"}]});
    let eligible = |v: &Value| off_camera(v, &props, "prop-017");
    assert!(eligible(&draft));
    let mut owned = draft.clone();
    owned["gear_states"][0]["holder"] = json!("乔");
    owned["entry_state"]["weapons_props"] = json!(["钥匙藏在乔外套里"]);
    assert!(eligible(&owned));
    owned["gear_states"][0]["holder"] = json!("云");
    assert!(!eligible(&owned));
    for (path, value) in [
        ("/camera_shots/0/visible", json!(["铜匙"])),
        ("/camera_shots/0/frame", json!("露出钥匙")),
        ("/entry_state/weapons_props", json!([])),
        ("/gear_states/0/physical_state", json!("握在手中")),
        ("/camera_shots/0/frame", json!("透明袋的特写")),
        ("/camera_shots", json!([])),
    ] {
        let mut v = draft.clone();
        *v.pointer_mut(path).unwrap() = value;
        assert!(!eligible(&v));
    }
    let mut visible = draft.clone();
    visible["gear_states"][0]["visibility"] = json!("visible");
    assert!(!eligible(&visible));
    let mut two = draft.clone();
    two["gear_states"]
        .as_array_mut()
        .unwrap()
        .push(draft["gear_states"][0].clone());
    assert!(!eligible(&two));
}
