//! 空间矛盾按单条交互和参与者判定。证据不足时给审读提示，不计入确定性矛盾。
use super::spatial_evidence::{
    has_path, observe, reachable_offset, separation, trajectory, Separation,
};
use serde_json::Value;

/// 缺少非接触说明不能独立把镜头推至过载。
pub(super) fn weight(code: &str) -> u32 {
    if code.starts_with("spatial_contact_unconfirmed:") {
        0
    } else {
        2
    }
}

fn contains_any(text: &str, terms: &[&str]) -> bool {
    let low = text.to_ascii_lowercase();
    terms.iter().any(|t| low.contains(t) || text.contains(t))
}

fn subject_matches_participant(motion_subject: &str, participant: &str) -> bool {
    let (ms, p) = (motion_subject.trim(), participant.trim());
    !ms.is_empty()
        && !p.is_empty()
        && (ms == p || ms.split(['、', ',', '，']).any(|s| s.trim() == p))
}

mod connection;

/// 按具体参与者独立执行确定性空间与动作可达性检查（不拼接无关角色运动）。
pub fn check_spatial_contradictions(spatial: &[Value], motions: &[Value]) -> Vec<(String, String)> {
    let mut hits: Vec<(String, String)> = Vec::new();
    let diff_elev = [
        "above",
        "below",
        "upper",
        "lower",
        "different_level",
        "高处",
        "上方",
        "下方",
        "二楼",
        "一楼",
        "三楼",
        "楼上",
        "楼下",
        "桥上",
        "桥下",
        "高台",
        "地面",
    ];
    let close_range = [
        "arm_reach",
        "within_arm_reach",
        "hand_contact",
        "melee",
        "touch",
        "接触",
        "抓握",
        "近身",
        "臂展",
        "一刀可及",
    ];
    let far_range = [
        "distant",
        "far",
        "out_of_reach",
        "across_room",
        "远处",
        "隔远",
        "够不到",
    ];
    let vertical_path = [
        "drop",
        "fall",
        "climb",
        "jump",
        "descend",
        "rise",
        "throw",
        "swing",
        "lower",
        "reach down",
        "下坠",
        "坠落",
        "攀爬",
        "跳",
        "抛",
        "垂落",
        "拉起",
        "翻上",
        "弹起",
        "跃起",
        "腾起",
    ];
    let path_verbs = [
        "approach",
        "close",
        "run",
        "sprint",
        "stride",
        "walk",
        "rush",
        "lunge",
        "cross",
        "reach",
        "jump",
        "climb",
        "drop",
        "fall",
        "throw",
        "fire",
        "shoot",
        "slash",
        "sweep",
        "swing",
        "接近",
        "靠近",
        "探近",
        "进到",
        "靠拢",
        "贴近",
        "摆腿到",
        "move closer",
        "走",
        "跑",
        "冲",
        "跨",
        "跨越",
        "够",
        "跳",
        "爬",
        "坠",
        "抛",
        "射",
        "挥",
        "扫",
        "撩",
        "砸",
        "踢",
        "递",
        "接住",
        "接过",
    ];
    // “起跳”仅证明离开支点，“抛物线”不是抛掷动作。单独出现时不足以解释远距接触。
    let crosses_distance = |text: &str| {
        let movement = text.replace("抛物线", " ").replace("起跳", " ");
        has_path(&movement, &path_verbs)
    };
    let behind_terms = ["behind", "rear", "后方", "身后", "背后"];
    let overtake_terms = [
        "overtake",
        "overtakes",
        "surge past",
        "surges past",
        "run past",
        "runs past",
        "sprint past",
        "sprints past",
        "charge past",
        "charges past",
        "越过",
        "冲过",
        "超过",
    ];
    let bridge_terms = [
        "turn",
        "catch up",
        "pass around",
        "intercept",
        "转身",
        "追上",
        "折返",
        "绕",
    ];

    for si in spatial {
        let actor = si.get("actor").and_then(Value::as_str).unwrap_or("主体");
        let target = si.get("target").and_then(Value::as_str).unwrap_or("目标");
        let elev = si
            .get("elevation_relation")
            .and_then(Value::as_str)
            .unwrap_or("");
        let range = si
            .get("interaction_range")
            .and_then(Value::as_str)
            .unwrap_or("");
        let rel = si
            .get("relative_position")
            .and_then(Value::as_str)
            .unwrap_or("");
        let traj = trajectory(si);
        let contact_ok = si.get("contact_possible").and_then(Value::as_bool);
        let a_node = si
            .get("actor_node")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let t_node = si
            .get("target_node")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();

        // 仅汇总当前交互参与者（actor 或 target）自己的动作描述
        let own_motion_blob: String = motions
            .iter()
            .filter(|m| {
                let ms = m.get("subject").and_then(Value::as_str).unwrap_or("");
                (si["actor"].is_string() && subject_matches_participant(ms, actor))
                    || (si["target"].is_string() && subject_matches_participant(ms, target))
            })
            .map(|m| {
                format!(
                    "{} {} {}",
                    m.get("direction").and_then(Value::as_str).unwrap_or(""),
                    m.get("intent").and_then(Value::as_str).unwrap_or(""),
                    m.get("follow_through")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join(" ");

        if contact_ok == Some(false) {
            match separation(traj, range, rel) {
                Separation::Contradicted => hits.push((
                    format!("spatial_reachability_warning:{actor}->{target}"),
                    format!(
                        "{actor} 与 {target} 标注不接触，但轨迹含接触动作，请核对受力方式及先后。"
                    ),
                )),
                Separation::Unclear => hits.push((
                    format!("spatial_contact_unconfirmed:{actor}->{target}"),
                    format!(
                        "{actor} 与 {target} 未说明是否保持间隔，请核对视线、隔空作用或实际接触。"
                    ),
                )),
                Separation::Expected => {}
            }
        }
        let path = observe(traj);
        if contact_ok != Some(false)
            && contains_any(elev, &diff_elev)
            && contains_any(range, &close_range)
            && !path.carried
            && !reachable_offset(elev, range, traj, path.local)
            && !has_path(traj, &vertical_path)
            && !has_path(&own_motion_blob, &vertical_path)
        {
            hits.push((
                format!("spatial_elevation_mismatch:{actor}->{target}"),
                format!("{actor} 与 {target} 存在高低差({elev})却标近距接触({range})且缺垂直轨迹"),
            ));
        }
        let distant = contains_any(range, &far_range);
        if distant
            && contact_ok == Some(true)
            && !crosses_distance(traj)
            && !crosses_distance(&own_motion_blob)
        {
            hits.push((
                format!("spatial_distant_contact:{actor}->{target}"),
                format!("{actor} 与 {target} 标记远距({range})却直接接触且缺接近/远程轨迹"),
            ));
        }
        if !a_node.is_empty()
            && !t_node.is_empty()
            && a_node != t_node
            && contact_ok == Some(true)
            && !has_path(traj, &path_verbs)
            && (distant
                || !(path.local
                    || connection::fixed_link(a_node, t_node, range, traj)
                    || connection::reaches_named_target(traj, target)))
        {
            hits.push((format!("spatial_node_disconnected:{a_node}->{t_node}"), format!("{actor}({a_node}) 与 {target}({t_node}) 节点不同，trajectory 未说明有效位移/接近/接触/远程作用")));
        }
        if contains_any(rel, &behind_terms)
            && (contains_any(traj, &overtake_terms)
                || contains_any(&own_motion_blob, &overtake_terms))
            && !contains_any(traj, &bridge_terms)
            && !contains_any(&own_motion_blob, &bridge_terms)
        {
            hits.push((
                format!("spatial_behind_overtake_conflict:{actor}->{target}"),
                format!("{actor} 与 {target} 相对为后方({rel})却直接冲过/越过且缺折返或追上过程"),
            ));
        }
    }
    hits
}
