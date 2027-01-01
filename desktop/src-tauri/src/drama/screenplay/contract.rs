//! 剧本与任务的交界。对白只能由编剧决定，镜头只分配声音和观看位置。
use crate::drama::{
    episode_verifier::parse_token_id_and_kind, video_prompt_adapter::VideoModelSpec,
    voice_requirements::VoiceRoster,
};
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

fn subtitle_policy(doc: &Value, issues: &mut Vec<String>) {
    if let Some(ids) = doc.pointer("/voice_policy/subtitle_only_line_ids") {
        if !ids.as_array().is_some_and(Vec::is_empty) {
            issues.push(format!("不能用字幕替代对白 {ids}"));
        }
    }
}

/// 仅排除保留给有声书的旁白卡，保留正常的画外角色、广播与跨镜原声。
pub(in crate::drama) fn screen_cast(cast: &Value) -> Value {
    let mut filtered = cast.clone();
    if let Some(rows) = filtered.get_mut("characters").and_then(Value::as_array_mut) {
        rows.retain(|c| {
            c["is_narrator"] != true
                && c["character_id"] != "char-narrator"
                && !narrator(c["name"].as_str().unwrap_or(""))
        });
    }
    filtered
}

pub(super) fn narrator(speaker: &str) -> bool {
    matches!(speaker.trim(), "旁白" | "叙述" | "叙述者" | "char-narrator")
        || speaker.trim().eq_ignore_ascii_case("narrator")
}

/// 检查控制字段，不扫描小说、角色台词、实景文字或独立的后期配乐建议。
pub(super) fn writing(doc: &Value) -> Result<(), String> {
    let mut issues = vec![];
    subtitle_policy(doc, &mut issues);
    let mut id = 0;
    for (i, b) in doc["beats"].as_array().into_iter().flatten().enumerate() {
        if overlay(b["action"].as_str().unwrap_or("")) {
            issues.push(format!("节拍 {} 动作依赖字幕", i + 1));
        }
        for l in b["lines"].as_array().into_iter().flatten() {
            id += 1;
            if narrator(l["speaker"].as_str().unwrap_or("")) {
                return Err(format!("节拍 {} 对白 {id} 使用了无旁白模式禁止的旁白声源。请重新安排声画，保留角色本人和剧情中的画外原声。", i+1));
            }
            let note = l["vocal_bracket"].as_str().unwrap_or("");
            if overlay(note)
                || note.contains("不配音")
                || note.contains("只动唇")
                || l["subtitle_only"] == true
            {
                issues.push(format!(
                    "节拍 {} 对白 {id} {} 必须原声可闻，不能用字幕替声",
                    i + 1,
                    l["speaker"]
                ));
            }
        }
    }
    finish(issues)
}

fn finish(issues: Vec<String>) -> Result<(), String> {
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues.join("；"))
    }
}

fn positive(s: &str, re: &Regex) -> bool {
    re.find_iter(s).any(|m| {
        let before = s[..m.start()].trim_end().to_lowercase();
        ![
            "无",
            "不用",
            "不",
            "禁",
            "禁止",
            "禁止使用",
            "没有",
            "不加",
            "不使用",
            "不要",
            "no",
            "without",
        ]
        .iter()
        .any(|p| before.ends_with(p))
    })
}

fn overlay(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(concat!(
        r"(?i)字幕(?:呈现|显示|出现|打出|只在|代替|替代|浮现|交代|叠加)|",
        r"(?:使用|用|以|改为|加|叠加|打出|仅|只|信息|时间|对白)字幕|",
        r"\b(?:(?:timing|title|subtitle|caption|text) overlay (?:appears|reads|shows)|(?:subtitle|caption)s? (?:appear|read|show))\b"
        )).unwrap()
    });
    positive(s, re)
}

fn score(frame: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:背景音乐|配乐|BGM|音乐)(?:急停|骤停|起|响起|让出|渐入|渐出|停下|淡出|淡入)",
        )
        .unwrap()
    });
    frame.split(['。', '；', ';']).any(|clause| {
        positive(clause, re)
            && ![
                "现场声",
                "有源音乐",
                "画内声",
                "收音机",
                "唱机",
                "音箱",
                "耳机",
                "扬声器",
                "手机里",
            ]
            .iter()
            .any(|s| clause.contains(s))
    })
}

/// 同一轮报告漏句所在拍和全部覆盖镜，避免在下一位说话人处才发现错位。
pub(super) fn planning(doc: &Value, plan: &Value, lock: bool) -> Result<(), String> {
    let mut issues = vec![];
    subtitle_policy(plan, &mut issues);
    let mut covered: HashMap<u64, Vec<String>> = HashMap::new();
    let mut heard = HashSet::new();
    for (i, t) in plan["tasks"].as_array().into_iter().flatten().enumerate() {
        for (j, s) in t["camera_shots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let loc = format!("T{:02}.C{}", i + 1, j + 1);
            for id in s["beat_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
            {
                covered.entry(id).or_default().push(loc.clone());
            }
            heard.extend(
                s["voices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["line_id"].as_u64()),
            );
            let frame = s["frame"].as_str().unwrap_or("");
            if overlay(frame) {
                issues.push(format!("{loc} 画面依赖字幕"));
            }
            if lock && score(frame) {
                issues.push(format!("{loc} 配乐指令仅可写入后期建议单"));
            }
        }
    }
    let mut id = 0;
    for (i, b) in doc["beats"].as_array().into_iter().flatten().enumerate() {
        for line in b["lines"].as_array().into_iter().flatten() {
            id += 1;
            if !heard.contains(&id) {
                let beat = (i + 1) as u64;
                let loc = covered
                    .get(&beat)
                    .map(|a| a.join(","))
                    .unwrap_or_else(|| "无覆盖镜".into());
                issues.push(format!(
                    "节拍 {beat} {loc} 漏挂对白 {id} {} {}",
                    line["speaker"], line["line"]
                ));
            }
        }
    }
    finish(issues)
}

/// 对实际引用去重。仅估计的场景候选仍供终审取舍，不能据推测删图。
pub(super) fn check_budget(
    ep: &Value,
    spec: VideoModelSpec,
    roster: &VoiceRoster,
) -> Result<(), String> {
    let mut issues = vec![];
    for (i, t) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut visual = HashSet::new();
        let mut audio = roster.required(t);
        for (is_voice, id) in t["referenced_assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|v| parse_token_id_and_kind(v.trim()))
        {
            if is_voice {
                audio.insert(id);
            } else {
                visual.insert(id);
            }
        }
        let images = visual.len() + usize::from(t["continuity_mode"] == "continue_tail");
        if images > spec.max_images
            || audio.len() > spec.max_audios
            || images + audio.len() > spec.max_total_refs
        {
            let options = super::grouping::alternatives(t, spec);
            let boundary = if options.is_empty() {
                "无可直接拆分的摄影边界，需重排机位".to_owned()
            } else {
                format!(
                    "可试排 {}，分别复算每组图、声纹和接力",
                    options.join(" 或 ")
                )
            };
            issues.push(format!(
                "T{:02} 图片 {images}/{}（含接力），声纹 {}/{}，{boundary}，保留对白与必要参考",
                i + 1,
                spec.max_images,
                audio.len(),
                spec.max_audios
            ));
        }
    }
    finish(issues)
}

/// 只查模型正文，排除对话引用中的词。
pub(super) fn final_overlay(body: &str) -> bool {
    let plain = Regex::new(r"(?is)<d>.*?</d>")
        .unwrap()
        .replace_all(body, "");
    overlay(&plain)
}
