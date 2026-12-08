//! v3.1 多语种小说可读性与零八股机检器 —— 共享 `shared/writing_rules/linter_rules.json`。
//!
//! 关键能力：
//! 1. 中/外多语种分层检测，海外作品不误伤正常拉丁词；
//! 2. 中文作品统一补齐：否定转折全变体（<=1）、无引号独立报幕段（<=1）、心里/嘴上复读（<=1）、
//!    掐指甲/干呕/翻纸背面/咬笔帽微动作聚类限频（每类<=1）及中文弯引号自动规范化；
//! 3. 剧透词与首章前 560 字禁抛词强制收敛为 2～10 字字面词。

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::novel::auditor_ai::{analyze_zh_ai_flavor, strip_dialogue_single_line, AiFlavorScan};
use crate::novel::languages::{is_chinese_content, is_word_counted_language};
use crate::novel::writing_rules::load_linter_rules;

/// 单章 v3.1 可读性与反 AI 味静态扫描结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadabilityReport {
    pub char_count: usize,
    pub paragraph_count: usize,
    pub ai_slop_count: usize,
    pub negation_pivot_count: usize,
    pub negation_pivot_excess: Vec<String>,
    pub announcer_line_count: usize,
    pub announcer_lines: Vec<String>,
    pub mind_mouth_tic_count: usize,
    pub action_tic_excess: BTreeMap<String, usize>,
    pub wiki_lecture_count: usize,
    pub cam_jargon_count: usize,
    pub dense_simile_para_count: usize,
    pub spoiler_hits: Vec<String>,
    pub opening_premature_terms: Vec<String>,
    pub stray_english_words: Vec<String>,
    pub sentence_len_std: f64,
    pub ai_flavor_score: f64,
    pub para_uniformity_ratio: f64,
    pub telegraphic_warning: bool,
    pub ai_risk_hints: Vec<String>,
    pub error_weight: f64,
    pub all_clean: bool,
}

/// 将英文直双引号按奇偶配对规范化为中文弯引号“”。
pub fn normalize_cn_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut open_q = true;
    for ch in text.chars() {
        if ch == '"' {
            out.push(if open_q { '“' } else { '”' });
            open_q = !open_q;
        } else {
            out.push(ch);
        }
    }
    out
}

/// 剥离模型偶发输出的多语种章节标题首行（支持中/英/日/韩/西/德）。
pub fn strip_chapter_heading(text: &str) -> String {
    let mut lines: Vec<&str> = text.trim().lines().collect();
    let heading_re = Regex::new(
        r"(?i)^(#+|\*\*|第[一二三四五六七八九十百千0-9]+[章集回話话]|제?\s*[0-9]+\s*[화장]|(?:Chapter|Episode|Capítulo|Capitulo|Episodio|Kapitel|Folge)\s+[0-9IVXLC]+)",
    )
    .unwrap();
    while let Some(first) = lines.first() {
        let t = first.trim();
        if t.is_empty() {
            lines.remove(0);
            continue;
        }
        if heading_re.is_match(t) && t.chars().count() < 70 {
            lines.remove(0);
        } else {
            break;
        }
    }
    lines.join("\n").trim().to_string()
}

fn extract_sentence(text: &str, start: usize, end: usize) -> String {
    let head = &text[..start];
    let s = head
        .rfind('。')
        .map(|i| i + '。'.len_utf8())
        .into_iter()
        .chain(head.rfind('\n').map(|i| i + 1))
        .max()
        .unwrap_or(0);
    let tail = &text[end..];
    let e_rel = tail
        .find('。')
        .map(|i| i + '。'.len_utf8())
        .into_iter()
        .chain(tail.find('\n'))
        .min()
        .unwrap_or(tail.len());
    text[s..end + e_rel].trim().to_string()
}

fn collect_patterns(doc: &Value, key: &str) -> Vec<Regex> {
    doc.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("pattern").and_then(Value::as_str).or_else(|| item.as_str()))
                .filter_map(|p| Regex::new(p).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// 兼容默认中文签名的可读性扫描入口。
pub fn scan_readability(raw_text: &str, bible: &Value, is_chapter_1: bool) -> ReadabilityReport {
    scan_readability_for_lang(raw_text, bible, is_chapter_1, "zh-CN")
}

/// 按项目 `content_language` 执行双端对齐的 v3.1 静态洁癖机检。
pub fn scan_readability_for_lang(
    raw_text: &str,
    bible: &Value,
    is_chapter_1: bool,
    content_language: &str,
) -> ReadabilityReport {
    let text = strip_chapter_heading(raw_text);
    let is_zh = is_chinese_content(content_language);
    let rules = load_linter_rules(None);
    let char_count = if is_word_counted_language(content_language) {
        text.split_whitespace().count()
    } else {
        text.chars().filter(|c| !c.is_whitespace()).count()
    };
    let paras: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "---")
        .collect();

    let slop_res = collect_patterns(&rules, if is_zh { "zh_ai_slop_patterns" } else { "intl_ai_slop_patterns" });
    let wiki_res = collect_patterns(&rules, if is_zh { "zh_wiki_lecture_patterns" } else { "intl_wiki_lecture_patterns" });
    let cam_res = collect_patterns(&rules, "cam_jargon_patterns");
    let scan_narr = if is_zh { strip_dialogue_single_line(&text) } else { text.clone() };

    let ai_slop_count: usize = slop_res.iter().map(|re| re.find_iter(&scan_narr).count()).sum();
    let wiki_lecture_count: usize = wiki_res.iter().map(|re| re.find_iter(&scan_narr).count()).sum();
    let cam_jargon_count: usize = cam_res.iter().map(|re| re.find_iter(&text).count()).sum();

    let mut negation_pivot_count = 0usize;
    let mut negation_pivot_excess = Vec::new();
    let mut announcer_lines = Vec::new();
    let mut mind_mouth_tic_count = 0usize;
    let mut action_tic_excess = BTreeMap::new();

    if is_zh {
        if let Some(pat) = rules.get("negation_pivot_regex").and_then(Value::as_str) {
            if let Ok(re) = Regex::new(pat) {
                let matches: Vec<_> = re.find_iter(&scan_narr).collect();
                negation_pivot_count = matches.len();
                for m in matches.into_iter().skip(1) {
                    negation_pivot_excess.push(extract_sentence(&scan_narr, m.start(), m.end()));
                }
            }
        }
        if let Some(pat) = rules.get("announcer_line_regex").and_then(Value::as_str) {
            let stop_chars = rules
                .get("announcer_action_stop_chars")
                .and_then(Value::as_str)
                .unwrap_or("了着过没不他她我你这那门手脚眼笑哭走跑站坐看听说动停开闭来去拿放掉落地空静声");
            if let Ok(re) = Regex::new(pat) {
                for p in &paras {
                    let body = p.trim_end_matches('。');
                    if re.is_match(p) && !body.chars().any(|c| stop_chars.contains(c)) {
                        announcer_lines.push((*p).to_string());
                    }
                }
            }
        }
        if let Some(pat) = rules.get("mind_mouth_tic_regex").and_then(Value::as_str) {
            if let Ok(re) = Regex::new(pat) {
                mind_mouth_tic_count = re.find_iter(&text).count();
            }
        }
        if let Some(map) = rules.get("action_tic_patterns").and_then(Value::as_object) {
            for (k, v) in map {
                if let Some(pat) = v.as_str() {
                    if let Ok(re) = Regex::new(pat) {
                        let cnt = re.find_iter(&text).count();
                        if cnt > 1 {
                            action_tic_excess.insert(k.clone(), cnt);
                        }
                    }
                }
            }
        }
    }

    let simile_re = if is_zh {
        Regex::new(r"(像|如同|仿佛|好似|宛如|犹如|好比)").unwrap()
    } else {
        Regex::new(r"(?i)\b(like\s+a|as\s+if|as\s+though)\b").unwrap()
    };
    let simile_limit = if is_zh { 2 } else { 3 };
    let dense_simile_para_count = paras.iter().filter(|p| simile_re.find_iter(p).count() >= simile_limit).count();

    let mut spoiler_hits = Vec::new();
    if let Some(spoilers) = bible.get("forbidden_premature_spoilers").and_then(Value::as_array) {
        for sp in spoilers.iter().filter_map(Value::as_str) {
            let term = sp.trim();
            let len = term.chars().count();
            if (2..=10).contains(&len) && text.contains(term) && !spoiler_hits.iter().any(|x| x == term) {
                spoiler_hits.push(term.to_string());
            }
        }
    }

    let mut opening_premature_terms = Vec::new();
    if is_chapter_1 {
        let head: String = text.chars().take(560).collect();
        if let Some(forbidden) = bible.get("ch1_opening_forbidden_terms").and_then(Value::as_array) {
            for fb in forbidden.iter().filter_map(Value::as_str) {
                let term = fb.trim();
                let len = term.chars().count();
                if (2..=10).contains(&len) && head.contains(term) && !opening_premature_terms.iter().any(|x| x == term) {
                    opening_premature_terms.push(term.to_string());
                }
            }
        }
    }

    let mut stray_english_words = Vec::new();
    if is_zh {
        let eng_re = Regex::new(r"\b[A-Za-z]{2,}\b").unwrap();
        let allowed: Vec<String> = rules
            .get("allowed_latin_acronyms")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        for m in eng_re.find_iter(&text) {
            let w = m.as_str();
            if !allowed.iter().any(|a| a.eq_ignore_ascii_case(w))
                && !stray_english_words.iter().any(|x| x == w)
            {
                stray_english_words.push(w.to_string());
            }
        }
    }

    let sent_split = Regex::new(r"[。！？!?\.]+").unwrap();
    let lens: Vec<f64> = sent_split
        .split(&text)
        .map(|s| s.trim().chars().count() as f64)
        .filter(|&l| l >= 2.0)
        .collect();
    let sentence_len_std = if lens.len() >= 2 {
        let mean = lens.iter().sum::<f64>() / (lens.len() as f64);
        let var = lens.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / (lens.len() as f64);
        (var.sqrt() * 10.0).round() / 10.0
    } else {
        0.0
    };

    let ai_scan = if is_zh {
        analyze_zh_ai_flavor(&text, &paras, ai_slop_count, negation_pivot_excess.len(), dense_simile_para_count, sentence_len_std)
    } else {
        AiFlavorScan { ai_flavor_score: ((ai_slop_count as f64) * 1.4).min(10.0), ..Default::default() }
    };
    let tic_pen: f64 = action_tic_excess.values().map(|&v| ((v - 1) as f64) * 1.5).sum();
    let announcer_line_count = announcer_lines.len();
    let ai_extra = (ai_scan.trailer_ending_count as f64) * 1.2 + (ai_scan.voice_contrast_count as f64) * 1.0 + (ai_scan.negation_parade_count as f64) * 0.8 + (ai_scan.reverse_not_is_count as f64) * 0.8 + if ai_scan.telegraphic_warning { 0.8 } else { 0.0 };
    let error_weight = ((ai_slop_count as f64) * 1.2 + (negation_pivot_excess.len() as f64) * 1.0 + (announcer_line_count.saturating_sub(1) as f64) * 1.2 + (mind_mouth_tic_count.saturating_sub(1) as f64) * 1.2 + tic_pen + (cam_jargon_count as f64) * 2.0 + (wiki_lecture_count as f64) * 3.0 + (spoiler_hits.len() as f64) * 4.0 + (opening_premature_terms.len() as f64) * 3.0 + (dense_simile_para_count as f64) * 1.2 + (stray_english_words.len() as f64) * 2.0 + ai_extra) * 100.0;
    let error_weight = error_weight.round() / 100.0;
    let all_clean = ai_slop_count == 0 && negation_pivot_excess.is_empty() && announcer_line_count <= 1 && mind_mouth_tic_count <= 1 && action_tic_excess.is_empty() && wiki_lecture_count == 0 && cam_jargon_count == 0 && spoiler_hits.is_empty() && opening_premature_terms.is_empty() && stray_english_words.is_empty() && ai_scan.trailer_ending_count == 0 && ai_scan.voice_contrast_count == 0;

    ReadabilityReport {
        char_count, paragraph_count: paras.len(), ai_slop_count, negation_pivot_count, negation_pivot_excess,
        announcer_line_count, announcer_lines, mind_mouth_tic_count, action_tic_excess, wiki_lecture_count,
        cam_jargon_count, dense_simile_para_count, spoiler_hits, opening_premature_terms, stray_english_words,
        sentence_len_std, ai_flavor_score: ai_scan.ai_flavor_score, para_uniformity_ratio: ai_scan.para_uniformity_ratio,
        telegraphic_warning: ai_scan.telegraphic_warning, ai_risk_hints: ai_scan.ai_risk_hints, error_weight, all_clean,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_readability_catches_slop_and_english() {
        let bad = "## 第一章 《测试》\n\n他嘴角微勾，眼神中闪过一丝寒芒，深吸一口气。\n原理跟做买卖一样，他用 bare 手摸了一下，特写镜头推进。提前说了潮汐印。";
        let bible = json!({
            "ch1_opening_forbidden_terms": ["潮汐印"],
            "forbidden_premature_spoilers": ["潮汐印"]
        });
        let r = scan_readability(bad, &bible, true);
        assert!(r.ai_slop_count >= 3);
        assert!(r.wiki_lecture_count >= 1);
        assert!(r.cam_jargon_count >= 1);
        assert!(r.spoiler_hits.contains(&"潮汐印".to_string()));
        assert!(r.stray_english_words.contains(&"bare".to_string()));
        assert!(!r.all_clean);
    }

    #[test]
    fn test_v31_tics_quotes_and_english_novels() {
        let q = normalize_cn_quotes("\"快跑。\"\n\n信封动了。\n\n她没有笑。\n\n裁云娘。\n\n青铜小兽。\n\n这不是风，是煞。那不是雨——是铁屑。\n他指甲掐进掌心又抠着桌面，心里：亏了。嘴上：加钱。心里：溜了。嘴上：再见。");
        assert!(q.contains("“快跑。”"));
        let r = scan_readability(&q, &json!({}), false);
        assert_eq!(r.announcer_line_count, 2);
        assert!(r.negation_pivot_count >= 2);
        assert_eq!(r.mind_mouth_tic_count, 2);
        assert_eq!(r.action_tic_excess.get("nail_finger_tic"), Some(&2));
        assert!(!r.all_clean);

        let en_prose = "Chapter 1: The Silver Contract\n\nElena slid the embossed contract across the mahogany desk. Marcus stared at the wax seal, his knuckles whitening around the fountain pen.";
        let r_en = scan_readability_for_lang(en_prose, &json!({}), true, "en");
        assert!(r_en.stray_english_words.is_empty());
        assert!(r_en.all_clean);
    }
}
