//! 以最终叙事时间轴定位配乐，避免重复补全时将新任务号再次当作蓝图号。
use serde_json::{json, Value};

fn seconds(text: &str) -> Option<f64> {
    let (m, s) = text.trim().split_once(':')?;
    Some(m.parse::<u32>().ok()? as f64 * 60.0 + s.parse::<f64>().ok()?)
}

/// 半开区间相交；不识别的旧时间格式保留原有 ID 映射结果。
pub fn align(ep: &mut Value) {
    let mut cursor = 0.0;
    let spans: Vec<_> = ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| {
            let start = cursor;
            cursor += b["target_duration_sec"].as_f64().unwrap_or_default();
            (start, cursor, b["row_id"].clone())
        })
        .collect();
    if spans.iter().any(|(s, e, k)| s >= e || !k.is_string()) {
        return;
    }
    for cue in ep
        .pointer_mut("/bgm_cue_sheet/cues")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let Some((l, r)) = cue["time_range"].as_str().and_then(|t| t.split_once('-')) else {
            continue;
        };
        let (Some(start), Some(end)) = (seconds(l), seconds(r)) else {
            continue;
        };
        if !start.is_finite() || !end.is_finite() || start < 0.0 {
            continue;
        }
        let end = end.min(cursor);
        if start >= end {
            continue;
        }
        let hits: Vec<_> = spans
            .iter()
            .enumerate()
            .filter(|(_, (s, e, _))| *s < end - 0.001 && *e > start + 0.001)
            .collect();
        if let (Some((a, _)), Some((b, _))) = (hits.first(), hits.last()) {
            let (a, b) = (a + 1, b + 1);
            cue["block_id"] = json!(if a == b {
                format!("S{a:02}")
            } else {
                format!("S{a:02}-S{b:02}")
            });
            cue["block_keys"] = json!(hits.iter().map(|(_, (_, _, k))| k).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_end_maps_last_task_and_disjoint_range_is_unchanged() {
        let mut ep = json!({"video_15s_blocks":[{"row_id":"a","target_duration_sec":99},
            {"row_id":"b","target_duration_sec":20.5}],
            "bgm_cue_sheet":{"cues":[{"time_range":"01:39-02:00","block_id":"old"},
            {"time_range":"02:00-02:05","block_id":"other"}]}});
        align(&mut ep);
        let cues = &ep["bgm_cue_sheet"]["cues"];
        assert_eq!(cues[0]["block_keys"], json!(["b"]));
        assert_eq!(cues[0]["time_range"], "01:39-02:00");
        assert_eq!(cues[1]["block_id"], "other");
        let snapshot = ep.clone();
        align(&mut ep);
        assert_eq!(ep, snapshot);
    }
}
