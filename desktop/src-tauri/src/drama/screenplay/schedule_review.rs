//! 排演只改可证明冗余的证据标签。时长候选须经制片人确认，永不自动删镜或裁切动作。
use serde_json::{json, Value};

fn silent(v: &Value, k: &str) -> bool {
    v.get(k)
        .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
}

/// 同组相邻的独立无声拍已由下一镜明确呈现，前镜多抄的下一拍不再重复计证。
pub(super) fn evidence(beats: &[Value], tasks: &mut [Value]) {
    for t in tasks {
        let Some(ss) = t["camera_shots"].as_array_mut() else {
            continue;
        };
        for i in 1..ss.len() {
            let (prev, next) = ss.split_at_mut(i);
            let (a, b) = (&mut prev[i - 1], &next[0]);
            let Some([x, y]) = a["shows"].as_array().map(Vec::as_slice) else {
                continue;
            };
            let (Some(m), Some(n)) = (x.as_u64(), y.as_u64()) else {
                continue;
            };
            if m == 0
                || m.checked_add(1) != Some(n)
                || n > beats.len() as u64
                || a["beat_ids"] != json!([m])
                || b["beat_ids"] != json!([n])
                || b["shows"] != json!([n])
                || !silent(a, "voices")
                || !silent(b, "voices")
            {
                continue;
            }
            if beats[m as usize - 1..n as usize].iter().all(|v| {
                silent(v, "lines")
                    && v["evidence"].is_string()
                    && v["action"] == v["evidence"]
                    && v.get("evidence_line_id").is_none()
                    && v.get("source_claim").is_none()
            }) {
                a["shows_normalized_from"] = a["shows"].clone();
                a["shows"] = json!([m]);
                a["shows_source"] = json!("next_shot_explicit");
            }
        }
    }
}

fn total(shots: &[Value]) -> Option<u64> {
    shots
        .iter()
        .try_fold(0u64, |v, s| v.checked_add(s["duration_ms"].as_u64()?))
}

/// 同次返回全部可定位的基本冲突，保留投影校验返回的具体原因。
pub(super) fn explain(plan: &Value, max: u32, reason: String) -> String {
    let mut out = vec![reason];
    for (i, t) in plan["tasks"].as_array().into_iter().flatten().enumerate() {
        let Some(ss) = t["camera_shots"].as_array() else {
            continue;
        };
        if let Some(ms) = total(ss).filter(|&ms| ms > u64::from(max.min(15)) * 1000) {
            out.push(format!(
                "任务 {} 超出单次上限 {}ms",
                i + 1,
                ms - u64::from(max.min(15)) * 1000
            ));
        }
        for (j, s) in ss.iter().enumerate() {
            if let Some(ids) = s["beat_ids"].as_array() {
                for n in s["shows"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|v| !ids.contains(v))
                {
                    out.push(format!(
                        "任务 {} 镜 {} 证据拍 {n} 未列入本镜拍号",
                        i + 1,
                        j + 1
                    ));
                }
            }
        }
    }
    out.join("。")
}

/// 仅末任务无对白、最后一镜有明确留白且保护动作已结束时提供微缩候选。保留所有原切点。
pub(super) fn offer(plan: &Value, max: u32) -> Option<(Value, String)> {
    let mut p = plan.clone();
    let tasks = p["tasks"].as_array_mut()?;
    let count = tasks.len();
    let task = tasks.last_mut()?;
    let cap = u64::from(max.min(15)) * 1000;
    let shots = task["camera_shots"].as_array()?;
    let excess = total(shots)?.checked_sub(cap)?;
    if !(1..=1000).contains(&excess)
        || shots.iter().any(|s| !silent(s, "voices"))
        || !silent(task, "dialogue_lines")
    {
        return None;
    }
    let s = shots.last()?;
    let old = s["duration_ms"].as_u64()?;
    let new = old.checked_sub(excess)?;
    let pause = s["silent_ms"].as_u64()?;
    let start = cap.checked_sub(new)?;
    if old > 15000
        || pause == 0
        || new < 1500
        || new < pause
        || !silent(s, "physical_events")
        || ["physical_events", "motion_designs", "spatial_interactions"]
            .iter()
            .any(|k| {
                task.get(*k).is_some_and(|v| {
                    v.as_array().is_none_or(|a| {
                        a.iter().any(|ev| {
                            (*k == "physical_events" || ev.get("end_sec").is_some())
                                && ev["end_sec"]
                                    .as_f64()
                                    .is_none_or(|end| end * 1000. > start as f64)
                                || ev.get("end_ms").is_some()
                        })
                    })
                })
            })
    {
        return None;
    }
    let preview=format!("任务 {count} 末镜 {old} → {new} 毫秒，保留 {pause} 毫秒留白，全片缩短 {excess} 毫秒。请确认表演仍能完成。\n{}",s["frame"].as_str()?);
    let j = shots.len() - 1;
    task["camera_shots"][j]["duration_ms"] = json!(new);
    task["camera_shots"][j]["approved_original_ms"] = json!(old);
    if task.get("duration_sec").is_some() {
        task["duration_sec"] = json!(cap / 1000)
    }
    Some((p, preview))
}

/// 同一动作被按两个时钟重复登记时保留两段保护，明确提示差异，不推测哪一份才是真的。
pub(super) fn compare(task: &mut Value, local: &[Value]) {
    let mut notes = vec![];
    for b in local {
        let Some(label) = b["event_id"].as_str() else {
            continue;
        };
        for a in task["physical_events"].as_array().into_iter().flatten() {
            let Some(id) = a["event_id"].as_str() else {
                continue;
            };
            let same = label.strip_suffix("_local") == Some(id)
                || (b["description"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
                    && a["description"] == b["description"]);
            if same
                && (a["start_sec"].as_f64() != b["start_sec"].as_f64()
                    || a["end_sec"].as_f64() != b["end_sec"].as_f64())
            {
                notes.push(format!("事件 {id} 与 {label} 可能重复，任务 {}–{} 秒，镜内折算 {}–{} 秒。两段均受保护，请核对。",a["start_sec"],a["end_sec"],b["start_sec"],b["end_sec"]));
            }
        }
    }
    if !notes.is_empty() {
        task["event_timing_notes"] = json!(notes)
    }
}
