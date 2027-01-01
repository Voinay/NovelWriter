//! 在本地根据目标视频模型生成分镜提示词，按段保留镜内相对时码。
use super::{ms, sec, FramePlan, Shot, VideoModelSpec};
pub(super) fn format_prompt(
    shots: &[Shot],
    plans: &[FramePlan],
    tags: &[String],
    audio: &[String],
    spec: VideoModelSpec,
    lang: &str,
) -> String {
    let mut fields = Vec::new();
    let h3 = spec.id == "minimax_h3";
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
        let mut text = time
            + [
                &s.scene_heading,
                &s.shot_size,
                &s.camera_movement,
                &s.visual_action,
            ]
            .into_iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("，")
            .as_str();
        let plan = &plans[i];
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
            let voice = match d.delivery.as_deref() {
                Some("voice_over") => "旁白",
                Some("off_screen") => "画外",
                Some("phone_or_speaker") => "设备传声",
                _ => "",
            };
            let label = [d.speaker.as_str(), voice, d.vocal_note.as_deref().unwrap_or("")]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let line = &d.line;
            text.push_str(&match spec.id {
                "minimax_h3" => format!(" {label} <d>[{language}] {line}</d>"),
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
        let summary = if tags.is_empty() {
            ""
        } else {
            "[reference generation] "
        };
        let sound = shots
            .iter()
            .map(|s| s.ambient_sfx.as_str())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        let retention = if tags.is_empty() {
            "N/A"
        } else {
            "Preserve identity and appearance, follow the directed action."
        };
        format!("subject_definitions: {}\nsummary: {summary}{}\nretention_analysis: {retention}{voices}\ndetailed_description:\n{body}\noverall_soundscape: {sound}\nnon_diegetic_music: N/A",
            if defs.is_empty(){"N/A"}else{&defs},shots[0].visual_action)
    } else {
        format!(
            "{}{voices}\n{body}\n无背景音乐，无字幕叠加，无水印。",
            tags.join(" ")
        )
        .trim()
        .to_string()
    }
}
