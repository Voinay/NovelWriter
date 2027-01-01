//! 固定导演的镜头顺序，只推导唯一映射和末镜的整秒余量。后续仍检查表演和物理事件。
use serde_json::{json, Value};

/// 仅在一拍独占一镜时推导缺失证据，或纠正可逐字证明的铺垫号误抄。
pub(super) fn locate(beats: &[Value], tasks: &mut [Value]) {
    let mut count = vec![0usize; beats.len() + 1];
    for task in tasks.iter() {
        for s in task["camera_shots"].as_array().into_iter().flatten() {
            for k in s["beat_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
            {
                if let Some(n) = count.get_mut(k as usize) {
                    *n += 1
                }
            }
        }
    }
    for t in tasks {
        for s in t["camera_shots"].as_array_mut().into_iter().flatten() {
            let Some([id]) = s["beat_ids"].as_array().map(Vec::as_slice) else {
                continue;
            };
            let Some(n) = id.as_u64().map(|v| v as usize) else {
                continue;
            };
            if n > 0 && count.get(n) == Some(&1) && beats[n - 1].get("evidence").is_some() {
                if s.get("shows").is_none() {
                    s["shows"] = json!([n]);
                    s["shows_source"] = json!("unique_shot");
                } else if echoes_setup(s, &beats[n - 1], n) {
                    s["shows_normalized_from"] = s["shows"].clone();
                    s["shows"] = json!([n]);
                    s["shows_source"] = json!("verbatim_action");
                }
            }
        }
    }
}

// 只接受把全部铺垫号原样抄成 shows，且本镜逐字表演完整当前拍的情形。
fn echoes_setup(s: &Value, b: &Value, n: usize) -> bool {
    let Ok(ids) = super::adaptation::setups(b, n) else {
        return false;
    };
    !ids.is_empty()
        && s["shows"] == json!(ids)
        && b["action"].as_str().is_some_and(|a| !a.trim().is_empty())
        && b["action"] == b["evidence"]
        && s["frame"] == b["action"]
        && b.get("evidence_line_id").is_none()
        && b.get("source_claim").is_none()
        && b.get("lines")
            .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
        && s.get("voices")
            .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
}

/// 接力与独立开场互斥。明确的跳时、跳组、越界和相互矛盾的入口不能猜。
pub(super) fn relay(t: &mut Value, idx: usize) -> Result<(), String> {
    if !t["relay_from_block_key"].is_null() && t["opening_frame_mode"] == "continue_tail" {
        return Err(format!("任务 {idx} 含外部接力键，不能推断相邻接力"));
    }
    if t["continuity_mode"] != "continue_tail" {
        if matches!(
            t["opening_frame_mode"].as_str(),
            Some("relay_tail" | "continue_tail")
        ) || t["relay_tail"] == true
        {
            return Err(format!("任务 {idx} 未声明接力却要求尾帧。换机位独立开场用 continuity_mode=independent 与 opening_frame_mode=in_medias_res，移除尾帧请求。确需继承构图用 continue_tail 与 relay_tail"));
        }
        return Ok(());
    }
    if t["relay_tail"] == false
        || idx < 2
        || matches!(
            t["narrative_time"].as_str(),
            Some("flashback" | "time_skip")
        )
    {
        return Err(format!("任务 {idx} 接力时序冲突"));
    }
    if t["relay_from_block_index"].is_null() {
        t["relay_from_block_index"] = json!(idx - 1)
    }
    let parent = t["relay_from_block_index"]
        .as_u64()
        .filter(|&n| n > 0 && n < idx as u64)
        .ok_or_else(|| format!("任务 {idx} 接力来源无效"))?;
    if t["opening_frame_mode"] == "relay_tail" {
        return Ok(());
    }
    if parent == idx as u64 - 1
        && (t.get("opening_frame_mode").is_none()
            || matches!(
                t["opening_frame_mode"].as_str(),
                Some("in_medias_res" | "motion_continuous" | "continue_tail")
            ))
    {
        t["opening_normalized_from"] = t["opening_frame_mode"].clone();
        t["opening_frame_mode"] = json!("relay_tail");
        return Ok(());
    }
    Err(format!("任务 {idx} 缺少明确接力入口"))
}

/// 含对白的请求不可裁尾。仅当末镜尾部安全（无末端活动物理事件、无先声入画、无已切断事件、不超单次上限）时，
/// 才追加不足 1 秒的 `final_hold_ms` 余量，绝不移动已有切点或压缩/改写 `silent_ms`。
pub(super) fn settle(
    task: &mut Value,
    shots: &mut [Value],
    cuts: &[f64],
    elapsed: u64,
    min: u32,
    max: u32,
) -> u64 {
    let padded = elapsed.div_ceil(1000) * 1000;
    if elapsed < 1500
        || elapsed % 100 != 0
        || padded == elapsed
        || padded < u64::from(min) * 1000
        || padded > u64::from(max.min(15)) * 1000
    {
        return elapsed;
    }
    let elapsed_sec = elapsed as f64 / 1000.0;
    // 只拦末端仍在活动、显式标明末端不可延持或已被切点切断的物理事件；早期已结束事件（如 9.8s 内 0.2-2.0s）允许安全补尾。
    let tail_event_conflict = task["physical_events"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|ev| {
            let a = ev["start_sec"].as_f64().unwrap_or(-1.0);
            let b = ev["end_sec"].as_f64().unwrap_or(-1.0);
            let cut_broken = ev["camera_cut_policy"] != "allow_match_cut"
                && cuts.iter().any(|t| a < *t && *t < b);
            ev["terminal_hold_unsafe"] == true
                || cut_broken
                || b >= elapsed_sec - 0.15
        });
    if tail_event_conflict {
        return elapsed;
    }
    let Some(last) = shots.last_mut() else {
        return elapsed;
    };
    if last["hold_unsafe"] == true
        || last["voices"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v.get("reveal").is_some() || v["continues"] == true)
    {
        return elapsed;
    }
    let pad = padded - elapsed;
    last["duration_ms"] = json!(last["duration_ms"].as_u64().unwrap() + pad);
    last["final_hold_ms"] = json!(pad);
    task["final_hold_ms"] = json!(pad);
    padded
}

#[test]
fn setup_echo_requires_one_exact_silent_performance() {
    let beats = json!([{"action":"碰杯","evidence":"碰杯"},{"action":"收手","evidence":"收手","setup_beat":1}]);
    let shot = json!({"beat_ids":[2],"shows":[1],"frame":"收手"});
    let run = |b: &Value, ss: Value| {
        let mut tasks = vec![json!({"camera_shots":ss})];
        locate(b.as_array().unwrap(), &mut tasks);
        tasks[0]["camera_shots"][0].clone()
    };
    let good = run(&beats, json!([shot]));
    assert_eq!(good["shows"], json!([2]));
    assert_eq!(good["shows_normalized_from"], json!([1]));
    assert_eq!(run(&beats, json!([shot, shot])), shot);
    for (k, v) in [
        ("frame", json!("举手")),
        ("beat_ids", json!([1, 2])),
        ("shows", json!([3])),
        ("voices", json!([{"line_id":1}])),
    ] {
        let mut s = shot.clone();
        s[k] = v;
        assert_eq!(run(&beats, json!([s])), s);
    }
    let mut spoken = beats.clone();
    spoken[1]["lines"] = json!([{"line":"再见"}]);
    assert_eq!(run(&spoken, json!([shot])), shot);
}

#[test]
fn explicit_alias_requires_compatible_neighbor() {
    let origin = json!({"continuity_mode":"continue_tail","opening_frame_mode":"continue_tail"});
    let mut t = origin.clone();
    relay(&mut t, 2).unwrap();
    assert_eq!(t["opening_normalized_from"], "continue_tail");
    assert_eq!(t["opening_frame_mode"], "relay_tail");
    assert_eq!(t["relay_from_block_index"], 1);
    for (key, val) in [
        ("relay_tail", json!(false)),
        ("continuity_mode", json!("independent")),
        ("narrative_time", json!("time_skip")),
        ("relay_from_block_index", json!(1)),
        ("opening_frame_mode", json!("establishing_empty")),
    ] {
        let mut t = origin.clone();
        t[key] = val;
        assert!(relay(&mut t, 3).is_err());
    }
}
