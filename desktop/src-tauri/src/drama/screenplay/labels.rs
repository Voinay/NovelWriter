//! 只在原始占位符阶段转换经核实的全局镜号。绝不重排镜头或改写已给定的切点。
use regex::Regex;
use serde_json::Value;

/// 将本任务完整连续的全局序列改为局部序列。任何歧义交由严格校验报告。
pub(super) fn localize(block: &Value, p: &str) -> Option<String> {
    let shots = block["camera_shots"].as_array()?;
    let first = shots.first()?["shot_id"].as_u64()?;
    if first <= 1 {
        return None;
    }
    let (before, tail) = p.split_once("detailed_description:")?;
    let (body, after) = tail.split_once("overall_soundscape:")?;
    let marks: Vec<_> = Regex::new(r"(?i)\[shot\s+\d+\]")
        .unwrap()
        .find_iter(body)
        .collect();
    if marks.len() != shots.len()
        || !body[..marks[0].start()].trim().is_empty()
        || Regex::new(r"(?i)\d+:\d+|\b\d+(?:\.\d+)?\s*(?:s|seconds?)\b|\d+秒|<d>|<scenetrans>")
            .unwrap()
            .is_match(body)
    {
        return None;
    }
    let mut local = body[..marks[0].start()].to_owned();
    let slots = Regex::new(r"\[\[V\d+\]\]").unwrap();
    for (i, (shot, m)) in shots.iter().zip(&marks).enumerate() {
        let id = first.checked_add(i as u64)?;
        let action = &body[m.end()..marks.get(i + 1).map_or(body.len(), |n| n.start())];
        if shot["shot_id"] != id
            || m.as_str() != format!("[Shot {id}]")
            || !action.starts_with(char::is_whitespace)
            || action.trim().is_empty()
            || crate::drama::prompt_metrics::count_explicit_cut_markers(action) > 0
            || !slots
                .find_iter(action)
                .map(|m| m.as_str())
                .eq(shot["voices"]
                    .as_array()?
                    .iter()
                    .map(|v| v["slot"].as_str().unwrap_or("")))
        {
            return None;
        }
        local.push_str(&format!("[Shot {}]{action}", i + 1));
    }
    Some(format!(
        "{before}detailed_description:{local}overall_soundscape:{after}"
    ))
}

/// 逐镜编译。只在归属与顺序都明确时展开本镜声音槽，跨镜错位交回终审核对。
pub(super) fn render(block: &Value, body: &str) -> Option<String> {
    let shots = block["camera_shots"].as_array()?;
    let labels = Regex::new(r"(?i)\[shot\s+\d+\]").unwrap();
    let slots = Regex::new(r"\[\[V\d+\]\]").unwrap();
    let marks = labels.find_iter(body).collect::<Vec<_>>();
    if marks.is_empty() || marks.len() != shots.len() || !body[..marks[0].start()].trim().is_empty()
    {
        return None;
    }
    let mut out = String::new();
    for (i, (shot, label)) in shots.iter().zip(&marks).enumerate() {
        if label.as_str() != format!("[Shot {}]", i + 1) {
            return None;
        }
        let end = marks.get(i + 1).map_or(body.len(), |m| m.start());
        let whole = body[label.start()..end].trim();
        let raw = body[label.end()..end].trim();
        let header = super::native::header(i, shot);
        let (used_header, frame_src) = if let Some(rest) = super::cut_boundary::strip_locked_header(whole, i, shot) {
            (&whole[..whole.len() - rest.len()], rest)
        } else {
            (header.as_str(), super::patch_format::strip_echo(raw, i, &header))
        };
        let mut frame = frame_src.to_owned();
        let voices = shot["voices"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if frame.is_empty()
            || !slots
                .find_iter(&frame)
                .map(|m| m.as_str())
                .eq(voices.iter().map(|v| v["slot"].as_str().unwrap_or("")))
        {
            return None;
        }
        for voice in voices {
            frame = frame.replacen(voice["slot"].as_str()?, &super::native::speech(voice), 1);
        }
        out.push_str(used_header);
        out.push_str(&frame);
        out.push('\n');
    }
    Some(out)
}
