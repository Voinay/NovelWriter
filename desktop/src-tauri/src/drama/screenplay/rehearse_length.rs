//! 仅在硬片长被语音整秒补尾挤破时试排。移动已有镜头的少量余量，再走一次原始投影。
//! 不改镜头顺序、原声、独占停顿和受力事件。未通过复验的候选不交给转写。
use super::{boundaries, performance, ScriptCompileConfig};
use serde_json::{json, Value};

/// 适用于正式编译、缓存和老版分镜入口。意向时长始终只提示。
pub(in crate::drama) fn check(ep: &Value) -> Result<(), String> {
    if !boundaries::meets_duration(ep) {
        if let Some(note) = boundaries::deviation(ep) {
            return Err(format!("{note} 请调整导演分组或留白，含原声任务按生成整秒计。"));
        }
    }
    Ok(())
}

/// 重新投影后两版须同镜、同组、总表演时长一致，且不能增加素材预算。
pub(super) fn consistent(previous: &Value, trial: &Value) -> bool {
    fn totals(ep: &Value) -> Option<(u64, u64)> {
        let mut requested = 0;
        let mut original = 0;
        for task in ep["video_15s_blocks"].as_array()? {
            requested += task["generation_duration_sec"].as_u64()?;
            for shot in task["camera_shots"].as_array()? {
                original += shot["duration_ms"]
                    .as_u64()?
                    .checked_sub(shot["final_hold_ms"].as_u64().unwrap_or(0))?;
            }
        }
        Some((requested, original))
    }
    let (Some((old_s, old_ms)), Some((new_s, new_ms))) = (totals(previous), totals(trial)) else {
        return false;
    };
    if new_s > old_s || old_ms != new_ms {
        return false;
    }
    let old = previous["video_15s_blocks"].as_array().unwrap();
    let new = trial["video_15s_blocks"].as_array().unwrap();
    old.len() == new.len()
        && old.iter().zip(new).all(|(a, b)| {
            let x = a["camera_shots"].as_array().unwrap();
            let y = b["camera_shots"].as_array().unwrap();
            a["dialogue_lines"] == b["dialogue_lines"]
                && x.len() == y.len()
                && x.iter().zip(y).all(|(p, q)| {
                    ["frame", "voices", "silent_ms", "beat_ids"]
                        .iter()
                        .all(|k| p[*k] == q[*k])
                })
        })
}

fn open(task: &Value) -> bool {
    task.get("trim_hint").is_none()
        && task["hold_unsafe"] != true
        && task.get("camera_cut_points").is_none()
        && task.get("final_hold_ms").is_none()
        && task
            .get("physical_events")
            .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
        && task["camera_shots"].as_array().is_some_and(|shots| {
            shots.iter().all(|s| {
                ["start_ms", "end_ms", "final_hold_ms", "episode_start_ms"]
                    .iter()
                    .all(|k| s.get(k).is_none())
                    && s["hold_unsafe"] != true
                    && !s["voices"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|v| v.get("reveal").is_some())
            })
        })
}

fn flexible(shot: &Value) -> bool {
    let frame = shot["frame"].as_str().unwrap_or("");
    shot.get("silent_ms").is_none()
        && shot.get("approved_original_ms").is_none()
        && super::shot_directives::interpret_shot(shot).black_holds.is_empty()
        && shot["duration_ms"].as_u64().is_some_and(|v| v % 100 == 0)
        && !(frame.contains(|c: char| c.is_ascii_digit())
            && (frame.contains('秒')
                || frame.contains("ms")
                || frame.contains("sec")
                || frame.contains(':')
                || frame
                    .as_bytes()
                    .windows(2)
                    .any(|w| w[0].is_ascii_digit() && w[1] == b's')))
        && !shot["physical_events"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["terminal_hold_unsafe"] == true)
}

// 仅借已排完动作和对白之后的余量。估读约束本地试排，不对模型原稿设置语速门槛。
fn slack(raw: &Value, placed: &Value, dialogue: &[Value], shift: u64) -> Option<u64> {
    if !flexible(raw) {
        return None;
    }
    let duration = raw["duration_ms"].as_u64()?;
    if shift * 10 > duration {
        return None;
    }
    let end = raw["physical_events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| e["end_ms"].as_u64().unwrap_or(duration))
        .max()
        .unwrap_or(0);
    let voices = placed["voices"].as_array()?;
    if voices
        .iter()
        .any(|v| v["continues"] == true || v["from_previous"] == true)
    {
        return None;
    }
    let (speech, _, _) = performance::measure(placed, dialogue, 1, &mut vec![]).ok()?;
    // 没有明确受力终点和声窗的画面只借最小一格，不从短促的动作中借时。
    if end == 0 && speech == 0 && shift > 100 {
        return None;
    }
    duration.checked_sub(end + speech + 200 + shift)
}

fn transfer(tasks: &mut [Value], blocks: &[Value], donor: usize, shift: u64, max: u32) -> Option<Value> {
    let raw = &tasks[donor];
    if !open(raw) {
        return None;
    }
    let projected = &blocks[donor];
    let lines = projected["dialogue_lines"].as_array()?;
    let shots = raw["camera_shots"].as_array()?;
    let (from, _) = shots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let p = &projected["camera_shots"][i];
            let free = slack(s, p, lines, shift)?;
            Some((i, (p["voices"].as_array()?.is_empty(), free)))
        })
        .max_by_key(|(_, free)| *free)?;
    // 优先借用已有素材余量。否则从语音组腾出的一整秒足以覆盖接收组，素材总量不增加。
    let (to, j, _) = tasks
        .iter()
        .enumerate()
        .filter_map(|(i, u)| {
            let b = &blocks[i];
            if donor == i
                || !open(u)
                || !b["dialogue_lines"].as_array()?.is_empty()
                || (!b["trim_hint"].is_null() && b["trim_hint"]["policy"] != "keep_head")
            {
                return None;
            }
            let total = u["camera_shots"]
                .as_array()?
                .iter()
                .map(|s| s["duration_ms"].as_u64().unwrap_or(0))
                .sum::<u64>();
            let room = b["generation_duration_sec"]
                .as_u64()?
                .checked_mul(1000)?
                .checked_sub(total)?;
            if total + shift > u64::from(max.min(15)) * 1000 {
                return None;
            }
            let k = u["camera_shots"]
                .as_array()?
                .iter()
                .rposition(|s| flexible(s) && s["duration_ms"].as_u64().is_some_and(|ms| ms >= 10 * shift))?;
            Some((i, k, (room < shift, room.abs_diff(shift), i.abs_diff(donor))))
        })
        .min_by_key(|(_, _, key)| *key)?;
    let a = tasks[donor]["camera_shots"][from]["duration_ms"].as_u64()?;
    let b = tasks[to]["camera_shots"][j]["duration_ms"].as_u64()?;
    tasks[donor]["camera_shots"][from]["duration_ms"] = json!(a - shift);
    tasks[to]["camera_shots"][j]["duration_ms"] = json!(b + shift);
    Some(json!({"from":[donor+1,from+1],"to":[to+1,j+1],"ms":shift}))
}

/// 只修复导演原本算对、投影补尾后超标的计划。总计与镜头分组保持原样。
pub(super) fn candidate(
    cfg: &ScriptCompileConfig,
    plan: &Value,
    ep: &Value,
    min: u32,
    max: u32,
) -> Option<(Value, Value)> {
    let goal = u64::from(cfg.target_episode_sec) * 1000;
    let kept = boundaries::planned_ms(ep);
    if goal == 0 || !(cfg.duration_ceiling || cfg.duration_exact) || kept <= goal {
        return None;
    }
    let mut revised = plan.clone();
    let tasks = revised["tasks"].as_array_mut()?;
    let blocks = ep["video_15s_blocks"].as_array()?;
    if tasks.len() != blocks.len() {
        return None;
    }
    let mut original = 0;
    for (u, b) in tasks.iter().zip(blocks) {
        let raw = u["camera_shots"].as_array()?;
        let projected = b["camera_shots"].as_array()?;
        if raw.len() != projected.len() {
            return None;
        }
        for (s, p) in raw.iter().zip(projected) {
            let ms = s["duration_ms"].as_u64()?;
            if ms + p["final_hold_ms"].as_u64().unwrap_or(0) != p["duration_ms"].as_u64()? {
                return None;
            }
            original += ms;
        }
    }
    // 导演原稿已经满足要求才允许试排。只归还补尾造成的时间差。
    if original > goal || (cfg.duration_exact && original != goal) {
        return None;
    }
    let mut moves = Vec::new();
    let mut projected = kept;
    for (i, b) in blocks.iter().enumerate() {
        let pad = b["final_hold_ms"].as_u64().unwrap_or_default();
        // 由实际动作、声窗及单镜相对余量决定能否借时，不为某个片长开例外。
        if !(1..1000).contains(&pad) || b["generation_duration_sec"].as_u64()? <= u64::from(min) {
            continue;
        }
        if let Some(change) = transfer(tasks, blocks, i, 1000 - pad, max) {
            moves.push(change);
            projected = projected.checked_sub(pad)?;
            if projected <= goal {
                break;
            }
        }
    }
    if moves.is_empty() || projected > goal {
        return None;
    }
    Some((revised, json!({"before_ms":kept,"moves":moves})))
}

/// 刚恢复同期音时若触发整秒补尾，尽量保留整段声窗。只从无声镜里已完成事件之后
/// 的可用余量等量调入。复用原有留白和单镜借时比例，任何不足都不部分提交。
pub(super) fn restore_speech(
    cfg: &ScriptCompileConfig,
    plan: &Value,
    ep: &Value,
    restored: usize,
) -> Option<(Value, Value)> {
    let goal = u64::from(cfg.target_episode_sec) * 1000;
    let before = boundaries::planned_ms(ep);
    if goal == 0 || !(cfg.duration_exact || cfg.duration_ceiling) || before <= goal {
        return None;
    }
    let blocks = ep["video_15s_blocks"].as_array()?;
    let mut next = plan.clone();
    let tasks = next["tasks"].as_array_mut()?;
    let b = blocks.get(restored)?;
    let pad = b["final_hold_ms"].as_u64()?;
    if !(1..1000).contains(&pad)
        || before - goal != pad
        || !open(tasks.get(restored)?)
        || b["dialogue_lines"].as_array()?.is_empty()
    {
        return None;
    }
    let last = tasks[restored]["camera_shots"].as_array()?.len().checked_sub(1)?;
    let target = &mut tasks[restored]["camera_shots"][last];
    if !flexible(target) || b["camera_shots"][last]["final_hold_ms"] != pad {
        return None;
    }
    target["duration_ms"] = json!(target["duration_ms"].as_u64()?.checked_add(pad)?);
    let mut room = vec![];
    for (i, u) in tasks.iter().enumerate() {
        let projected = blocks.get(i)?;
        if !open(u)
            || !projected["dialogue_lines"].as_array()?.is_empty()
            || (!projected["trim_hint"].is_null() && projected["trim_hint"]["policy"] != "keep_head")
        {
            continue;
        }
        for (j, raw) in u["camera_shots"].as_array()?.iter().enumerate() {
            let shot = &projected["camera_shots"][j];
            if raw["duration_ms"] != shot["duration_ms"] || !shot["voices"].as_array()?.is_empty() {
                continue;
            }
            let Some(free) = slack(raw, shot, &[], 0) else { continue };
            let mut usable = free.min(raw["duration_ms"].as_u64()? / 10);
            if raw["physical_events"].as_array().is_none_or(Vec::is_empty) {
                usable = usable.min(100)
            }
            if usable > 0 {
                room.push((std::cmp::Reverse(usable), i, j))
            }
        }
    }
    room.sort();
    let (mut left, mut moves) = (pad, vec![]);
    for (std::cmp::Reverse(free), i, j) in room {
        let shift = free.min(left);
        let s = &mut tasks[i]["camera_shots"][j];
        slack(s, &blocks[i]["camera_shots"][j], &[], shift)?;
        s["duration_ms"] = json!(s["duration_ms"].as_u64()?.checked_sub(shift)?);
        moves.push(json!({"from":[i+1,j+1],"to":[restored+1,last+1],"ms":shift}));
        left -= shift;
        if left == 0 {
            return Some((
                next,
                json!({"before_ms":before,"moves":moves,"reason":"restored_voice"}),
            ));
        }
    }
    None
}
