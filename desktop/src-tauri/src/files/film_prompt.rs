//! 在本地根据目标视频模型生成分镜提示词，按段保留镜内相对时码、主体编号、画风与多视图防串图约束。
use super::{ms, sec, FramePlan, Shot, VideoModelSpec};
use std::collections::BTreeMap;

fn subject_indices_for_shot(plan: &FramePlan, tags: &[String]) -> Vec<usize> {
    let mut out = Vec::new();
    for tag in plan.required.iter().chain(&plan.optional) {
        if let Some(pos) = tags.iter().position(|t| t == tag) {
            let idx = pos + 1;
            if !out.contains(&idx) {
                out.push(idx);
            }
        }
    }
    out
}

fn collect_state_pairs(plans: &[FramePlan], tags: &[String]) -> Vec<(usize, usize)> {
    let mut by_key: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for p in plans {
        for (key, tag) in &p.states {
            if let Some(pos) = tags.iter().position(|t| t == tag) {
                let idx = pos + 1;
                let entry = by_key.entry(key.as_str()).or_default();
                if !entry.contains(&idx) {
                    entry.push(idx);
                }
            }
        }
    }
    let mut pairs = Vec::new();
    for indices in by_key.values() {
        if indices.len() >= 2 {
            pairs.push((indices[0], indices[1]));
        }
    }
    pairs
}

fn build_h3_summary(shots: &[Shot], tags: &[String]) -> String {
    let prefix = if tags.is_empty() { "" } else { "[reference generation] " };
    let joined: String = shots
        .iter()
        .map(|s| s.visual_action.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let clipped: String = joined.chars().take(180).collect();
    format!("{prefix}{clipped}")
}

fn build_h3_retention(tags: &[String], plans: &[FramePlan]) -> String {
    if tags.is_empty() {
        return "N/A".into();
    }
    let mut parts = vec![
        "Preserve each subject's identity, proportions, and materials from its reference; render one continuous live-camera frame and never reproduce multi-view turnaround sheets, 4-panel grids, labels, or neutral gray reference backgrounds.".to_string(),
    ];
    for (a, b) in collect_state_pairs(plans, tags) {
        parts.push(format!(
            "<Subject {a}> and <Subject {b}> are before/after states of the same entity, never simultaneous duplicates."
        ));
    }
    parts.join(" ")
}

pub(super) fn format_prompt(
    shots: &[Shot],
    plans: &[FramePlan],
    tags: &[String],
    audio: &[String],
    spec: VideoModelSpec,
    lang: &str,
    visual_style: &str,
) -> String {
    let mut fields = Vec::new();
    let h3 = spec.id == "minimax_h3";
    let style = visual_style.trim();
    let language = match lang {
        "en" | "en-US" => "English",
        "ja" | "ja-JP" => "Japanese",
        "zh" | "zh-CN" | "zh-TW" | "" => "Chinese",
        other => other,
    };
    let first = ms(shots[0].start_sec);
    for (i, s) in shots.iter().enumerate() {
        let time = match spec.id {
            "seedance_2_0" | "seedance_2_5" => format!("镜头 {} ", i + 1),
            _ => format!(
                "[Shot {}] {}–{}s ",
                i + 1,
                sec(ms(s.start_sec) - first),
                sec(ms(s.end_sec) - first)
            ),
        };
        let mut text = time;
        if i == 0 && !style.is_empty() {
            if h3 {
                text.push_str(&format!("Visual style: {style}. "));
            } else {
                text.push_str(&format!("画面风格：{style}。"));
            }
        }
        let plan = &plans[i];
        if h3 {
            let refs = subject_indices_for_shot(plan, tags);
            if !refs.is_empty() {
                let ref_list = refs
                    .iter()
                    .map(|n| format!("<Subject {n}>"))
                    .collect::<Vec<_>>()
                    .join(", ");
                text.push_str(&format!("Refs: {ref_list}. "));
            }
            let shot_pairs = collect_state_pairs(&plans[i..=i], tags);
            for (a, b) in shot_pairs {
                text.push_str(&format!(
                    "State transition of same subject: <Subject {a}> -> <Subject {b}>. "
                ));
            }
        }
        text.push_str(
            [
                &s.scene_heading,
                &s.shot_size,
                &s.camera_movement,
                &s.visual_action,
            ]
            .into_iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("，")
            .as_str(),
        );
        if let Some(change) = plan
            .transition
            .as_deref()
            .filter(|v| !v.is_empty() && !text.contains(*v))
        {
            text.push_str(&format!(" 状态变化 {change}。"));
        }
        let omitted = plan
            .optional
            .iter()
            .filter(|v| !tags.contains(v))
            .filter_map(|v| v.split_once(':').map(|(_, s)| s.trim_end_matches('}').to_owned()));
        let details = plan
            .text
            .iter()
            .cloned()
            .chain(omitted)
            .filter(|v| !text.contains(v))
            .collect::<Vec<_>>();
        if !details.is_empty() {
            text.push_str(&format!(" 在场细节 {}。", details.join("、")));
        }
        for d in &s.dialogue {
            let label = crate::drama::film_h3_dialogue::local_label(
                &d.speaker, d.delivery.as_deref(), d.vocal_note.as_deref(),
            );
            let line = &d.line;
            text.push_str(&match spec.id {
                "minimax_h3" => format!("\n{label} <d>[{language}] {line}</d>"),
                "happywan" => format!(" {label}：「{line}」"),
                _ => format!(" {{{label}：“{line}”}}"),
            });
        }
        if !s.ambient_sfx.trim().is_empty() {
            text.push_str(&match spec.id {
                "happywan" => format!(" {{{}}}", s.ambient_sfx),
                "minimax_h3" => format!(" Sound: {}", s.ambient_sfx),
                _ => format!(" <{}>", s.ambient_sfx),
            });
        }
        if !s.transition.is_empty() {
            text.push_str(&format!(" · {}", s.transition));
        }
        fields.push(text);
    }
    let body = fields.join("\n");
    let voices = if audio.is_empty() {
        String::new()
    } else if h3 {
        format!(
            "\nVoice timbre only, follow the scripted lines. {}",
            audio.join(" ")
        )
    } else {
        format!("\n声纹参考{}，只用于对应台词的音色。", audio.join("、"))
    };
    if h3 {
        let defs = tags
            .iter()
            .enumerate()
            .map(|(i, tag)| format!("<Subject {}> is {tag}", i + 1))
            .collect::<Vec<_>>()
            .join("; ");
        let summary = build_h3_summary(shots, tags);
        let sound = shots
            .iter()
            .map(|s| s.ambient_sfx.as_str())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        let retention = build_h3_retention(tags, plans);
        format!(
            "subject_definitions: {}\nsummary: {summary}\nretention_analysis: {retention}{voices}\ndetailed_description:\n{body}\noverall_soundscape: {sound}\nnon_diegetic_music: N/A",
            if defs.is_empty() { "N/A" } else { &defs }
        )
    } else {
        format!(
            "{}{voices}\n{body}\n无背景音乐，无字幕叠加，无水印。",
            tags.join(" ")
        )
        .trim()
        .to_string()
    }
}
