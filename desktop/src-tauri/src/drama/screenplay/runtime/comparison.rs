//! 按原文证据对照两版片长。跨拍镜头只计一次。引文不唯一或原稿已变时，不推测删改原因。
use super::super::{boundaries, sha256_hex};
use serde_json::{json, Value};

/// 只跟踪支撑对照的时钟和创作数据。WebView 往返的浮点秒数统一量化。
pub(super) fn signature(ep: &Value) -> String {
    let rows: Vec<_> = ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| {
            let shots: Vec<_> = b["camera_shots"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| json!([s["duration_ms"], s["beat_ids"], s["frame"], s["voices"]]))
                .collect();
            json!([
                boundaries::task_ms(b),
                shots,
                b["beat_summary"],
                b["dialogue_lines"]
            ])
        })
        .collect();
    sha256_hex(&json!([ep["screenplay"]["beats"], rows]).to_string())
}

struct Span {
    range: Option<(usize, usize)>,
    title: String,
    ms: [u64; 2],
    count: [u32; 2],
    detail: [String; 2],
}

fn short(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = chars.by_ref().take(68).collect::<String>();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

// 以新原文重新确认旧引文，允许整段前移或后移。多拍镜头跨过的原文不用于猜测被删的情节。
fn spans(ep: &Value, chapter: &str, side: usize) -> Option<Vec<Span>> {
    let beats = ep["screenplay"]["beats"].as_array()?;
    let refs: Vec<_> = beats
        .iter()
        .map(|b| {
            let text = b["source"].as_str()?.trim();
            if text.is_empty() || !b["source_utf16"].is_array() {
                return None;
            }
            let first = chapter.find(text)?;
            (chapter.rfind(text) == Some(first)).then_some((first, first + text.len()))
        })
        .collect();
    let mut rows = Vec::new();
    for task in ep["video_15s_blocks"].as_array()? {
        let mut sum = 0u64;
        for shot in task["camera_shots"].as_array()? {
            let mut ids = shot["beat_ids"]
                .as_array()?
                .iter()
                .map(|n| usize::try_from(n.as_u64()?).ok()?.checked_sub(1));
            let first = ids.next()??;
            let mut range = *refs.get(first)?;
            for i in ids {
                range = range
                    .zip(*refs.get(i?)?)
                    .map(|((a, b), (c, d))| (a.min(c), b.max(d)));
            }
            let mut row = Span {
                range,
                title: short(beats[first]["source"].as_str()?),
                ms: [0; 2],
                count: [0; 2],
                detail: Default::default(),
            };
            row.ms[side] = shot["duration_ms"].as_u64()?;
            if row.ms[side] == 0 {
                return None;
            }
            row.count[side] = 1;
            row.detail[side] = short(shot["frame"].as_str()?);
            sum = sum.checked_add(row.ms[side])?;
            rows.push(row);
        }
        if sum != boundaries::task_ms(task) {
            return None;
        }
    }
    (!rows.is_empty()).then_some(rows)
}

/// 同一原文片段涉及多个镜头或多拍时合并对照，按用时变化排序。
pub(super) fn compare(old: &Value, new: &Value, chapter: &str) -> Option<Value> {
    if old["duration_report"]["script_edited"] == true || chapter.is_empty() {
        return None;
    }
    let mut all = spans(old, chapter, 0)?;
    all.extend(spans(new, chapter, 1)?);
    all.sort_by_key(|r| r.range);
    let mut joined: Vec<Span> = Vec::new();
    for row in all {
        if let (Some(prev), Some((c, d))) = (joined.last_mut(), row.range) {
            if let Some((a, b)) = prev.range {
                if c < b {
                    prev.range = Some((a, b.max(d)));
                    for i in 0..2 {
                        prev.ms[i] += row.ms[i];
                        prev.count[i] += row.count[i];
                        if !row.detail[i].is_empty() && prev.detail[i].chars().count() < 135 {
                            if !prev.detail[i].is_empty() {
                                prev.detail[i].push_str(" / ");
                            }
                            prev.detail[i].push_str(&row.detail[i]);
                        }
                    }
                    continue;
                }
            }
        }
        joined.push(row);
    }
    joined.sort_by_key(|r| std::cmp::Reverse(r.ms[0].abs_diff(r.ms[1])));
    Some(Value::Array(
        joined
            .into_iter()
            .map(|row| {
                let title = row
                    .range
                    .map(|(a, b)| short(&chapter[a..b]))
                    .unwrap_or(row.title);
                json!({"source":title,"ms":row.ms,"shots":row.count,"frames":row.detail})
            })
            .collect(),
    ))
}
