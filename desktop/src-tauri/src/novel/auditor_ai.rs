//! 校准级中文 AI 味量化分析与防电报体护栏（0 API 成本，纯确定性扫描）。
//!
//! 规则吸收自实战网文去 AI 味语料校准：
//! 1. 所有叙述级模式仅在剥离单行引号对话后的叙述文本上扫描，避免误伤人物口语；
//! 2. 覆盖 7 类高危漏网模式（叙述破折号、音量反差腔、否定排比、反序对比、章末预告、
//!    套式微动作聚集、报告式推导链）+ 句长/段长分布均匀度 + 反“电报体”过度精炼护栏。

use regex::Regex;
use std::sync::OnceLock;

/// 中文 AI 味量化体检结果（合并进 `ReadabilityReport`）。
#[derive(Debug, Clone, Default)]
pub struct AiFlavorScan {
    pub ai_flavor_score: f64,
    pub em_dash_count: usize,
    pub voice_contrast_count: usize,
    pub negation_parade_count: usize,
    pub reverse_not_is_count: usize,
    pub trailer_ending_count: usize,
    pub stock_reaction_count: usize,
    pub reasoning_chain_count: usize,
    pub para_uniformity_ratio: f64,
    pub telegraphic_warning: bool,
    pub ai_risk_hints: Vec<String>,
}

struct AiRegexSet {
    quote_line: Regex,
    voice_contrast: Regex,
    neg_parade_a: Regex,
    neg_parade_b: Regex,
    reverse_not_is: Regex,
    trailer_end: Regex,
    stock_reaction: Regex,
    reasoning_chain: Regex,
    sent_split: Regex,
}

fn regexes() -> &'static AiRegexSet {
    static SET: OnceLock<AiRegexSet> = OnceLock::new();
    SET.get_or_init(|| AiRegexSet {
        quote_line: Regex::new(r#"(?:“[^”\n]*”|「[^」\n]*」|『[^』\n]*』|"[^"\n]*")"#).unwrap(),
        voice_contrast: Regex::new(r"声音(?:并)?不[大高响亮][^。！？!?\n]{0,16}[却但偏]").unwrap(),
        neg_parade_a: Regex::new(r"(?:没有[^。！？!?\n，,]{1,12}[，,]){2}").unwrap(),
        neg_parade_b: Regex::new(r"没(?:有)?[^。！？!?\n，,]{1,12}[，,]\s*没(?:有)?[^。！？!?\n，,]{1,16}[，,。.][^。！？!?\n，,]{0,6}只(?:是|会|有)").unwrap(),
        reverse_not_is: Regex::new(r"是([^。！？!?\n，,]{1,12})[，,]\s*(?:而)?不是([^。！？!?\n]{1,20})").unwrap(),
        trailer_end: Regex::new(r"(?:没人知道|才刚刚开始|命运[^。\n]{0,16}(?:齿轮|棋局)|这一切都结束了|[他她它]们?不知道的是|新的人生|新的开始)").unwrap(),
        stock_reaction: Regex::new(r"(?:(?:指尖|指腹|指节|掌心|拳头|袖口|下唇|唇角|喉结|眼眶|眼圈)[^。！？!?\n]{0,12}(?:发白|泛白|攥紧|握紧|收紧|滚|动|发红|一酸|发涩|抿紧|一颤)|(?:胸口|心口)[^。！？!?\n]{0,12}(?:像|仿佛|如同)[^。！？!?\n]{0,12}(?:撞|锤|压|堵)|抿了?下唇|抿了?抿唇)").unwrap(),
        reasoning_chain: Regex::new(r"(?:这意味着|也就是说|换句话说|真正的问题(?:在于)?|问题在于|关键在于|在这种情况下|按照这个逻辑)").unwrap(),
        sent_split: Regex::new(r"[。！？!?]+").unwrap(),
    })
}

/// 剥离单行引号内的角色台词，避免叙述规则误伤活人口语（绝不跨行配对防止未闭合引号吞掉正文）。
pub fn strip_dialogue_single_line(text: &str) -> String {
    regexes().quote_line.replace_all(text, " ").into_owned()
}

/// 屏蔽项目白名单字面词（如世界观专有名词、角色绰号），返回掩码文本。
pub fn apply_whitelist(text: &str, terms: &[String]) -> String {
    let mut out = text.to_string();
    for term in terms {
        let t = term.trim();
        if t.chars().count() >= 2 && out.contains(t) {
            out = out.replace(t, " ");
        }
    }
    out
}

fn snippet_at(text: &str, byte_start: usize, byte_end: usize) -> String {
    let mut s = byte_start;
    while s > 0 && !text.is_char_boundary(s) {
        s -= 1;
    }
    let mut e = byte_end;
    while e < text.len() && !text.is_char_boundary(e) {
        e += 1;
    }
    let left: String = text[..s].chars().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
    let mid = &text[s..e];
    let right: String = text[e..].chars().take(8).collect();
    format!("{left}{mid}{right}").replace('\n', " ").trim().to_string()
}

fn is_excluded_reverse_not_is_prefix(narrative: &str, byte_start: usize) -> bool {
    const EXCLUDE: &str = "不就也还只可但于倒像若要正便总老更最算怕凡或即自竟原本仍许净光单尽";
    narrative[..byte_start].chars().next_back().is_some_and(|c| EXCLUDE.contains(c))
}

fn push_hint(hints: &mut Vec<String>, msg: String) {
    if hints.len() < 8 && !hints.iter().any(|h| h == &msg) {
        hints.push(msg);
    }
}

/// 对中文正文执行多维 AI 味量化评估（0.0–10.0）与电报体反过度精炼检测。
pub fn analyze_zh_ai_flavor(
    text: &str,
    paras: &[&str],
    ai_slop_count: usize,
    negation_pivot_excess: usize,
    dense_simile_para_count: usize,
    sentence_len_std: f64,
) -> AiFlavorScan {
    let rx = regexes();
    let narrative = strip_dialogue_single_line(text);
    let narr_chars = narrative.chars().filter(|c| !c.is_whitespace()).count();
    let kilo = (narr_chars as f64 / 1000.0).max(0.5);
    let mut hints = Vec::new();

    let em_dash_count = narrative.matches("——").count();
    if em_dash_count > 1 {
        push_hint(&mut hints, format!("叙述破折号「——」偏密（{em_dash_count} 处，建议 ≤1 处）"));
    }

    let voice_matches: Vec<_> = rx.voice_contrast.find_iter(&narrative).collect();
    if let Some(m) = voice_matches.first() {
        push_hint(&mut hints, format!("音量反差套腔：「{}」", snippet_at(&narrative, m.start(), m.end())));
    }

    let mut neg_parade_count = 0usize;
    for m in rx.neg_parade_a.find_iter(&narrative).chain(rx.neg_parade_b.find_iter(&narrative)) {
        neg_parade_count += 1;
        if neg_parade_count == 1 {
            push_hint(&mut hints, format!("否定排比句式：「{}」", snippet_at(&narrative, m.start(), m.end())));
        }
    }

    let mut reverse_not_is_count = 0usize;
    for m in rx.reverse_not_is.find_iter(&narrative) {
        if !is_excluded_reverse_not_is_prefix(&narrative, m.start()) {
            reverse_not_is_count += 1;
            if reverse_not_is_count == 1 {
                push_hint(&mut hints, format!("反序对比句式：「{}」", snippet_at(&narrative, m.start(), m.end())));
            }
        }
    }

    let tail_window: String = narrative.chars().rev().take(360).collect::<Vec<_>>().into_iter().rev().collect();
    let trailer_matches: Vec<_> = rx.trailer_end.find_iter(&tail_window).collect();
    if let Some(m) = trailer_matches.first() {
        push_hint(&mut hints, format!("章末预告/升华腔：「{}」", snippet_at(&tail_window, m.start(), m.end())));
    }

    let stock_reaction_count = rx.stock_reaction.find_iter(&narrative).count();
    let stock_excess = stock_reaction_count >= 4 && (stock_reaction_count as f64 / kilo) >= 1.5;
    if stock_excess {
        push_hint(&mut hints, format!("套式身体反应聚集（{stock_reaction_count} 处，如指节发白/喉结/抿唇）"));
    }

    let reasoning_chain_count = rx.reasoning_chain.find_iter(&narrative).count();
    if reasoning_chain_count >= 3 {
        push_hint(&mut hints, format!("报告式推导链过密（{reasoning_chain_count} 处“这意味着/换句话说/关键在于”）"));
    }

    let para_sent_counts: Vec<usize> = paras
        .iter()
        .map(|p| rx.sent_split.split(p).filter(|s| s.trim().chars().count() >= 2).count().max(1))
        .collect();
    let mid_band = para_sent_counts.iter().filter(|&&c| (3..=5).contains(&c)).count();
    let para_uniformity_ratio = if para_sent_counts.is_empty() {
        0.0
    } else {
        ((mid_band as f64 / para_sent_counts.len() as f64) * 100.0).round() / 100.0
    };
    let uniform_para_flag = para_sent_counts.len() >= 10 && para_uniformity_ratio >= 0.72;
    if uniform_para_flag {
        push_hint(&mut hints, format!("段落句数过于均匀（{}% 集中在 3–5 句，缺 1–2 句短段呼吸）", (para_uniformity_ratio * 100.0) as u32));
    }

    let uniform_sent_flag = narr_chars >= 700 && sentence_len_std > 0.0 && sentence_len_std < 6.0;
    if uniform_sent_flag {
        push_hint(&mut hints, format!("句长起伏偏平（标准差 {sentence_len_std:.1} 字，建议穿插碎句与自然长句）"));
    }

    let mut max_stutter_run = 0usize;
    let mut cur_run = 0usize;
    for s in rx.sent_split.split(&narrative) {
        let len = s.trim().chars().filter(|c| !c.is_whitespace()).count();
        if (1..=5).contains(&len) {
            cur_run += 1;
            max_stutter_run = max_stutter_run.max(cur_run);
        } else if len > 5 {
            cur_run = 0;
        }
    }
    let narr_paras: Vec<&str> = narrative.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let short_paras = narr_paras.iter().filter(|p| p.chars().filter(|c| !c.is_whitespace()).count() <= 15).count();
    let particle_hits = narrative.chars().filter(|c| "的了就着过呢吧啊呀嘛".contains(*c)).count();
    let overcompressed = narr_chars >= 900
        && narr_paras.len() >= 30
        && (short_paras as f64 / narr_paras.len() as f64) >= 0.58
        && (particle_hits as f64 / kilo) < 85.0;
    let telegraphic_warning = max_stutter_run >= 6 || overcompressed;
    if telegraphic_warning {
        push_hint(&mut hints, "检测到“电报体”倾向（碎句/极短段过密且缺自然连接词，切忌过度删字）".into());
    }

    let raw_score = (ai_slop_count as f64) * 1.1
        + (negation_pivot_excess as f64) * 1.0
        + (dense_simile_para_count as f64) * 0.8
        + (em_dash_count.saturating_sub(1) as f64) * 0.7
        + (voice_matches.len() as f64) * 1.2
        + (neg_parade_count as f64) * 1.1
        + (reverse_not_is_count as f64) * 1.0
        + (trailer_matches.len() as f64) * 1.3
        + if stock_excess { 1.1 } else { 0.0 }
        + if reasoning_chain_count >= 3 { 1.0 } else { 0.0 }
        + if uniform_para_flag { 1.1 } else { 0.0 }
        + if uniform_sent_flag { 1.0 } else { 0.0 }
        + if telegraphic_warning { 0.9 } else { 0.0 };
    let ai_flavor_score = (raw_score.clamp(0.0, 10.0) * 10.0).round() / 10.0;

    AiFlavorScan {
        ai_flavor_score,
        em_dash_count,
        voice_contrast_count: voice_matches.len(),
        negation_parade_count: neg_parade_count,
        reverse_not_is_count,
        trailer_ending_count: trailer_matches.len(),
        stock_reaction_count,
        reasoning_chain_count,
        para_uniformity_ratio,
        telegraphic_warning,
        ai_risk_hints: hints,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dialogue_is_stripped_and_calibrated_patterns_trigger() {
        let clean_with_dialogue = "他踢开椅子坐下。\n“不是你不懂，是声音不大却带着威压。”老周拿他打趣。\n茶杯早就凉了，没人续水。";
        let paras: Vec<&str> = clean_with_dialogue.lines().collect();
        let res = analyze_zh_ai_flavor(clean_with_dialogue, &paras, 0, 0, 0, 12.0);
        assert_eq!(res.voice_contrast_count, 0);
        assert_eq!(res.reverse_not_is_count, 0);
        assert!(res.ai_flavor_score <= 1.0);

        let heavy_ai = "声音不高，却瞬间压住了全场。没有掌声，没有欢呼，只有死寂。\n是算计，不是巧合——他很清楚——这意味着局势失控。\n没人知道，命运的齿轮才刚刚开始转动。";
        let paras2: Vec<&str> = heavy_ai.lines().collect();
        let res2 = analyze_zh_ai_flavor(heavy_ai, &paras2, 2, 1, 0, 5.0);
        assert!(res2.voice_contrast_count >= 1);
        assert!(res2.negation_parade_count >= 1);
        assert!(res2.reverse_not_is_count >= 1);
        assert!(res2.trailer_ending_count >= 1);
        assert!(res2.em_dash_count >= 2);
        assert!(res2.ai_flavor_score >= 6.0);
    }

    #[test]
    fn test_telegraphic_stutter_triggers_warning() {
        let stutter = "推门。没人。开灯。关门。坐下。发呆。喝水。";
        let paras = vec![stutter];
        let res = analyze_zh_ai_flavor(stutter, &paras, 0, 0, 0, 2.0);
        assert!(res.telegraphic_warning);
    }
}
