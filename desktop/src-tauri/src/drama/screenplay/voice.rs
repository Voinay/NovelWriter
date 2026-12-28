//! 镜内先声后入画。时间相对本摄影镜头，不以整镜可见名单猜测发声时的口型。
use serde_json::Value;

fn describes_visible_mouth(text: &str) -> bool {
    let low = text.to_lowercase();
    for cue in ["口型同步", "清楚张嘴", "清晰张嘴", "正脸开口", "嘴唇张合", "mouth open speaking", "lips moving clearly"] {
        if let Some(at) = low.find(cue) {
            let before = &low[..at];
            let negated = ["不", "无", "未", "没", "遮", "背", "no ", "not ", "without ", "out of view"]
                .iter()
                .any(|n| before.ends_with(n));
            if !negated {
                return true;
            }
        }
    }
    false
}

fn is_partial_view_voice(v: &Value) -> bool {
    v.get("partial_view").is_some() || v["mouth_visible"] == false
}

fn describes_partial_body_or_occlusion(desc: &str) -> bool {
    let low = desc.to_lowercase();
    [
        "手", "指", "臂", "腕", "肩", "背", "袖", "衣", "腿", "脚", "靴", "影", "侧影", "剪影", "轮廓",
        "遮", "挡", "后脑", "头顶", "局部", "入画", "不见嘴", "背对",
        "hand", "finger", "arm", "wrist", "shoulder", "back", "sleeve", "leg", "foot", "boot",
        "shadow", "silhouette", "occlud", "hidden", "out of view", "off-camera", "partial", "over-the-shoulder",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

/// 无显式时序时维持严格校验。局部入画（如仅手/背影/肩部）允许画外声，无需逐字照抄 frame，但须有真实局部/遮挡依据且严禁与露嘴/口型/入画冲突。
pub(super) fn validate(
    shot: &Value,
    v: &Value,
    name: &str,
    kind: &str,
) -> Result<(), &'static str> {
    let seen = shot["visible"]
        .as_array()
        .is_some_and(|a| a.iter().any(|n| n == name));
    let mode = v["mode"].as_str().unwrap_or("");
    if v.get("speaker").is_some_and(|s| s != name)
        || !matches!(mode, "sync" | "offscreen" | "memory" | "object" | "device")
        || (mode == "sync" && (!seen || !matches!(kind, "named_character" | "named_announcer")))
        || (mode == "sync" && v["mouth_visible"] == false)
    {
        return Err("发声人、可见性或口型矛盾");
    }
    if is_partial_view_voice(v) {
        let desc = v
            .get("partial_view")
            .or_else(|| v.get("visible_part"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let frame = shot["frame"].as_str().unwrap_or("");
        let grounded = desc.is_some_and(|s| frame.contains(s) || describes_partial_body_or_occlusion(s));
        if !seen
            || mode != "offscreen"
            || !matches!(
                kind,
                "named_character" | "named_offscreen" | "named_announcer"
            )
            || v.get("reveal").is_some()
            || !grounded
            || desc.is_some_and(describes_visible_mouth)
            || describes_visible_mouth(frame)
        {
            return Err("局部可见须为画外具名发声者且写明入画部位，不得露嘴或同时指定入画/口型");
        }
        return Ok(());
    }
    let Some(w) = v.get("reveal") else {
        return if seen && mode == "offscreen" {
            Err("画外声源同镜可见，缺少入画时序 reveal")
        } else {
            Ok(())
        };
    };
    if !seen
        || mode != "offscreen"
        || !matches!(
            kind,
            "named_character" | "named_offscreen" | "named_announcer"
        )
    {
        return Err("入画时序仅用于同镜先声后现的具名声源");
    }
    let ms = |k: &str| w[k].as_u64().ok_or("缺少镜内毫秒时刻");
    let (start, end, enter) = (ms("start_ms")?, ms("end_ms")?, ms("enter_ms")?);
    let duration = shot["duration_ms"].as_u64().unwrap_or(0);
    let hidden = w
        .get("mouth_hidden")
        .map_or(Some(false), Value::as_bool)
        .ok_or("mouth_hidden 需为布尔值")?;
    if start >= end
        || start >= enter
        || end > duration
        || enter >= duration
        || (enter < end && !hidden)
    {
        return Err("入画时序越界或发声中露嘴");
    }
    Ok(())
}

/// 不为入画豁免禁入限制。同一声源的首次入画时刻唯一。
pub(super) fn check_shot(task: &Value, shot: &Value) -> Result<(), String> {
    let mut last_end = 0;
    let mut reveals = std::collections::HashSet::new();
    for scope in [task, shot] {
        for n in scope["forbid_entities"].as_array().into_iter().flatten() {
            if shot["visible"].as_array().is_some_and(|v| v.contains(n)) {
                return Err(format!("禁入对象 {n} 出现在画内"));
            }
        }
    }
    for v in shot["voices"].as_array().into_iter().flatten() {
        if is_partial_view_voice(v)
            && shot["voices"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|other| {
                    other["speaker"] == v["speaker"]
                        && (other["mode"] == "sync" || other.get("reveal").is_some())
                })
        {
            return Err(format!("{} 同镜全程遮嘴与入画或口型冲突", v["speaker"]));
        }
        if v["mode"] == "sync" {
            reveals.insert(&v["speaker"]);
        }
        if let Some(w) = v.get("reveal") {
            if w["start_ms"].as_u64().unwrap_or(0) < last_end
                || !reveals.insert(&v["speaker"])
                || (v["from_previous"] == true && w["start_ms"] != 0)
                || (v["continues"] == true && w["end_ms"] != shot["duration_ms"])
            {
                return Err(format!(
                    "对白 {} 入画时序重复、乱序或跨切不连续",
                    v["line_id"]
                ));
            }
            last_end = w["end_ms"].as_u64().unwrap_or(0);
        }
    }
    Ok(())
}

/// 口型与出场顺序直接进入模型正文，两端按同一模板复核。
pub(super) fn lead(v: &Value) -> String {
    if is_partial_view_voice(v) {
        return "Only part of the speaker is in frame, mouth out of view throughout this shot. "
            .into();
    }
    let Some(w) = v.get("reveal") else {
        return String::new();
    };
    let end = w["end_ms"].as_u64().unwrap_or_default();
    let enter = w["enter_ms"].as_u64().unwrap_or_default();
    let start = w["start_ms"].as_u64().unwrap_or_default();
    let action = if enter < end {
        "enters with mouth out of view through the line"
    } else {
        "appears only after the line"
    };
    format!(
        "Within this shot, voice at {:.3}-{:.3}s starts off screen, speaker {action} at {:.3}s. ",
        start as f64 / 1000.,
        end as f64 / 1000.,
        enter as f64 / 1000.
    )
}

/// 简写只定位原句内唯一停顿，不自行替换标点或重排台词。
pub(super) fn prefix<'a>(rest: &'a str, v: &Value) -> Result<&'a str, &'static str> {
    let mark = v["through"].as_str().unwrap_or("");
    if v.get("part").is_some()
        || !matches!(
            mark,
            "，" | "。" | "；" | "？" | "！" | "——" | "," | ";" | "?" | "!" | "—"
        )
        || rest.matches(mark).count() != 1
    {
        return Err("停顿不唯一或与 part 冲突，请给出逐字片段");
    }
    let (front, back) = rest.split_once(mark).unwrap();
    if [front, back]
        .iter()
        .any(|s| s.chars().filter(|c| c.is_alphanumeric()).count() < 3)
    {
        return Err("停顿过短，需导演用 part 明确断点");
    }
    Ok(&rest[..front.len() + mark.len()])
}
