//! 事件内动作变化和同一持有人的肢体占用。词表用于旧文本的保守估计，不改写原动作。
use super::{field, has, items};
use serde_json::Value;
use std::collections::HashSet;

fn explicit_steps(text: &str) -> usize {
    text.split('→')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>()
        .len()
}

/// 生产侧只根据显式步骤提升风险，旧格式动词估计仍只产生软提示。
pub(in crate::drama) fn dense_protected_chain(events: &[Value]) -> bool {
    events.iter().any(|ev| {
        ev["camera_cut_policy"] == "avoid_during_action"
            && explicit_steps(
                &field(ev, "description")
                    .to_ascii_lowercase()
                    .replace("->", "→"),
            ) >= 4
    })
}

/// 估算单个事件的可见动作数，重复的描述仅计算一次。
pub(super) fn chain_size(description: &str) -> usize {
    let text = description.to_ascii_lowercase().replace("->", "→");
    let steps = explicit_steps(&text);
    let groups: &[&[&str]] = &[
        &[
            "出袋",
            "探出",
            "钻出",
            "脱离",
            "蜷出",
            "取出",
            "抽出",
            "拽出",
            "拉出",
            "伸出",
            "爬出",
            "emerge",
            "climb out",
        ],
        &[
            "按下", "压低", "压住", "按住", "按压", "压稳", "摁住", "press", "brace",
        ],
        &[
            "露出", "显露", "打开", "开启", "揭开", "掀开", "expose", "reveal", "open ",
        ],
        &[
            "握住", "抓住", "抓紧", "捞起", "捞出", "接住", "grasp", "catch ", "grab ",
        ],
        &["松手", "松开", "放开", "脱手", "release", "let go"],
        &["递给", "交给", "交接", "换手", "handoff", "hand over"],
        &["爬上", "攀上", "翻上", "跃上", "crawl", "climb up"],
        &[
            "入袖",
            "钻入",
            "塞入",
            "滑入",
            "插入",
            "slip into",
            "insert into",
        ],
        &[
            "贴腕",
            "贴肤",
            "贴身",
            "系紧",
            "合扣",
            "卡紧",
            "贴合",
            "贴紧",
            "扣紧",
            "固定住",
            "fasten",
            "settle against",
        ],
        &["击中", "撞上", "撞向", "打偏", "击偏", "deflect", "strike "],
        &["横扫", "挥动", "挥出", "sweep "],
        &["弯腰", "伏低", "闪避", "躲开", "duck ", "dodge"],
        &["落地", "站稳", "踏稳", "稳住", "lands on", "regain balance"],
    ];
    steps.max(groups.iter().filter(|g| has(&text, g)).count())
}

/// 只交叉检查同一持有人的动作和活跃装备。以复核提示处理可行但未交代的夹持姿势。
pub(super) fn unsupported_grips(block: &Value) -> Vec<String> {
    let gear = crate::drama::asset_gear_policy::filter_active_gear_states(&block["gear_states"]);
    let mut actors = Vec::new();
    for m in items(block, "motion_designs") {
        let actor = field(m, "subject");
        if actor.is_empty() {
            continue;
        }
        let motion = ["contact_or_gap", "direction", "follow_through"]
            .map(|key| field(m, key))
            .join(" ")
            .to_ascii_lowercase();
        if !has(&motion, &["双手", "两手", "both hands", "two-handed"])
            || !has(
                &motion,
                &[
                    "扒",
                    "攀",
                    "抓",
                    "撑",
                    "拉",
                    "推",
                    "就位",
                    "双手就",
                    "两手就",
                    "悬挂",
                    "吊住",
                    "托起",
                    "抬起",
                    "举起",
                    "搬起",
                    "lift",
                    "hang",
                    "握",
                    "grip",
                    "grab",
                    "climb",
                    "brace",
                    "pull",
                    "push",
                ],
            )
        {
            continue;
        }
        let carried = |s: &str| {
            has(
                s,
                &[
                    "前臂夹",
                    "前臂压",
                    "臂弯抱",
                    "肘弯夹",
                    "手握着",
                    "手持",
                    "臂弯夹",
                    "怀抱",
                    "手提",
                    "手拿",
                    "单手持",
                    "左手持",
                    "右手持",
                    "手抱",
                    "手捧",
                    "手拎",
                    "handheld",
                    "hand-held",
                    "one hand",
                    "underarm",
                    "against the forearm",
                    "with her forearm",
                    "with his forearm",
                    "with their forearm",
                ],
            )
        };
        let secured = |s: &str| {
            has(
                s,
                &[
                    "放下",
                    "放入",
                    "收进",
                    "塞进",
                    "递给",
                    "交给",
                    "挂回",
                    "挂在",
                    "背到",
                    "背好",
                    "系紧",
                    "固定在",
                    "扣在",
                    "卡在",
                    "绑在",
                    "搁在",
                    "腾出",
                    "stow",
                    "hands free",
                    "secured by",
                    "strapped",
                    "hands off",
                    "sets down",
                ],
            )
        };
        if secured(&motion) {
            continue;
        }
        let occupied = carried(&motion)
            || gear
                .iter()
                .filter(|g| field(g, "holder") == actor)
                .any(|g| {
                    let detail = ["attachment", "usage_state", "physical_state"]
                        .map(|key| field(g, key))
                        .join(" ")
                        .to_ascii_lowercase();
                    let name = field(g, "name").to_ascii_lowercase();
                    carried(&detail)
                        && !secured(&detail)
                        && (name.is_empty() || !motion.contains(&name))
                });
        if occupied && !actors.iter().any(|s| s == actor) {
            actors.push(actor.to_owned());
        }
    }
    actors
}

/// 只提示正文与元数据共同明确的极短换手窗口。四分之一秒是复核阈值，不是动作时长下限。
pub(super) fn handoff_window(block: &Value, body: &str) -> Option<(f64, f64)> {
    use regex::Regex;
    use std::sync::LazyLock;
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([0-9]+(?:\.[0-9]+)?)\s*(?:秒|s\b)").unwrap());
    static TRANSFER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"\b(?:changes? hands|switch(?:es)? hands|takes? (?:the |its )?weight|transfers? (?:the )?(?:load|weight)|free(?:s|ing)? (?:his|her|their) (?:left |right )?hand)\b|换手|腾出[左右]?手|接替承重|转交[左右]手"
    ).unwrap()
    });
    let cuts = items(block, "camera_cut_points");
    if cuts.is_empty() {
        return None;
    }
    let text = body.to_ascii_lowercase();
    let mut previous = None;
    for cap in TIME.captures_iter(&text) {
        let mark = cap.get(0)?;
        let t = cap[1].parse::<f64>().ok()?;
        if let Some((start, pos)) = previous {
            let tail = text[mark.end()..].trim_start_matches([' ', '，', ',']);
            if t > start
                && t - start <= 0.25
                && (tail.starts_with("cut") || tail.starts_with('切'))
                && cuts.iter().any(|v| v.as_f64() == Some(t))
                && items(block, "physical_events")
                    .iter()
                    .any(|v| v["end_sec"].as_f64() == Some(start))
                && TRANSFER.is_match(&text[pos..mark.start()])
            {
                return Some((start, t));
            }
        }
        previous = Some((t, mark.end()));
    }
    None
}

/// 只检查明确的手侧在动作正文中是否完全消失，不把对白和画面方位当作持物证据。
pub(super) fn review_hands(
    block: &Value,
    body: &str,
    factors: &mut Vec<String>,
    tips: &mut Vec<String>,
) -> u32 {
    use regex::Regex;
    use std::sync::LazyLock;
    if body.trim().is_empty() {
        return 0;
    }
    static SPEECH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<d>.*?</d>").unwrap());
    static LEFT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)左(?:手|指|掌)|\bleft[ -](?:hands?|palms?|fingers?|fingertips?|thumbs?)\b")
            .unwrap()
    });
    static RIGHT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)右(?:手|指|掌)|\bright[ -](?:hands?|palms?|fingers?|fingertips?|thumbs?)\b",
        )
        .unwrap()
    });
    let visible = SPEECH.replace_all(body, " ");
    let contacts = items(block, "motion_designs")
        .iter()
        .map(|m| field(m, "contact_or_gap"))
        .chain(
            items(&block["entry_state"], "weapons_props")
                .iter()
                .filter_map(Value::as_str),
        )
        .collect::<Vec<_>>()
        .join(" ");
    let mut missing = false;
    for (id, side, pattern) in [("left", "左手", &*LEFT), ("right", "右手", &*RIGHT)] {
        if pattern.is_match(&contacts) && !pattern.is_match(&visible) {
            factors.push(format!("missing_hand_side:{id}"));
            tips.push(format!("动作正文缺少{side}指代。核对入场和动作设计，写清对应人物、接触物与持续握持或交接结果。"));
            missing = true;
        }
    }
    u32::from(missing)
}
