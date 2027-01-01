//! 0ms 确定性导演分镜体检器（仅警示与定位，绝不阻断用户保存或强制修改）。
//!
//! 覆盖历轮（R62–R79）反复暴露的客观执行硬伤：
//! 1. 空分镜、非法单镜时长、相邻镜头时间码断档或重叠；
//! 2. 单镜发声语速超载（如 6.5 秒塞 66 字）与叠字字幕阅读超载；
//! 3. 单镜正文中暗藏多次硬切/反打/跳切；
//! 4. 无对白/默片委托中出现发声台词、总时长大幅偏离目标预算、说话人未登记到出镜资产。

use serde_json::json;
use std::collections::{BTreeMap, HashSet};

use super::prod_refs::{is_non_visual_delivery, lint_storyboard_references, FilmCoreAsset};
use super::prod_types::{
    compute_total_duration_sec, FilmStoryboardLintWarning, FilmStoryboardShot,
};
use super::ShortFilmCommission;
use crate::novel::adaptation_goal::AdaptationGoal;
use crate::novel::cut_length::DurationMode;

const MULTI_CUT_MARKERS: &[&str] = &[
    "切至", "切回", "反打", "转切", "快切", "跳切", "镜头切", "切到", "再切", "闪切",
    "cut to", "match cut", "jump cut",
];

const SHOT_SIZE_MARKERS: &[&str] = &[
    "大特写", "特写", "近景", "中近景", "中景", "全景", "远景", "大远景",
];

/// 统计实际发声/阅读单元数：剔除全半角标点、空白与括号内表演/语气提示（如 `（轻笑）`、`[停顿]`）。
pub fn count_spoken_units(raw: &str) -> usize {
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    let mut cjk = 0usize;
    let mut in_ascii_word = false;
    let mut ascii_words = 0usize;

    for ch in raw.chars() {
        match ch {
            '(' | '（' => {
                depth_paren += 1;
                in_ascii_word = false;
                continue;
            }
            ')' | '）' => {
                depth_paren = depth_paren.saturating_sub(1);
                continue;
            }
            '[' | '【' => {
                depth_bracket += 1;
                in_ascii_word = false;
                continue;
            }
            ']' | '】' => {
                depth_bracket = depth_bracket.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth_paren > 0 || depth_bracket > 0 {
            continue;
        }
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3400}'..='\u{4DBF}').contains(&ch) {
            cjk += 1;
            in_ascii_word = false;
        } else if ch.is_ascii_alphanumeric() {
            if !in_ascii_word {
                ascii_words += 1;
                in_ascii_word = true;
            }
        } else {
            in_ascii_word = false;
        }
    }
    cjk + ascii_words
}

fn is_silent_commission(c: &ShortFilmCommission) -> bool {
    let goal = AdaptationGoal::for_short(c.delivery_goal, c.story_type.as_deref().unwrap_or(""));
    goal == AdaptationGoal::Silent
        || c.sound
            .as_ref()
            .is_some_and(|s| s.no_dialogue || s.no_character_voice)
}

fn detect_hidden_multi_cut(shot: &FilmStoryboardShot) -> Option<String> {
    let combined = format!("{} {}", shot.camera_movement, shot.visual_action);
    let low = combined.to_ascii_lowercase();
    for marker in MULTI_CUT_MARKERS {
        if low.contains(marker) {
            return Some(format!("命中切镜词「{marker}」"));
        }
    }
    let mut distinct_sizes = HashSet::new();
    for sz in SHOT_SIZE_MARKERS {
        if shot.visual_action.contains(sz) {
            distinct_sizes.insert(*sz);
        }
    }
    if distinct_sizes.len() >= 2
        && ["随后", "接着", "→", "->"].iter().any(|k| shot.visual_action.contains(k))
    {
        let mut names: Vec<&str> = distinct_sizes.into_iter().collect();
        names.sort_unstable();
        return Some(format!("单镜内出现多个景别切换（{}）", names.join(" / ")));
    }
    None
}

fn is_off_screen_or_non_visual(delivery: Option<&str>) -> bool {
    is_non_visual_delivery(delivery) || matches!(delivery.map(str::trim), Some("off_screen"))
}

fn matches_character_entry(entry: &str, speaker: &str) -> bool {
    entry == speaker
        || entry
            .split(['（', '('])
            .next()
            .map(str::trim)
            .is_some_and(|base| !base.is_empty() && base == speaker)
}

fn warn_item(
    code: &str,
    severity: &str,
    shot: Option<&FilmStoryboardShot>,
    message: String,
    metrics: Option<BTreeMap<String, serde_json::Value>>,
) -> FilmStoryboardLintWarning {
    FilmStoryboardLintWarning {
        code: code.into(),
        severity: severity.into(),
        shot_id: shot.map(|s| s.shot_id.clone()),
        shot_number: shot.map(|s| s.shot_number),
        message,
        metrics,
    }
}

/// 对分镜执行全量 0ms 确定性体检，返回按严重程度与镜号有序排列的警示列表。
pub fn lint_storyboard(
    shots: &[FilmStoryboardShot],
    commission: &ShortFilmCommission,
) -> Vec<FilmStoryboardLintWarning> {
    let mut out = Vec::new();
    if shots.is_empty() {
        out.push(warn_item(
            "empty_storyboard",
            "error",
            None,
            "分镜为空，至少需要 1 个有效镜头才能进入交付与导出。".into(),
            None,
        ));
        return out;
    }

    let silent = is_silent_commission(commission);
    if shots[0].start_sec.abs() >= 0.0005 {
        let mut m = BTreeMap::new();
        m.insert("startSec".into(), json!(shots[0].start_sec));
        out.push(warn_item(
            "first_shot_nonzero_start",
            "info",
            Some(&shots[0]),
            format!("首镜起始时间码为 {:.3}s，通常建议从 0.0s 起算。", shots[0].start_sec),
            Some(m),
        ));
    }

    for (idx, shot) in shots.iter().enumerate() {
        let dur = if shot.duration_sec > 0.0 { shot.duration_sec } else { shot.end_sec - shot.start_sec };
        if shot.end_sec <= shot.start_sec || dur <= 0.0 {
            let m = BTreeMap::from([("startSec".into(), json!(shot.start_sec)), ("endSec".into(), json!(shot.end_sec))]);
            out.push(warn_item(
                "invalid_duration",
                "error",
                Some(shot),
                format!("镜 {} 时码非法（{:.3}s–{:.3}s），结束时间须大于起始时间。", shot.shot_number, shot.start_sec, shot.end_sec),
                Some(m),
            ));
        }

        if idx > 0 {
            let prev = &shots[idx - 1];
            let delta = shot.start_sec - prev.end_sec;
            if delta.abs() >= 0.0005 {
                let kind = if delta > 0.0 { "断档" } else { "重叠" };
                let severity = if delta < -0.5 || delta > 1.5 { "error" } else { "warning" };
                let m = BTreeMap::from([
                    ("prevEndSec".into(), json!(prev.end_sec)),
                    ("startSec".into(), json!(shot.start_sec)),
                    ("deltaSec".into(), json!((delta * 1000.0).round() / 1000.0)),
                ]);
                out.push(warn_item(
                    "timecode_gap_or_overlap",
                    severity,
                    Some(shot),
                    format!(
                        "镜 {} 与前镜 {} 存在 {:.3}s 时间码{}（前镜止于 {:.3}s，本镜起于 {:.3}s）。",
                        shot.shot_number, prev.shot_number, delta.abs(), kind, prev.end_sec, shot.start_sec
                    ),
                    Some(m),
                ));
            }
        }

        if shot.visual_action.trim().is_empty() {
            out.push(warn_item(
                "missing_visual_action",
                "warning",
                Some(shot),
                format!("镜 {} 缺少可见画面动作描述。", shot.shot_number),
                None,
            ));
        }

        // 发声台词检查：默片违规 + 语速超载 + 说话人未入镜/未登记
        let spoken_units: usize = shot.dialogue.iter().map(|d| count_spoken_units(&d.line)).sum();
        if silent && spoken_units > 0 {
            let mut m = BTreeMap::new();
            m.insert("spokenUnits".into(), json!(spoken_units));
            out.push(warn_item(
                "dialogue_in_silent_mode",
                "error",
                Some(shot),
                format!("镜 {} 包含约 {} 字发声台词，但当前委托为无对白/默片约束。", shot.shot_number, spoken_units),
                Some(m),
            ));
        } else if spoken_units > 0 && dur > 0.0 {
            let cps = (spoken_units as f64) / dur;
            let severe = cps > 7.0 || (spoken_units > 45 && dur < 8.0);
            let warn = cps > 5.2 || (spoken_units >= 18 && dur < 3.5);
            if severe || warn {
                let mut m = BTreeMap::new();
                m.insert("spokenUnits".into(), json!(spoken_units));
                m.insert("durationSec".into(), json!((dur * 1000.0).round() / 1000.0));
                m.insert("charsPerSec".into(), json!((cps * 10.0).round() / 10.0));
                out.push(warn_item(
                    "dialogue_rate_overload",
                    if severe { "error" } else { "warning" },
                    Some(shot),
                    format!(
                        "镜 {} 台词语速偏高：{:.3}s 内含约 {} 字（{:.1} 字/秒），建议拆镜、拉长时长或精简台词。",
                        shot.shot_number, dur, spoken_units, cps
                    ),
                    Some(m),
                ));
            }
        }

        // 叠字/字幕阅读速度检查（如片尾信息卡 8 秒塞 135 字）
        let sub_units = count_spoken_units(&shot.subtitle_text);
        if sub_units >= 16 && dur > 0.0 {
            let sub_cps = (sub_units as f64) / dur;
            if sub_cps > 6.5 {
                let mut m = BTreeMap::new();
                m.insert("subtitleUnits".into(), json!(sub_units));
                m.insert("durationSec".into(), json!((dur * 1000.0).round() / 1000.0));
                m.insert("charsPerSec".into(), json!((sub_cps * 10.0).round() / 10.0));
                out.push(warn_item(
                    "subtitle_rate_overload",
                    if sub_cps > 10.0 { "error" } else { "warning" },
                    Some(shot),
                    format!(
                        "镜 {} 画面文字/字幕过密：{:.3}s 内约 {} 字（{:.1} 字/秒），观众可能来不及读完。",
                        shot.shot_number, dur, sub_units, sub_cps
                    ),
                    Some(m),
                ));
            }
        }

        if let Some(reason) = detect_hidden_multi_cut(shot) {
            out.push(warn_item(
                "hidden_multi_cut",
                "warning",
                Some(shot),
                format!("镜 {} 疑似在单镜号内夹带多次切镜（{}），建议拆分为独立镜号以利实拍或 AI 生成。", shot.shot_number, reason),
                None,
            ));
        }

        // 说话人资产对齐提示（仅核对出镜台词；跳过画外声/设备播报/旁白、已声明 voiceOnlySpeakers 与局部括号标签）
        let char_entries: Vec<&str> = shot.characters.iter().map(String::as_str).map(str::trim).filter(|s| !s.is_empty()).collect();
        let voice_only: HashSet<&str> = shot
            .reference_intent
            .as_ref()
            .map(|ri| ri.voice_only_speakers.iter().map(String::as_str).map(str::trim).collect())
            .unwrap_or_default();
        for d in &shot.dialogue {
            let spk = d.speaker.trim();
            if !spk.is_empty()
                && !char_entries.iter().any(|c| matches_character_entry(c, spk))
                && !voice_only.contains(spk)
                && !is_off_screen_or_non_visual(d.delivery.as_deref())
                && !spk.contains("画外")
                && !spk.contains("广播")
                && !spk.contains("旁白")
            {
                out.push(warn_item(
                    "speaker_not_in_characters",
                    "info",
                    Some(shot),
                    format!("镜 {} 说话人「{}」未列在本镜 characters 列表中（导出配音前请确认）。", shot.shot_number, spk),
                    None,
                ));
            }
        }
    }

    // 目标时长预算偏差检查
    if commission.target_duration_sec > 0 {
        let target = commission.target_duration_sec as f64;
        let total = compute_total_duration_sec(shots);
        let mode = commission.duration_mode.unwrap_or_default();
        let deviated = match mode {
            DurationMode::Exact => (total - target).abs() >= 0.0005,
            DurationMode::Ceiling => total > target,
            DurationMode::Reference => (total - target).abs() > target * 0.35,
        };
        if deviated {
            let mut m = BTreeMap::new();
            m.insert("targetSec".into(), json!(target));
            m.insert("totalSec".into(), json!(total));
            out.push(warn_item(
                "duration_budget_deviation",
                "warning",
                None,
                format!("分镜总时长 {:.3}s，未匹配委托时长 {}s，请核对节奏与预算。", total, commission.target_duration_sec),
                Some(m),
            ));
        }
    }

    out
}

/// 全量 0ms 体检（含可选核心资产与逐镜参考意图自洽核对，不设统一图数配额）。
pub fn lint_storyboard_full(
    shots: &[FilmStoryboardShot],
    core_assets: Option<&[FilmCoreAsset]>,
    commission: &ShortFilmCommission,
) -> Vec<FilmStoryboardLintWarning> {
    let mut out = lint_storyboard(shots, commission);
    out.extend(lint_storyboard_references(shots, core_assets));
    out
}
