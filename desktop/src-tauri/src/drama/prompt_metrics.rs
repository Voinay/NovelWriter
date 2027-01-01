//! 提示词精确统计、时间码去重、重叠短语合并与多方言（英/中）解析器（零 Token，纯本地）。
//!
//! 职责：
//! 1. 严格区分「全文时间码提及次数 `total_timecode_mentions`」、「动作正文去重时间段 `unique_action_segments`」、
//!    「正文显式剪辑切镜数 `prompt_explicit_cut_count`」与「已解析摄影机切镜数 `camera_cut_count`」——
//!    **绝不**把 `one take` 连续长镜头里的动作阶段边界（如 `1.5–6s`, `7–10.5s`）误算成摄影机切镜；
//! 2. 将跨段重复的 3-gram 在正文顺序上合并为最长连续短语，防止同一句描述被拆成 3 条告警；
//! 3. 按方言区分英文空格分词与中文 CJK 有效单元，兼容 MiniMax H3 与 HappyWan/Seedance；
//! 4. 统计 `subject_definitions` 内真实引用数量，消除未锁图项目 `img=0` 的误报。

use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// 单镜提示词精确多维度统计结果。
#[derive(Debug, Clone)]
pub struct PromptMetrics {
    pub whitespace_tokens: usize,
    pub char_count: usize,
    pub effective_units: usize,
    pub section_tokens: Map<String, Value>,
    pub total_timecode_mentions: usize,
    pub unique_action_segments: usize,
    pub inferred_action_boundaries: Vec<f64>,
    pub prompt_explicit_cut_count: usize,
    pub prompt_cut_times: Vec<f64>,
    pub camera_cut_count: usize,
    pub merged_cross_section_repeats: Vec<String>,
    pub subject_def_ref_count: usize,
}

fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

fn count_effective_units(text: &str, is_chinese_dialect: bool) -> usize {
    if !is_chinese_dialect {
        return text.split_whitespace().count();
    }
    let cjk_chars = text.chars().filter(|&c| is_cjk(c)).count();
    let non_cjk_words = text
        .split(|c: char| is_cjk(c) || c.is_whitespace() || matches!(c, '，' | '。' | '；' | '：' | '、' | '「' | '」' | '{' | '}'))
        .filter(|w| w.chars().any(|c| c.is_ascii_alphanumeric()))
        .count();
    cjk_chars + non_cjk_words
}

fn clean_en_words(s: &str) -> Vec<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            w.len() >= 3
                && !matches!(
                    *w,
                    "the" | "and" | "her" | "his" | "with" | "from" | "that" | "this"
                        | "into" | "onto" | "for" | "are" | "was" | "subject" | "drama" | "picture"
                )
        })
        .map(String::from)
        .collect()
}

fn merge_en_cross_repeats(header: &str, detail: &str) -> Vec<String> {
    let h_words = clean_en_words(header);
    let d_words = clean_en_words(detail);
    if h_words.len() < 3 || d_words.len() < 3 {
        return Vec::new();
    }
    let mut h_trigrams: HashSet<String> = HashSet::new();
    for w in h_words.windows(3) {
        h_trigrams.insert(w.join(" "));
    }
    let mut merged: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut i = 0usize;
    while i + 3 <= d_words.len() {
        let gram = d_words[i..i + 3].join(" ");
        if h_trigrams.contains(&gram) {
            let mut end = i + 3;
            while end + 1 <= d_words.len() && h_trigrams.contains(&d_words[end - 2..end + 1].join(" ")) {
                end += 1;
            }
            let phrase = d_words[i..end].join(" ");
            if seen.insert(phrase.clone()) {
                merged.push(phrase);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    merged.truncate(5);
    merged
}

fn merge_zh_repeats(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().filter(|&c| is_cjk(c)).collect();
    if chars.len() < 8 {
        return Vec::new();
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for w in chars.windows(4) {
        *counts.entry(w.iter().collect()).or_insert(0) += 1;
    }
    let mut hits: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i + 4 <= chars.len() {
        let g: String = chars[i..i + 4].iter().collect();
        if counts.get(&g).copied().unwrap_or(0) >= 2 {
            let mut end = i + 4;
            while end < chars.len() {
                let ng: String = chars[end - 3..end + 1].iter().collect();
                if counts.get(&ng).copied().unwrap_or(0) >= 2 { end += 1; } else { break; }
            }
            let phrase: String = chars[i..end].iter().collect();
            if !hits.contains(&phrase) {
                hits.push(phrase);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    hits.truncate(5);
    hits
}

/// 解析动作正文内去重时间段，返回 `(unique_action_segments, action_boundaries)`（非剪辑切点）。
fn parse_action_timecodes(action_body: &str, dur_sec: u64, tc_re: &Regex) -> (usize, Vec<f64>) {
    let mut segs: HashSet<(i64, i64)> = HashSet::new();
    let mut raw_bounds: Vec<f64> = Vec::new();
    for cap in tc_re.captures_iter(action_body) {
        let parse_t = |m: Option<regex::Match>| -> Option<f64> {
            let s = m?.as_str();
            if let Some((mm, ss)) = s.split_once(':') {
                Some(mm.parse::<f64>().ok()? * 60.0 + ss.parse::<f64>().ok()?)
            } else {
                s.parse::<f64>().ok()
            }
        };
        if let (Some(a), Some(b)) = (parse_t(cap.get(1)), parse_t(cap.get(2))) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            segs.insert(((lo * 100.0).round() as i64, (hi * 100.0).round() as i64));
            raw_bounds.push(lo);
            raw_bounds.push(hi);
        }
    }
    let dur_f = dur_sec.max(1) as f64;
    let mut bounds: Vec<f64> = Vec::new();
    raw_bounds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    for t in raw_bounds {
        if t > 0.15 && t < dur_f - 0.15 && bounds.last().is_none_or(|&prev| (t - prev).abs() > 0.15) {
            bounds.push((t * 100.0).round() / 100.0);
        }
    }
    (segs.len(), bounds)
}

mod material;

fn find_explicit_cut_hits(action_body: &str) -> Vec<String> {
    let clean = Regex::new(r"(?is)<d>.*?</d>").unwrap().replace_all(action_body, "");
    let body = clean.as_ref();
    let en_cut_re = Regex::new(
        r"(?i)\b(?:camera\s+cuts\b|cut\s+(?:to|back|close|wide|away|along)|cutaway|quick\s+(?:warning\s+)?cut|fast\s+cutaway|(?:match|jump|smash|hard)\s+cut|at\s+\d+(?:\.\d+)?s?\s+cut)\b"
    ).unwrap();
    let idiom_re = Regex::new(r"(?i)^cut\s+to\s+(?:pieces|ribbons|shreds|size|the\s+bone|the\s+chase)\b").unwrap();
    let zh_cut_re = Regex::new(r"切到|切回|切至|切近景|切远景|切特写|速切|反切|俯切|切换机位|切镜|跳切|硬切").unwrap();
    let mut hits = Vec::new();
    for m in en_cut_re.find_iter(body) {
        let tail = &body[m.start()..];
        if idiom_re.is_match(tail) || material::physical_result(&body[..m.start()], tail) {
            continue;
        }
        hits.push(m.as_str().to_string());
    }
    for m in zh_cut_re.find_iter(body) {
        hits.push(m.as_str().to_string());
    }
    hits
}

/// 返回首个命中的显式剪辑切镜短语，供程序预检与终审精确定位。
pub(super) fn first_explicit_cut_marker(action_body: &str) -> Option<String> {
    find_explicit_cut_hits(action_body).into_iter().next()
}

/// 统计正文里真正的显式剪辑切镜标记数（区分动作时间段、含 cut 的日常动作与摄影机切镜）。
pub(super) fn count_explicit_cut_markers(action_body: &str) -> usize {
    let clean = Regex::new(r"(?is)<d>.*?</d>").unwrap().replace_all(action_body, "");
    let action_body = clean.as_ref();
    let zh_shot_re = Regex::new(r"镜头\s*\d+").unwrap();
    let one_take_re = Regex::new(r"(?i)\b(?:one[- ]take|single[- ]take|continuous\s+take|unbroken\s+shot)\b|一镜到底|单镜连贯").unwrap();

    let lex_hits = find_explicit_cut_hits(action_body).len();
    let zh_shots = zh_shot_re.find_iter(action_body).count().saturating_sub(1);
    let labels = Regex::new(r"(?i)\[shot\s+\d+\]").unwrap().find_iter(action_body).count().saturating_sub(1);
    let total = lex_hits.max(zh_shots).max(labels);
    if total == 0 && one_take_re.is_match(action_body) {
        return 0;
    }
    total
}

/// 计算单镜提示词精确多方言统计结果（不把动作阶段边界直接当成摄影机切镜）。
pub fn compute_prompt_metrics(prompt: &str, dialect_id: &str, dur_sec: u64) -> PromptMetrics {
    let is_zh = dialect_id != "minimax_h3" && !prompt.contains("detailed_description:");
    let whitespace_tokens = prompt.split_whitespace().count();
    let char_count = prompt.chars().count();
    let effective_units = count_effective_units(prompt, is_zh);

    let mut sections = Map::new();
    let mut header_buf = String::new();
    let mut detail_buf = String::new();
    let mut sd_buf = String::new();
    let mut matched_h3 = false;

    let mut section = "";
    for line in prompt.lines() {
        let mut text = line.trim();
        if let Some((k, rest)) = text.split_once(':') {
            if matches!(k.trim(),
                "subject_definitions" | "summary" | "retention_analysis"
                | "detailed_description" | "overall_soundscape" | "non_diegetic_music"
            ) {
                section = k.trim();
                matched_h3 = true;
                text = rest;
            }
        }
        if section.is_empty() { continue; }
        let n = sections.get(section).and_then(Value::as_u64).unwrap_or(0);
        sections.insert(section.to_owned(), json!(n + text.split_whitespace().count() as u64));
        if section == "subject_definitions" { sd_buf.push_str(text); }
        if matches!(section, "subject_definitions" | "summary" | "retention_analysis") {
            header_buf.push(' ');
            header_buf.push_str(text);
        } else if section == "detailed_description" {
            detail_buf.push(' ');
            detail_buf.push_str(text);
        }
    }
    if !matched_h3 && !prompt.trim().is_empty() {
        sections.insert("body".to_string(), json!(effective_units));
    }

    let ref_re = Regex::new(r"@drama\{|<Picture\s+\d+>").unwrap();
    let subject_def_ref_count = ref_re.find_iter(&sd_buf).count();

    let tc_re = Regex::new(r"\b(\d{1,2}:\d{2}(?:\.\d+)?|\d+(?:\.\d+)?)\s*[-–—]\s*(\d{1,2}:\d{2}(?:\.\d+)?|\d+(?:\.\d+)?)\s*s?\b").unwrap();
    let total_timecode_mentions = tc_re.find_iter(prompt).count();
    let detail = Regex::new(r"(?ims)^\s*(?:detailed_description|integrated_multimodal_description)\s*:(.*?)(?:^\s*(?:overall_soundscape|non_diegetic_music)\s*:|\z)").unwrap();
    let action_body=detail.captures(prompt).and_then(|c|c.get(1)).map(|m|m.as_str())
        .unwrap_or(if matched_h3 { detail_buf.as_str() } else { prompt });
    let visual = Regex::new(r"(?is)<d>.*?</d>").unwrap().replace_all(action_body,"");
    let timed=Regex::new(r"(?i)\bat\s+(\d{1,2}):(\d{2}(?:\.\d+)?),?\s+(?:the\s+)?camera\s+cuts?\b").unwrap();
    let prompt_cut_times:Vec<f64>=timed.captures_iter(&visual).filter_map(|c|Some(c[1].parse::<f64>().ok()?*60.+c[2].parse::<f64>().ok()?)).collect();
    let total_timecode_mentions=total_timecode_mentions+prompt_cut_times.len();
    let (unique_action_segments, inferred_action_boundaries) = parse_action_timecodes(action_body, dur_sec, &tc_re);
    let prompt_explicit_cut_count = count_explicit_cut_markers(action_body);

    let merged_cross_section_repeats = if matched_h3 {
        merge_en_cross_repeats(&header_buf, &detail_buf)
    } else if is_zh {
        merge_zh_repeats(prompt)
    } else {
        Vec::new()
    };

    PromptMetrics {
        whitespace_tokens,
        char_count,
        effective_units,
        section_tokens: sections,
        total_timecode_mentions,
        unique_action_segments,
        inferred_action_boundaries,
        prompt_explicit_cut_count,
        prompt_cut_times,
        camera_cut_count: prompt_explicit_cut_count,
        merged_cross_section_repeats,
        subject_def_ref_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_one_take_multiple_action_segments_counts_zero_camera_cuts() {
        let p = "subject_definitions: <Subject 1> (coat) is @drama{char-001:甲}.\n\
summary: One continuous sequence.\n\
retention_analysis: Cool rain.\n\
detailed_description: 9:16, 14s, one take from inside the railing. From 1.5–6s two swings flash past. From 7–10.5s <Subject 1> stomps the anchor.\n\
overall_soundscape: rain.\n\
non_diegetic_music: N/A";
        let m = compute_prompt_metrics(p, "minimax_h3", 14);
        assert_eq!(m.unique_action_segments, 2);
        assert_eq!(m.prompt_explicit_cut_count, 0);
        assert_eq!(m.camera_cut_count, 0);
    }

    #[test]
    fn test_dedups_timecodes_and_merges_overlapping_phrases() {
        let p = "subject_definitions: <Subject 1> (silver headphones resting around neck) is @drama{char-011:孩子}; <Subject 2> (dark coat) is @drama{char-001:林}.\n\
summary: Escape beat.\n\
retention_analysis: In 10-12s keep calm expression.\n\
detailed_description: 0-2.5s: run. 2.5-5s: Cut to dodge. 5-6.5s: Fast cutaway child with silver headphones resting around neck looks up. 6.5-10s: Cut back to beam. 10-12s: pause. 12-14s: Cut along beam.\n\
overall_soundscape: rain.\n\
non_diegetic_music: N/A";
        let m = compute_prompt_metrics(p, "minimax_h3", 14);
        assert_eq!(m.total_timecode_mentions, 7);
        assert_eq!(m.unique_action_segments, 6);
        assert_eq!(m.prompt_explicit_cut_count, 4);
        assert_eq!(m.subject_def_ref_count, 2);
        assert_eq!(m.merged_cross_section_repeats, vec!["silver headphones resting around neck"]);
    }

    #[test]
    fn test_chinese_dialect_effective_units_and_cuts() {
        let p = "镜头1：雨夜长街，黑衣女子沿湿滑石板路快步推进。镜头2：她推开旧木门停顿呼吸，门轴轻响，无配乐、无字幕、无水印。";
        let m = compute_prompt_metrics(p, "seedance_2_0", 8);
        assert!(m.effective_units > 35);
        assert_eq!(m.camera_cut_count, 1);
    }
}
