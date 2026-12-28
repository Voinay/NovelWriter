//! 固定连接和有明确落点的短程移动。距离或高度矛盾仍由上层独立检查。
use super::contains_any;

/// 已有结构件明确跨接两个节点时，无需演员另做接近动作。否定、断开或缺少端点仍需审查。
pub(super) fn fixed_link(a: &str, b: &str, range: &str, path: &str) -> bool {
    use regex::Regex;
    use std::sync::LazyLock;
    static NODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_-]+").unwrap());
    let has_node_in = |step: &str, id: &str| NODE.find_iter(step).any(|m| m.as_str() == id);
    let has_node = |id: &str| has_node_in(path, id);
    let denied = [
        "未",
        "没",
        "不",
        "无",
        "并非",
        "断",
        "脱",
        "分离",
        "松开",
        "解除",
        "拟",
        "准备",
        "not ",
        "without ",
        "never ",
        "broken",
        "detached",
        "disconnected",
    ];
    let denied_path = path.split(['→', '。', '；']).any(|step| {
        contains_any(
            step,
            &[
                "断开",
                "松脱",
                "断裂",
                "脱离",
                "解除",
                "disconnected",
                "detached",
                "broken",
            ],
        ) || ((has_node_in(step, a) || has_node_in(step, b)) && contains_any(step, &denied))
    });
    has_node(a)
        && has_node(b)
        && !contains_any(range, &denied)
        && !denied_path
        && [
            "锁扣", "卡扣", "螺栓", "缆", "链", "绳", "锚", "支架", "导轨", "索", "cable", "chain",
            "rope", "bolt", "anchor",
        ]
        .iter()
        .any(|part| contains_any(range, &[part]) && contains_any(path, &[part]))
        && contains_any(
            range,
            &[
                "相连",
                "固接",
                "锚固",
                "固定在",
                "anchored to",
                "attached to",
            ],
        )
        && contains_any(
            path,
            &[
                "垂下至",
                "系在",
                "挂在",
                "延伸至",
                "固定于",
                "锚定在",
                "锁接",
                "fastened to",
                "runs from",
                "extends to",
            ],
        )
}

#[test]
fn fixed_links_require_both_endpoints_and_positive_connection() {
    use super::check_spatial_contradictions;
    use serde_json::json;
    let check = |range: &str, traj: &str| {
        let s = json!({"actor_node":"A1","target_node":"B2","interaction_range":range,"trajectory":traj,"contact_possible":true});
        check_spatial_contradictions(&[s], &[])
    };
    let path = "A1平台→钢缆延伸至B2锚点";
    assert!(check("钢缆相连", path).is_empty());
    for (range, p) in [
        ("钢缆未相连", path),
        ("钢缆相连", "A10平台→钢缆延伸至B2锚点"),
        ("钢缆相连", "A1平台→钢缆延伸至B2锚点又断开"),
        ("钢缆相连", "A1平台→望向B2锚点"),
        ("两人相连", path),
    ] {
        assert!(!check(range, p).is_empty(), "{range} {p}");
    }
}

/// 短程移动须明确到达目标。只认同一动作或紧接的落点，不从远处描述推断接触。
pub(super) fn reaches_named_target(path: &str, target: &str) -> bool {
    if target == "目标" || target.trim().is_empty() {
        return false;
    }
    let mut prev = "";
    for phase in path.split(['→', '，', ',']).map(str::trim) {
        if contains_any(
            phase,
            &[
                "未",
                "没",
                "不",
                "无法",
                "失败",
                "落空",
                "差点",
                "准备",
                "尝试",
                "想要",
                "试图",
                "几乎",
                "即将",
                "仍有",
                "隔着",
                "够不到",
                "。",
                "；",
            ],
        ) {
            prev = "";
            continue;
        }
        if let Some((before, after)) = phase.split_once(target) {
            let rolled = before == "停在"
                && contains_any(prev, &["滚", "滑行", "滑出", "滑动", "滑向", "滑过"]);
            let landed = matches!(before, "落" | "落上" | "落至" | "落到" | "落在" | "落入")
                && contains_any(prev, &["蹬地", "跃起", "起跳", "腾起", "跳起", "蹦起"]);
            let leaned =
                before.ends_with("轻靠") && contains_any(prev, &["微侧", "侧身", "倾身", "侧倾"]);
            if ((rolled || landed) && after.is_empty())
                || (leaned && matches!(after, "" | "左侧" | "右侧" | "肩侧"))
            {
                return true;
            }
        }
        prev = phase;
    }
    false
}

#[test]
fn named_destination_needs_an_adjacent_positive_movement() {
    for s in [
        "向前滑行→停在平台",
        "蹬地跃起→落平台",
        "向右微侧→肩膀轻靠平台",
    ] {
        assert!(reaches_named_target(s, "平台"));
        assert!(!reaches_named_target(s, "窗台"));
    }
    for s in [
        "没有起跳→落平台",
        "向前滑行→并未停在平台",
        "蹬地跃起→另一人落平台",
        "蹬地跃起→停顿→落平台",
        "向前滑行→停在平台前方",
    ] {
        assert!(!reaches_named_target(s, "平台"), "{s}");
    }
}
