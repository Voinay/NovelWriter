//! 只接续已有本地拟音的自然衰减。只读导演时间，素材时长和实际入点在装配时复核。
use super::*;
use crate::audiobook::sfx_matcher::SfxEntry;

/// 允许校时的动作起点和下一机位可用的衰减区间，单位为秒。
#[derive(Clone, Copy)]
pub(super) struct Tail {
    /// 重新对时也须留在触发动作所在的摄影镜头里。
    pub(super) earliest: f64,
    limit: f64,
}

fn scene<'a>(b: &'a Value, key: &str) -> Option<&'a str> {
    let mut names = b[key]
        .as_array()?
        .iter()
        .map(|v| {
            if key == "beat_context" {
                &v["scene"]
            } else {
                v
            }
        })
        .map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()));
    let first = names.next()??;
    names.all(|s| s == Some(first)).then_some(first)
}

fn same_place(a: &Value, b: &Value) -> bool {
    let mut matched = false;
    for key in ["entry_scene_ids", "beat_context"] {
        let (l, r) = (scene(a, key), scene(b, key));
        if l.is_none()
            && r.is_none()
            && [a, b]
                .iter()
                .all(|v| v[key].as_array().is_none_or(Vec::is_empty))
        {
            continue;
        }
        if l.is_none() || l != r {
            return false;
        }
        matched = true;
    }
    matched
}

fn muted(ep: &Value, i: usize, b: &Value) -> bool {
    let cameras = b["camera_shots"].as_array().into_iter().flatten();
    let mute_text = |v: &Value| {
        v.as_str()
            .is_some_and(|s| story::forbidden(s) || s.contains("静音"))
    };
    [
        &ep["shotlist_rows"][i]["audio"],
        &b["sound_design"],
        &b["beat_summary"],
        &b["transition"],
    ]
    .into_iter()
    .any(mute_text)
        || cameras.into_iter().any(|c| mute_text(&c["frame"]))
        || super::cues::full_mute(ep, b, i)
}

/// 仅明确提出延音、有唯一镜内触发、下段紧邻且同场的单次动作声可跨任务边缘。
pub(super) fn permit(
    ep: &Value,
    plan: &Plan,
    cue: &Value,
    sound: &SfxEntry,
    at: f64,
) -> Option<Tail> {
    if cue["carry_tail"] != true || sound.kind != "oneshot" {
        return None;
    }
    let i = plan.shots.iter().rposition(|s| s.start <= at)?;
    let (shot, next) = (&plan.shots[i], plan.shots.get(i + 1)?);
    let blocks = ep["video_15s_blocks"].as_array()?;
    let (a, b) = (blocks.get(i)?, blocks.get(i + 1)?);
    if !next.relay
        || next.dialogue
        || b["relay_tail"] == false
        || b["continuity_mode"] != "continue_tail"
        || b["relay_from_block_index"] != json!(i + 1)
        || (!b["relay_from_block_key"].is_null() && b["relay_from_block_key"] != a["row_id"])
        || a["narrative_time"]
            .as_str()
            .is_some_and(|t| t != "sequential")
        || b["narrative_time"] != "sequential"
        || !same_place(a, b)
        || muted(ep, i, a)
        || muted(ep, i + 1, b)
    {
        return None;
    }
    let last = a["camera_shots"].as_array()?.last()?;
    let first = b["camera_shots"].as_array()?.first()?;
    if [last, first]
        .iter()
        .any(|s| s["voices"].as_array().is_some_and(|v| !v.is_empty()))
    {
        return None;
    }
    let key = cue["anchor"].as_str()?;
    let start = last["start_ms"].as_f64()? / 1000.;
    let end = start + last["duration_ms"].as_f64()? / 1000.;
    let len = first["duration_ms"].as_f64()? / 1000.;
    if first["frame"].as_str()?.trim().is_empty()
        || key.is_empty()
        || last["frame"].as_str()?.matches(key).count() != 1
        || start < 0.
        || (shot.length - end).abs() > 0.001
        || at < shot.start + start
        || at >= next.start
        || first["start_ms"].as_u64() != Some(0)
        || len <= 0.
        || len > next.length + 0.001
        || first["frame"].as_str()?.contains(key)
    {
        return None;
    }
    Some(Tail {
        earliest: start,
        limit: 1.5f64.min(len),
    })
}

/// 输入已按真实成片帧数和入点重新定位。只延续一次，到新的前景声或下一切点即收。
pub(super) fn bound(plan: &mut Plan, starts: &[f64], end: f64) {
    let onsets: Vec<_> = plan
        .cues
        .iter()
        .filter(|c| !c.ambience)
        .map(|c| c.at)
        .collect();
    for c in &mut plan.cues {
        let Some(tail) = c.tail else { continue };
        let i = starts.iter().rposition(|t| *t <= c.at).unwrap_or(0);
        let cut = starts.get(i + 1).copied().unwrap_or(end);
        let mut stop = (cut + tail.limit).min(starts.get(i + 2).copied().unwrap_or(end));
        for &at in &onsets {
            if at > c.at && at < stop {
                stop = at.max(cut);
            }
        }
        c.length = c.length.min(stop - c.at);
        if c.at + c.length <= cut {
            c.tail = None;
        }
    }
}
