//! 全画面黑场的词法和时长。导演授权与执行正文共享事件识别，场内物体明暗不占用剪辑时间。
use super::{
    is_negated_clause, BlackHoldEvent, BlackHoldPosition, BlackHoldStrength, DirectiveOrigin,
    ShotDirectivePlan,
};
use regex::Regex;
use std::sync::LazyLock;

// 时间只绑定紧邻的画面事件，不能借用其他动作的秒数。
static EVENT: LazyLock<Regex> = LazyLock::new(|| {
    let time = r"(?:\d+(?:\.\d+)?[ -]*(?:毫秒|秒钟?|(?:milliseconds?|ms|seconds?|secs?|s)\b)|(?:半|一|两|二|三|四|五|一点五|二点五)秒半?|(?:half(?:\s+a)?|one\s+and\s+a\s+half|a|one|two|three|four|five)\s+seconds?\b)";
    Regex::new(&format!(
        r"(?i)(?:(?P<lead>{time})[ -]*(?:的|of\s+)?)?(?P<cue>黑场|黑屏|全黑|\b(?:fade\s+(?:up|in)\s+from\s+black|hold\s+on\s+black|black(?:\s+(?:screen|frame|hold))?)\b)(?:\s*(?:持续|保持|停留|留|for|lasting)?\s*(?P<trail>{time}))?"
    )).unwrap()
});
static POSITION_OPEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)开头|起幅|入镜|片头|开场|镜首|先留|先黑|由黑渐入|从黑场渐入|\b(?:open(?:ing)?|start|begin(?:ning)?|fade\s+(?:up|in)\s+from\s+black|lead\s+with)\b"
).unwrap()
});
static POSITION_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)结尾|末尾|镜尾|片尾|收尾|最后|末段|\b(?:end(?:ing)?|final|closing|fade\s+to\s+black)\b"
).unwrap()
});
static OPTIONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)允许|可以|可留|可选|酌情|\b(?:optional(?:ly)?|allow(?:ed)?|may|can)\b")
        .unwrap()
});
// 只有明确的全画面指向或剪辑动词，才能把形容词提升为镜内事件。
static EDIT_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^(?:(?:本镜|镜头|镜首|镜尾|画面|全屏|整幅画面|开头|结尾|开场|片头|片尾|起幅|入镜|允许|可以|可选|先|再|最后|保持|停留|留|插入|转为|切至|切到|进入|淡入|淡出至|禁止|不要|不留|勿|无|不插入)\s*)*$|^(?:(?:then|and|a|the|an|open|start|begin|end|on|with|from|to|cut|fade|full[- ]screen|hold|show|insert|optional|no|avoid|opening|ending|screen|goes|frame|is|turns)\s+)*$"
).unwrap()
});

fn milliseconds(raw: &str) -> Option<u64> {
    let t = raw.to_ascii_lowercase();
    let n = t.trim_end_matches(|c: char| !c.is_ascii_digit());
    if let Ok(v) = n.parse::<f64>() {
        let unit = t[n.len()..].trim_start_matches([' ', '-']);
        let scale = if unit.starts_with('m') || unit == "毫秒" {
            1.0
        } else {
            1000.0
        };
        return Some((v * scale).round() as u64).filter(|&v| v > 0);
    }
    match t.split_whitespace().next()? {
        "一秒半" | "一点五秒" => Some(1500),
        "两秒半" | "二秒半" | "二点五秒" => Some(2500),
        "半秒" | "half" => Some(500),
        "one" if t.contains("half") => Some(1500),
        "一秒" | "one" | "a" => Some(1000),
        "两秒" | "二秒" | "two" => Some(2000),
        "三秒" | "three" => Some(3000),
        "四秒" | "four" => Some(4000),
        "五秒" | "five" => Some(5000),
        _ => None,
    }
}

struct Cue<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    ms: Option<u64>,
    fade_in: bool,
    hold_on: bool,
    negated: bool,
}

fn events(text: &str) -> impl Iterator<Item = Cue<'_>> {
    EVENT.captures_iter(text).filter_map(move |cap| {
        let hit = cap.get(0)?;
        let name = cap["cue"].to_ascii_lowercase();
        let ms = cap
            .name("lead")
            .or_else(|| cap.name("trail"))
            .and_then(|m| milliseconds(m.as_str()));
        let pre = &text[..hit.start()];
        let post = &text[hit.end()..];
        let fade_in = name.starts_with("fade");
        let hold_on = name.starts_with("hold");
        let negated = is_negated_clause(
            pre.rsplit(['.', '。', ',', '，', ';', '；'])
                .next()
                .unwrap_or(""),
            post,
        );
        let editorial = name == "黑场" || name.ends_with("hold") || hold_on || fade_in;
        if !editorial {
            let local = pre
                .rsplit([
                    ',', '，', '。', '.', ';', '；', '：', ':', '!', '！', '?', '？', '\n',
                ])
                .next()
                .unwrap_or("");
            if !EDIT_PREFIX.is_match(local.trim_start()) {
                return None;
            }
            // 单纯的颜色、道具屏幕和无时长的片尾切黑不占用摄影时间。
            if ms.is_none() && !(negated && name != "black") {
                return None;
            }
        }
        Some(Cue {
            start: hit.start(),
            end: hit.end(),
            text: hit.as_str(),
            ms,
            fade_in,
            hold_on,
            negated,
        })
    })
}

pub(super) fn has_cue(text: &str) -> bool {
    events(text).next().is_some()
}

pub(super) fn read_instruction(plan: &mut ShotDirectivePlan, clause: &str, structured: bool) {
    for cue in events(clause) {
        if cue.negated {
            plan.forbid_black_hold = true;
            continue;
        }
        if structured {
            continue;
        }
        let position = if POSITION_OPEN.is_match(clause) {
            BlackHoldPosition::Opening
        } else if POSITION_END.is_match(clause) {
            BlackHoldPosition::Ending
        } else {
            BlackHoldPosition::Unknown
        };
        let strength = if OPTIONAL.is_match(clause) {
            BlackHoldStrength::Allowed
        } else {
            BlackHoldStrength::Required
        };
        plan.black_holds.push(BlackHoldEvent {
            position,
            duration_ms: cue.ms,
            strength,
            origin: DirectiveOrigin::FreeText,
        });
    }
}

pub(in crate::drama::screenplay) fn detect(
    text: &str,
) -> Vec<(&str, BlackHoldPosition, Option<u64>)> {
    let mut out = Vec::new();
    let mut opening_end = None;
    for cue in events(text).filter(|e| !e.negated) {
        let before = text[..cue.start].trim();
        if cue.fade_in
            && opening_end.is_some_and(|i: usize| {
                text[i..cue.start]
                    .trim_matches(|c: char| c.is_whitespace() || ".,，。;；".contains(c))
                    .is_empty()
            })
        {
            continue;
        }
        let pos = if before.is_empty()
            || cue.fade_in
            || EDIT_PREFIX.is_match(text[..cue.start].trim_start())
        {
            opening_end = Some(cue.end);
            BlackHoldPosition::Opening
        } else if cue.hold_on
            || text[cue.end..]
                .trim_matches(|c: char| c.is_whitespace() || ".,，。;；".contains(c))
                .is_empty()
        {
            BlackHoldPosition::Ending
        } else {
            BlackHoldPosition::Unknown
        };
        out.push((cue.text, pos, cue.ms));
    }
    out
}
