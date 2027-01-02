//! 短片正式交付的确定性提示词验收合同（覆盖 MiniMax H3 六段结构、逐镜序/精确时码/主体绑定与逐镜对白归属）。
//!
//! 关键不变量：
//! 1. 正式状态（`adapted_formal`）只能由通过本模块验证的输出产生，绝不以请求标志代替结果验收；
//! 2. 逐镜校验 `[Shot 1..=M]` 精确顺序、主时码精度、镜内所有子时码不越界，以及每镜专属 `<Subject N>` 与逐镜对白；
//! 3. 对白严格限定在所属镜头正文，精确对比正文并按紧邻说话人子句核验归属（绝不把 `(S1)` 声道号与 `<Subject 1>` 混为一谈）。

use crate::drama::film_h3_dialogue::Speakers;
use crate::response::{AppError, AppResult};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

const H3_SECTIONS: [&str; 6] = [
    "subject_definitions",
    "summary",
    "retention_analysis",
    "detailed_description",
    "overall_soundscape",
    "non_diegetic_music",
];

static H3_HEADING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*(subject_definitions|summary|retention_analysis|detailed_description|overall_soundscape|non_diegetic_music):[ \t]*").unwrap()
});
static SUBJECT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<Subject\s+(\d+)>").unwrap());
static SHOT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[Shot\s+(\d+)\]").unwrap());
static TIME_RANGE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*[–—-]\s*(\d+(?:\.\d+)?)\s*s\b").unwrap());
static DRAMA_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@drama\{[^{}]+\}").unwrap());

struct H3Sections<'a> {
    subject_definitions: &'a str,
    #[allow(dead_code)]
    summary: &'a str,
    retention_analysis: &'a str,
    detailed_description: &'a str,
    #[allow(dead_code)]
    overall_soundscape: &'a str,
    non_diegetic_music: &'a str,
}

fn parse_h3_sections(prompt: &str) -> Result<H3Sections<'_>, String> {
    let matches: Vec<_> = H3_HEADING_RE.captures_iter(prompt).collect();
    if matches.len() != H3_SECTIONS.len() {
        return Err(format!("H3 必须包含完整 6 段结构（实际仅匹配 {} 段）", matches.len()));
    }
    let mut bodies = [""; 6];
    for (i, expected) in H3_SECTIONS.iter().enumerate() {
        let cap = &matches[i];
        if &cap[1] != *expected {
            return Err(format!("H3 第 {} 段应为 {expected}:，实际为 {}:", i + 1, &cap[1]));
        }
        let start = cap.get(0).unwrap().end();
        let end = if i + 1 < matches.len() { matches[i + 1].get(0).unwrap().start() } else { prompt.len() };
        let body = prompt[start..end].trim();
        if body.is_empty() {
            return Err(format!("H3 字段 {expected}: 不能为空"));
        }
        bodies[i] = body;
    }
    Ok(H3Sections {
        subject_definitions: bodies[0],
        summary: bodies[1],
        retention_analysis: bodies[2],
        detailed_description: bodies[3],
        overall_soundscape: bodies[4],
        non_diegetic_music: bodies[5],
    })
}

fn visual_tags_of(block: &Value) -> Vec<&str> {
    block["referenced_assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|t| !t.contains("#voice/"))
        .collect()
}

fn verify_h3_subjects(secs: &H3Sections<'_>, visual_tags: &[&str]) -> Result<(), String> {
    let count = visual_tags.len();
    let def_nums: Vec<usize> = SUBJECT_RE
        .captures_iter(secs.subject_definitions)
        .filter_map(|c| c[1].parse::<usize>().ok())
        .collect();
    let def_tags: Vec<&str> = DRAMA_TAG_RE.find_iter(secs.subject_definitions).map(|m| m.as_str()).collect();
    if count == 0 {
        if !def_nums.is_empty() {
            return Err("无视觉参考时 subject_definitions 不得定义虚拟 <Subject N>".into());
        }
    } else {
        let expected: Vec<usize> = (1..=count).collect();
        if def_nums != expected || def_tags != visual_tags {
            return Err("subject_definitions 中的 <Subject N> 与本段视觉引用列表不一致".into());
        }
    }

    let mut used_in_body = BTreeSet::new();
    for (area, text) in [("retention_analysis", secs.retention_analysis), ("detailed_description", secs.detailed_description)] {
        for cap in SUBJECT_RE.captures_iter(text) {
            let n = cap[1].parse::<usize>().unwrap_or(0);
            if n == 0 || n > count {
                return Err(format!("{area} 引用了未定义的 <Subject {n}>（本段仅定义 {count} 个主体）"));
            }
            if area == "detailed_description" {
                used_in_body.insert(n);
            }
        }
    }
    if count > 0 && used_in_body.len() < count {
        return Err(format!("detailed_description 必须实际引用全部 {count} 个已定义主体（当前仅使用 {} 个）", used_in_body.len()));
    }
    Ok(())
}

fn verify_h3_shots_clock_and_dialogue(secs: &H3Sections<'_>, source: &Value, visual_tags: &[&str]) -> Result<(), String> {
    let cams = source["camera_shots"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let max_sec = source["generation_duration_sec"]
        .as_f64()
        .or_else(|| source["duration_sec"].as_f64())
        .unwrap_or(15.0);
    let target_dur = source["target_duration_sec"]
        .as_f64()
        .or_else(|| cams.last().and_then(|c| c["end_ms"].as_f64()).map(|ms| ms / 1000.0))
        .unwrap_or(max_sec);
    let has_tail_pad = max_sec > target_dur + 0.05;

    let mut speakers = Speakers::default();
    if !cams.is_empty() {
        let shot_hits: Vec<(usize, usize, usize)> = SHOT_RE
            .captures_iter(secs.detailed_description)
            .map(|c| {
                let m = c.get(0).unwrap();
                (c[1].parse::<usize>().unwrap_or(0), m.start(), m.end())
            })
            .collect();
        let found_nums: Vec<usize> = shot_hits.iter().map(|(n, _, _)| *n).collect();
        let expected_nums: Vec<usize> = (1..=cams.len()).collect();
        if found_nums != expected_nums {
            return Err(format!("detailed_description 镜号序列须精确为 1..={}（实际为 {:?}）", cams.len(), found_nums));
        }

        let head = &secs.detailed_description[..shot_hits[0].1];
        if head.contains("<d>") || head.contains("</d>") {
            return Err("第一镜前出现未归属的对白".into());
        }
        let tag_to_sub: HashMap<&str, usize> = visual_tags.iter().enumerate().map(|(i, t)| (*t, i + 1)).collect();
        let mut prev_end: Option<f64> = None;
        let has_per_shot_voices = cams.iter().any(|c| c.get("voices").is_some());

        for (i, cam) in cams.iter().enumerate() {
            let slice_start = shot_hits[i].2;
            let slice_end = if i + 1 < shot_hits.len() { shot_hits[i + 1].1 } else { secs.detailed_description.len() };
            let slice = &secs.detailed_description[slice_start..slice_end];

            let mut ranges = TIME_RANGE_RE.captures_iter(slice);
            let Some(first) = ranges.next() else {
                return Err(format!("[Shot {}] 缺少起止时码（如 0–6s）", i + 1));
            };
            let s: f64 = first[1].parse().unwrap_or(-1.0);
            let e: f64 = first[2].parse().unwrap_or(-1.0);
            if s < 0.0 || e <= s || e > max_sec + 0.15 {
                return Err(format!("[Shot {}] 主时码 {}–{}s 非法或超出上限 ({max_sec:.1}s)", i + 1, &first[1], &first[2]));
            }
            if i == 0 && s > 0.15 {
                return Err(format!("[Shot 1] 起始时码应从 0s 开始（实际为 {}s）", &first[1]));
            }
            if let Some(pe) = prev_end {
                if (s - pe).abs() > 0.15 {
                    return Err(format!("[Shot {}] 起始时码 {}s 与前镜结束 {pe:.1}s 不连续", i + 1, &first[1]));
                }
            }
            if let (Some(ems_s), Some(ems_e)) = (cam["start_ms"].as_f64(), cam["end_ms"].as_f64()) {
                let exp_s = ems_s / 1000.0;
                let exp_e = ems_e / 1000.0;
                if (s - exp_s).abs() > 0.15 {
                    return Err(format!("[Shot {}] 起始时码 {}s 偏离分镜计划 {exp_s:.1}s", i + 1, &first[1]));
                }
                let is_last = i + 1 == cams.len();
                let end_ok = if is_last && has_tail_pad {
                    (e - exp_e).abs() <= 0.15 || (e - max_sec).abs() <= 0.15
                } else {
                    (e - exp_e).abs() <= 0.15
                };
                if !end_ok {
                    return Err(format!("[Shot {}] 结束时码 {}s 未对齐分镜计划 {exp_e:.1}s", i + 1, &first[2]));
                }
            }
            for sub in ranges {
                let sub_s: f64 = sub[1].parse().unwrap_or(-1.0);
                let sub_e: f64 = sub[2].parse().unwrap_or(-1.0);
                if sub_s < s - 0.05 || sub_e <= sub_s || sub_e > e + 0.05 {
                    return Err(format!("[Shot {}] 镜内子时码 {}–{}s 超出本镜范围 ({s:.1}–{e:.1}s)", i + 1, &sub[1], &sub[2]));
                }
            }
            prev_end = Some(e);

            if let Some(arr) = cam.get("visual_tags").and_then(Value::as_array) {
                let allowed: BTreeSet<usize> = arr.iter().filter_map(Value::as_str).filter_map(|t| tag_to_sub.get(t).copied()).collect();
                let used: BTreeSet<usize> = SUBJECT_RE.captures_iter(slice).filter_map(|c| c[1].parse::<usize>().ok()).collect();
                if let Some(extra) = used.difference(&allowed).next() {
                    return Err(format!("[Shot {}] 误绑定了不属于本镜的 <Subject {extra}>", i + 1));
                }
                if let Some(missing) = allowed.difference(&used).next() {
                    return Err(format!("[Shot {}] 漏掉了本镜计划参考 <Subject {missing}>", i + 1));
                }
            }

            if has_per_shot_voices {
                speakers.verify(&format!("[Shot {}]", i + 1), slice, visual_tags, &cam["voices"])?;
            }
        }
        if prev_end.unwrap_or(0.0) < target_dur - 0.15 {
            return Err(format!("detailed_description 末镜时码未覆盖有效时长 ({target_dur:.1}s)"));
        }
        if has_per_shot_voices {
            return Ok(());
        }
    } else {
        let mut last_end = 0.0_f64;
        let mut any_time = false;
        for cap in TIME_RANGE_RE.captures_iter(secs.detailed_description) {
            any_time = true;
            let start: f64 = cap[1].parse().unwrap_or(0.0);
            let end: f64 = cap[2].parse().unwrap_or(0.0);
            if end <= start || end > max_sec + 0.15 {
                return Err(format!("detailed_description 时码 {}–{}s 超出上限 ({max_sec:.1}s)", &cap[1], &cap[2]));
            }
            last_end = last_end.max(end);
        }
        if any_time && target_dur > 0.0 && last_end < target_dur - 0.15 {
            return Err(format!("detailed_description 时码仅覆盖到 {last_end:.1}s，未覆盖 {target_dur:.1}s"));
        }
    }

    speakers.verify("detailed_description", secs.detailed_description, visual_tags, &source["dialogue_lines"])
}

/// 严格校验单块转写结果是否符合目标方言的正式交付合同。
pub(super) fn verify_adapted_block(block_index: usize, source: &Value, prompt: &str, dialect: &str) -> AppResult<()> {
    let wrap = |reason: String| AppError::llm(format!("第 {} 段正式提示词未通过合同校验：{reason}", block_index + 1));
    if dialect == "minimax_h3" {
        let secs = parse_h3_sections(prompt).map_err(wrap)?;
        for mark in ["<d>", "</d>"] {
            if prompt.matches(mark).count() != secs.detailed_description.matches(mark).count() {
                return Err(wrap("对白只能出现在 detailed_description 中".into()));
            }
        }
        let visual_tags = visual_tags_of(source);
        verify_h3_subjects(&secs, &visual_tags).map_err(wrap)?;
        verify_h3_shots_clock_and_dialogue(&secs, source, &visual_tags).map_err(wrap)?;
        if source["no_sub_no_bgm_lock"].as_bool() == Some(true) {
            let music_lower = secs.non_diegetic_music.trim().to_ascii_lowercase();
            if !matches!(music_lower.as_str(), "n/a" | "none" | "n/a." | "none.") {
                return Err(wrap("无配乐锁开启时 non_diegetic_music 须为 N/A".into()));
            }
        }
        return Ok(());
    }
    let mut rest = prompt;
    for d in source["dialogue_lines"].as_array().into_iter().flatten() {
        let line = d["line"].as_str().unwrap_or("");
        if !line.is_empty() {
            rest = rest.split_once(line).ok_or_else(|| wrap(format!("缺少逐字对白「{line}」")))?.1;
        }
    }
    Ok(())
}
