//! 对导演已设计的摄影边界做生成预算排演，不猜测人物归属、不丢图、不截断对白。
use crate::drama::video_prompt_adapter::VideoModelSpec;
use serde_json::Value;

fn voiced(shots: &[Value]) -> bool {
    shots
        .iter()
        .any(|s| s["voices"].as_array().is_some_and(|v| !v.is_empty()))
}

/// 从真实摄影切点找可供重排的位置。允许匹配剪辑也不代表允许分两次生成。
pub(super) fn alternatives(t: &Value, spec: VideoModelSpec) -> Vec<String> {
    let shots = t["camera_shots"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let end = shots
        .iter()
        .map(|s| s["duration_ms"].as_u64().unwrap_or_default())
        .sum::<u64>();
    let mut choices = vec![];
    for i in 1..shots.len() {
        let Some(ms) = shots[i]["start_ms"].as_u64() else {
            continue;
        };
        let a = ms as f64 / 1000.;
        if ms < 1500
            || ms % 100 != 0
            || end.saturating_sub(ms) < 1500
            || shots[i - 1]["voices"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|v| v["continues"] == true)
            || shots[i]["voices"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|v| v["from_previous"] == true)
            || t["physical_events"]
                .as_array()
                .into_iter()
                .flatten()
                .any(
                    |ev| match (ev["start_sec"].as_f64(), ev["end_sec"].as_f64()) {
                        (Some(l), Some(r)) => l < a && a < r,
                        _ => true,
                    },
                )
        {
            continue;
        }
        let side = |len: u64, ss: &[Value]| {
            let requested = len.div_ceil(1000).max(u64::from(spec.min_sec));
            if voiced(ss) && requested * 1000 != len {
                format!("{}秒对白需重排至{requested}秒", len as f64 / 1000.)
            } else {
                format!("{}秒", len as f64 / 1000.)
            }
        };
        let distinct = |ss: &[Value]| {
            ss.iter()
                .flat_map(|s| s["visible"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        };
        let saved = distinct(shots) - distinct(&shots[..i]).max(distinct(&shots[i..]));
        choices.push((
            saved,
            format!(
                "C{i}后 {} + {}",
                side(ms, &shots[..i]),
                side(end - ms, &shots[i..])
            ),
        ));
    }
    choices.sort_by_key(|e| std::cmp::Reverse(e.0));
    choices.into_iter().map(|(_, s)| s).collect()
}
