//! 导演单镜指令统一解释器（`ShotDirectivePlan`）。
//!
//! 关键不变量：
//! 1. 为每个摄影镜头生成唯一可复用的 `ShotDirectivePlan`（目标镜、入镜手法、独立禁止集合、多事件黑场、下镜延后项与真实冲突），
//!    统一驱动投影校验、入口归一、初编/终审门禁与 AI-Canvas 分镜表交付；
//! 2. 句级时间范围跨逗号/分号保持，小数点（如 `0.5`）与英文缩写不拆句，引语内角色对白绝不误判为镜头指令；
//! 3. 兼容省略字段与旧版 `cut_type`（如 `hard_cut`），新字段 `entry_cut`/`black_hold` 严格校验，真实矛盾不静默猜测。

use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;

use super::shot_boundary_check::parse_black_hold_item;

pub(super) mod black_hold;
mod scope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CutTechnique { Match, Jump, Smash }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryCutChoice { Unspecified, Standard, Special(CutTechnique) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirectiveOrigin { None, Structured, FreeText }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlackHoldPosition { Opening, Ending, Unknown }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlackHoldStrength { Required, Allowed }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlackHoldEvent {
    pub position: BlackHoldPosition,
    pub duration_ms: Option<u64>,
    pub strength: BlackHoldStrength,
    pub origin: DirectiveOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShotDirectivePlan {
    pub entry_cut: EntryCutChoice,
    pub entry_cut_origin: DirectiveOrigin,
    pub forbidden_cuts: BTreeSet<CutTechnique>,
    pub forbid_black_hold: bool,
    pub black_holds: Vec<BlackHoldEvent>,
    pub deferred_next_shot_notes: Vec<String>,
    pub conflicts: Vec<String>,
}

impl Default for ShotDirectivePlan {
    fn default() -> Self {
        Self {
            entry_cut: EntryCutChoice::Unspecified,
            entry_cut_origin: DirectiveOrigin::None,
            forbidden_cuts: BTreeSet::new(),
            forbid_black_hold: false,
            black_holds: Vec::new(),
            deferred_next_shot_notes: Vec::new(),
            conflicts: Vec::new(),
        }
    }
}

/// 兼容既有单测的三态视图。
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CutDirective { Unspecified, Allow(CutTechnique), Forbid(CutTechnique) }

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlackHoldSpec {
    pub position: BlackHoldPosition,
    pub duration_ms: Option<u64>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlackHoldAuth { Unspecified, Forbid, Allow(BlackHoldSpec) }

pub(super) fn tech_label(t: CutTechnique) -> (&'static str, &'static str, &'static str) {
    match t {
        CutTechnique::Match => ("match", "匹配剪辑", "匹配切"),
        CutTechnique::Jump => ("jump", "跳切", "跳切"),
        CutTechnique::Smash => ("smash", "冲击切", "冲击切"),
    }
}

pub(super) fn format_sec(ms: u64) -> String {
    if ms % 1000 == 0 {
        format!("{}s", ms / 1000)
    } else {
        format!("{}s", format!("{:.3}", ms as f64 / 1000.0).trim_end_matches('0').trim_end_matches('.'))
    }
}

pub(super) fn pos_cn(p: BlackHoldPosition) -> &'static str {
    match p {
        BlackHoldPosition::Opening => "开头",
        BlackHoldPosition::Ending => "结尾",
        BlackHoldPosition::Unknown => "待定",
    }
}

pub(super) enum ParsedCutToken {
    Standard,
    Allow(CutTechnique),
    Forbid(CutTechnique),
}

pub(super) fn parse_cut_token(raw: &str) -> Option<ParsedCutToken> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "standard" | "plain" | "normal" | "none" | "hard_cut" | "straight_cut" | "cut" => Some(ParsedCutToken::Standard),
        "match_cut" | "match" => Some(ParsedCutToken::Allow(CutTechnique::Match)),
        "jump_cut" | "jump" => Some(ParsedCutToken::Allow(CutTechnique::Jump)),
        "smash_cut" | "smash" => Some(ParsedCutToken::Allow(CutTechnique::Smash)),
        "no_match_cut" | "forbid_match_cut" => Some(ParsedCutToken::Forbid(CutTechnique::Match)),
        "no_jump_cut" | "forbid_jump_cut" => Some(ParsedCutToken::Forbid(CutTechnique::Jump)),
        "no_smash_cut" | "forbid_smash_cut" => Some(ParsedCutToken::Forbid(CutTechnique::Smash)),
        _ => None,
    }
}

fn strip_quoted_speech(text: &str) -> String {
    let re = Regex::new(r#"(?s)“[^”]*”|「[^」]*」|『[^』]*』|"[^"\n]*""#).unwrap();
    re.replace_all(text, " ").into_owned()
}

/// 小数点安全分句器：绝不拆开 `0.5` 等小数或 `e.g.` 缩写；分号留在同句内按子句处理。
fn split_sentences(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        let is_break = match ch {
            '。' | '！' | '？' | '\n' | '!' | '?' => true,
            '.' => {
                let prev_digit = idx > 0 && bytes[idx - 1].is_ascii_digit();
                let next_digit = idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_digit();
                let left = &text[..idx];
                let is_abbr = ["e.g.", "i.e."].iter().any(|abbr| {
                    [1usize, 3].iter().any(|&dot| {
                        left.len().checked_sub(dot)
                            .and_then(|from| text.get(from..from + abbr.len()))
                            .is_some_and(|token| token.eq_ignore_ascii_case(abbr))
                    })
                });
                !(prev_digit && next_digit) && !is_abbr
            }
            _ => false,
        };
        if is_break {
            let seg = text[start..idx].trim();
            if !seg.is_empty() { out.push(seg); }
            start = idx + ch.len_utf8();
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() { out.push(tail); }
    out
}

/// 子句级中英文否定/禁止判定（允许中文动词与小数时长修饰词如“开头禁止0.5秒黑场”“不要用跳切”）。
pub(super) fn is_negated_clause(pre: &str, post: &str) -> bool {
    let pre_trim = pre.trim_end();
    if pre_trim.ends_with(['不', '无', '非', '勿', '别', '莫', '禁', '忌']) {
        return true;
    }
    let zh_neg = Regex::new(
        r"(?:不要|不用|不得|不可|不能|不应|不再|不必|不作|不做|不采用|不使用|不进行|不留|不加|不插|不另加|禁止|严禁|避免|切忌|忌用|勿用|别用|无需|无须|免去|取消|而非|而不是|并非|不是)[\p{Han}\d.\s]{0,12}$"
    ).unwrap();
    let en_neg = Regex::new(
        r"(?i)\b(?:no|not|never|avoid(?:ing)?|without|don'?t|do\s+not|does\s+not|must\s+not|should\s+not|cannot|can'?t|forbid(?:den|ding)?|prohibit(?:ed|ing)?|skip(?:ping)?|omit(?:ting)?|instead\s+of|rather\s+than|unlike|ban(?:ned)?)\b"
    ).unwrap();
    let post_neg = Regex::new(
        r"(?i)^\s*(?:(?:is|are)\s+)?(?:forbidden|prohibited|avoided|disallowed|banned|not\s+allowed|not\s+used)\b|^\s*(?:禁止|禁用|不用|不要|不可|不得|取消)"
    ).unwrap();
    zh_neg.is_match(pre_trim) || en_neg.is_match(pre) || post_neg.is_match(post)
}

/// 为单镜构建唯一可复用的 `ShotDirectivePlan`（结构化优先，句级作用域跨逗号/分号传播，独立禁止集，多黑场事件，真实冲突显式上浮）。
pub(crate) fn interpret_shot(shot: &Value) -> ShotDirectivePlan {
    let mut plan = ShotDirectivePlan::default();
    let mut struct_entry_override = false;
    for (key, strict) in [("entry_cut", true), ("cut_type", false)] {
        if let Some(s) = shot[key].as_str().map(str::trim).filter(|x| !x.is_empty()) {
            if let Some(tok) = parse_cut_token(s) {
                match tok {
                    ParsedCutToken::Standard => {
                        plan.entry_cut = EntryCutChoice::Standard;
                        plan.entry_cut_origin = DirectiveOrigin::Structured;
                        struct_entry_override = strict;
                    }
                    ParsedCutToken::Allow(t) => {
                        plan.entry_cut = EntryCutChoice::Special(t);
                        plan.entry_cut_origin = DirectiveOrigin::Structured;
                        struct_entry_override = true;
                    }
                    ParsedCutToken::Forbid(t) => {
                        plan.forbidden_cuts.insert(t);
                    }
                }
                break;
            }
        }
    }

    let mut struct_black_set = false;
    if let Some(bh) = shot.get("black_hold").filter(|v| !v.is_null()) {
        struct_black_set = true;
        match bh {
            Value::Bool(false) => plan.forbid_black_hold = true,
            Value::String(s) if matches!(s.trim().to_ascii_lowercase().as_str(), "forbid" | "none") => plan.forbid_black_hold = true,
            Value::Object(map) => { if let Ok(ev) = parse_black_hold_item(map) { plan.black_holds.push(ev); } }
            Value::Array(arr) => {
                for el in arr {
                    if let Some(map) = el.as_object() {
                        if let Ok(ev) = parse_black_hold_item(map) { plan.black_holds.push(ev); }
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(frame) = shot["frame"].as_str() {
        scope::interpret_frame(&mut plan, frame, struct_entry_override, struct_black_set);
    }

    if let EntryCutChoice::Special(t) = plan.entry_cut {
        if plan.forbidden_cuts.contains(&t) {
            plan.conflicts.push(format!("同镜既要求{}又禁止{}", tech_label(t).1, tech_label(t).1));
        }
    }
    if plan.forbid_black_hold && !plan.black_holds.is_empty() {
        plan.conflicts.push("同镜既要求镜内黑场又禁止黑场".into());
    }
    plan
}

/// 兼容旧测试的三态视图。
#[cfg(test)]
pub(crate) fn parse_cut_directive(shot: &Value) -> CutDirective {
    let p = interpret_shot(shot);
    match p.entry_cut {
        EntryCutChoice::Special(t) if !p.forbidden_cuts.contains(&t) => CutDirective::Allow(t),
        _ => p.forbidden_cuts.iter().next().copied().map_or(CutDirective::Unspecified, CutDirective::Forbid),
    }
}

/// 兼容旧测试的黑场授权视图。
#[cfg(test)]
pub(crate) fn parse_black_hold_auth(shot: &Value) -> BlackHoldAuth {
    let p = interpret_shot(shot);
    if p.forbid_black_hold {
        BlackHoldAuth::Forbid
    } else if let Some(ev) = p.black_holds.first() {
        BlackHoldAuth::Allow(BlackHoldSpec { position: ev.position, duration_ms: ev.duration_ms })
    } else {
        BlackHoldAuth::Unspecified
    }
}

#[cfg(test)]
mod tests;
