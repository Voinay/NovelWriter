//! 估读只辅助排演。使用实际片段、接话和发声窗口，仅在导演锁定前平衡相邻声桥，不改台词和总时长。
use serde_json::Value;

fn lines(doc: &Value) -> impl Iterator<Item = &Value> {
    doc["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|b| b["lines"].as_array().into_iter().flatten())
}

fn estimate(text: &str, delivery: &str) -> u64 {
    let fast = ["抢话", "抢白", "急促", "飞快", "快嘴", "打断", "截话"]
        .iter()
        .any(|s| delivery.contains(s));
    let slow = ["缓慢", "迟疑", "哽咽", "慢慢", "犹豫"]
        .iter()
        .any(|s| delivery.contains(s));
    let mut ms = 0;
    let mut word = false;
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            if !word {
                ms += 380;
            }
            word = true;
        } else {
            word = false;
            ms += match c {
                '，' | ',' | '、' | '；' | ';' => 120,
                '…' => 200,
                '。' | '？' | '！' | '?' | '!' => 160,
                _ if c.is_alphanumeric() => 250,
                _ => 0,
            };
        }
    }
    if fast {
        ms * 3 / 4
    } else if slow {
        ms * 5 / 4
    } else {
        ms
    }
}

/// 按剧本原声逐句估读，每句只统计一次，不叠加镜头时长。
pub(super) fn spoken_ms(doc: &Value) -> u64 {
    lines(doc).map(|l| estimate(l["line"].as_str().unwrap_or(""), l["vocal_bracket"].as_str().unwrap_or(""))).sum()
}

/// 仅在导演输入中发送估读，不给表演设置硬下限或集数配额。
pub(super) fn brief(doc: &Value) -> String {
    let estimates: Vec<_> = lines(doc)
        .map(|l| {
            estimate(
                l["line"].as_str().unwrap_or(""),
                l["vocal_bracket"].as_str().unwrap_or(""),
            )
        })
        .collect();
    if estimates.is_empty() {
        return String::new();
    }
    format!("按 line_id 从1起逐句粗估毫秒 {estimates:?}，未计换人和独立动作。先试排每次接话、走位、停顿与辨认所需时间。抢白可紧接，画外可叠动作，切镜续句只算本段。紧时优先从次要过场挪时，不能截词或拆断施力；单个任务无须填满。")
}

pub(super) fn measure(
    shot: &Value,
    dialogue: &[Value],
    num: usize,
    notes: &mut Vec<String>,
) -> Result<(u64, u64, u64), String> {
    let mut total = 0;
    let mut last = None;
    let available = shot["duration_ms"].as_u64().unwrap_or_default();
    let silent = match shot.get("silent_ms") {
        None => 0,
        Some(n) => n
            .as_u64()
            .filter(|n| *n <= available)
            .ok_or_else(|| format!("镜 {num} 独占留白超出镜长或格式错误"))?,
    };
    let available = available - silent;
    if available == 0 && shot["voices"].as_array().is_some_and(|v| !v.is_empty()) {
        return Err(format!("镜 {num} 全镜静默却登记发声"));
    }
    for v in shot["voices"].as_array().into_iter().flatten() {
        let l = dialogue.iter().find(|l| l["line_id"] == v["line_id"]);
        let delivery = l.and_then(|l| l["vocal_bracket"].as_str()).unwrap_or("");
        let ms = estimate(v["text"].as_str().unwrap_or(""), delivery);
        if last.is_some_and(|s| s != &v["speaker"])
            && !["抢", "打断", "截话"].iter().any(|s| delivery.contains(s))
        {
            total += 220
        }
        last = Some(&v["speaker"]);
        if let (Some(start), Some(end)) = (
            v["reveal"]["start_ms"].as_u64(),
            v["reveal"]["end_ms"].as_u64(),
        ) {
            if ms > end.saturating_sub(start) * 11 / 10 {
                notes.push(format!(
                    "镜 {num} 台词{}估读{ms}ms，先声窗口{}ms，核对现身时刻",
                    v["line_id"],
                    end.saturating_sub(start)
                ));
            }
        }
        total += ms;
    }
    Ok((total, available, silent))
}

/// 按角色换人和实际声窗复查，保留同一句跨切点的自然连读。
pub(super) fn review(
    shot: &Value,
    dialogue: &[Value],
    num: usize,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    let (total, available, silent) = measure(shot, dialogue, num, notes)?;
    // 估读有语速偏差，小于约一成的误差不判作超时。
    if total > available + available / 10 {
        notes.push(format!("镜 {num} 对白紧，片段含接话估读{total}ms，扣除留白后{available}ms，核对语速与独立表演时间"));
    } else if total > 0
        && silent == 0
        && available.saturating_sub(total) < 800
        && shot["shows"].as_array().is_some_and(|a| !a.is_empty())
    {
        notes.push(format!(
            "镜 {num} 估读后余{}ms，核实证据能否与发声同时呈现",
            available.saturating_sub(total)
        ));
    }
    Ok(())
}

/// 在首次投影时移动声桥切点。只有相邻两镜均有余地、无固定事件且来源一致才调整。
pub(super) fn rehearse(
    task: &mut Value,
    shots: &mut [Value],
    dialogue: &[Value],
    cuts: &mut [f64],
) -> Result<(), String> {
    use serde_json::json;
    task.as_object_mut().unwrap().remove("bridge_adjustments");
    if ["physical_events", "motion_designs", "spatial_interactions"]
        .iter()
        .any(|k| task[*k].as_array().is_some_and(|v| !v.is_empty()))
    {
        return Ok(());
    }
    let mut changes = Vec::new();
    for (i, cut) in cuts.iter_mut().enumerate() {
        let pair = &mut shots[i..=i + 1];
        let Some(a) = pair[0]["voices"].as_array().and_then(|v| v.last()) else {
            continue;
        };
        let Some(b) = pair[1]["voices"].as_array().and_then(|v| v.first()) else {
            continue;
        };
        if a["continues"] != true
            || b["from_previous"] != true
            || a["line_id"] != b["line_id"]
            || pair.iter().any(|s| {
                s.get("silent_ms").is_some()
                    || s["duration_ms"].as_u64().unwrap() % 100 != 0
                    || s["voices"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|v| v.get("reveal").is_some())
            })
        {
            continue;
        }
        let (l, ld, _) = measure(&pair[0], dialogue, i + 1, &mut vec![])?;
        let (r, rd, _) = measure(&pair[1], dialogue, i + 2, &mut vec![])?;
        let (donor, need) = if r > rd + rd / 10 {
            (0, r - rd)
        } else if l > ld + ld / 10 {
            (1, l - ld)
        } else {
            continue;
        };
        if pair[donor]["shows"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        {
            continue;
        }
        // 给接话双方留余地。不能在本组解决时，保留原切点并交给排演提示。
        let shift = (need + 200).div_ceil(100) * 100;
        let (left, right) = if donor == 0 {
            (ld.saturating_sub(shift), rd + shift)
        } else {
            (ld + shift, rd.saturating_sub(shift))
        };
        if left < 1000.max(l + 200) || right < 1000.max(r + 200) {
            continue;
        }
        let old = pair[1]["start_ms"].as_u64().unwrap();
        let next = pair[0]["start_ms"].as_u64().unwrap() + left;
        changes.push(json!({"after_camera":i+1,"line_id":a["line_id"],"from_ms":old,"to_ms":next}));
        pair[0]["duration_ms"] = json!(left);
        pair[1]["duration_ms"] = json!(right);
        pair[1]["start_ms"] = json!(next);
        *cut = next as f64 / 1000.;
    }
    if !changes.is_empty() {
        task["bridge_adjustments"] = json!(changes)
    }
    Ok(())
}
