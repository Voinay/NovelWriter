//! 按拍摄对象划分自由文本的作用域。目标镜是上下文，入镜动词和标点不改变目标。
use regex::Regex;
use std::sync::LazyLock;

use super::{
    black_hold, is_negated_clause, split_sentences, strip_quoted_speech, tech_label, CutTechnique,
    DirectiveOrigin, EntryCutChoice, ShotDirectivePlan,
};

// 指向和动作分开识别。允许同一句在明确重新指向后改谈另一镜。
static TARGET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?P<future>下一镜|下镜|后一镜|下个镜头|后续镜头|下一场|之后再|稍后再|随后再|",
        r"\b(?:(?:next|following|subsequent|later)\s+shot|in\s+shot\s+\d+|setting\s+up|leading\s+into|before\s+(?:a|the)\s+(?:match|jump|smash))\b)",
        r"|当前镜|本镜|当镜|这一镜|此镜|\b(?:this|current)\s+shot\b"
    )).unwrap()
});
static COMPARISON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)类似|仿佛|犹如|如同|例如|比如|举例|假设|如果|若用|像[\p{Han}]{0,6}(?:跳切|匹配剪辑|匹配切|冲击切)|\b(?:like\s+a|as\s+if|such\s+as|for\s+example|similar\s+to|suppose|as\s+an\s+example)\b|\be\.g\."
).unwrap()
});
static TECHNIQUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?P<shape>匹配剪辑|匹配切|\bmatch[ -]+cut\b)|(?P<jump>跳切|\bjump[ -]+cut\b)|冲击切|\bsmash[ -]+cut\b"
).unwrap()
});
static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:^|入镜|切入|开镜|起幅|采用|使用|改用|改为|改以|做|用|以|这里|直接|选择|通过|镜头|本镜|当镜|此镜|这一镜|当前镜)(?:形状|图形|动作|视觉|节奏)?\s*[:：]?\s*$|(?:^|\b(?:use|switch to|replace with|choose|make|via|with|apply|prefer|on entry|opening cut|this shot|current shot)\b)[\s:,-]*(?:(?:a|the|graphic|visual|shape|action)\s+)*$"
).unwrap()
});

fn apply_cuts(plan: &mut ShotDirectivePlan, clause: &str, locked: bool) {
    // 分别解释每个手法的极性，避免首个禁令吞掉后面的替代选择。
    let mut start = 0;
    for caps in TECHNIQUE.captures_iter(clause) {
        let m = caps.get(0).unwrap();
        let tech = if caps.name("shape").is_some() {
            CutTechnique::Match
        } else if caps.name("jump").is_some() {
            CutTechnique::Jump
        } else {
            CutTechnique::Smash
        };
        let pre = clause[start..m.start()].trim_start();
        let post = &clause[m.end()..];
        start = m.end();
        if is_negated_clause(pre, post) {
            plan.forbidden_cuts.insert(tech);
            continue;
        }
        if locked || !(pre.is_empty() || REQUEST.is_match(pre) || post.starts_with("入镜")) {
            continue;
        }
        if let EntryCutChoice::Special(prev) = plan.entry_cut {
            if prev != tech {
                plan.conflicts.push(format!(
                    "同镜同时指定了多种入镜手法（{}与{}）",
                    tech_label(prev).1,
                    tech_label(tech).1
                ));
                continue;
            }
        }
        plan.entry_cut = EntryCutChoice::Special(tech);
        plan.entry_cut_origin = DirectiveOrigin::FreeText;
    }
}

pub(super) fn interpret_frame(
    plan: &mut ShotDirectivePlan,
    raw: &str,
    lock_cut: bool,
    lock_black: bool,
) {
    let frame = strip_quoted_speech(raw);
    let mut future = false;
    for sentence in split_sentences(&frame) {
        for clause in sentence.split(['，', '；', ',', ';']) {
            let mut start = 0;
            let mut apply = |c: &str, deferred: bool| {
                let c = c.trim();
                if c.is_empty() || COMPARISON.is_match(c) {
                    return;
                }
                if deferred {
                    if TECHNIQUE.is_match(c) || black_hold::has_cue(c) {
                        plan.deferred_next_shot_notes.push(c.to_owned());
                    }
                    return;
                }
                apply_cuts(plan, c, lock_cut);
                black_hold::read_instruction(plan, c, lock_black);
            };
            for target in TARGET.captures_iter(clause) {
                let at = target.get(0).unwrap().start();
                apply(&clause[start..at], future);
                future = target.name("future").is_some();
                start = at;
            }
            apply(&clause[start..], future);
        }
    }
}
