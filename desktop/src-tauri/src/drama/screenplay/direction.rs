//! 编剧把关键判断落回戏里。导演指定证据的镜头，终审同时复查未标记的拍。
use super::required;
use serde_json::{json, Value};
use std::collections::HashSet;

/// 证据须直接来自可表演的动作或一句台词，不能引用观众说明或暂缓信息。
pub(super) fn verify_beat(b: &Value, id: usize) -> Result<(), String> {
    if b.get("source_conflict").is_some() {
        required(b, "source_conflict")?;
    }
    if b.get("evidence").is_none() {
        return Ok(());
    }
    if let Some(sources) = b.get("evidence_sources").and_then(Value::as_array) {
        if sources.is_empty() {
            return Err(format!("节拍 {id} evidence_sources 不能为空"));
        }
        for item in sources {
            match item["kind"].as_str() {
                Some("action") => {
                    let ev = required(item, "evidence")?;
                    if !required(b, "action")?.contains(ev) {
                        return Err(format!("节拍 {id} 动作证据项与动作描述不符"));
                    }
                }
                Some("line") => {
                    let lid = item["line_id"].as_u64().ok_or_else(|| format!("节拍 {id} 台词证据项缺少 line_id"))?;
                    let ev = required(item, "evidence")?;
                    if !b["lines"].as_array().into_iter().flatten().any(|l| l["line_id"].as_u64() == Some(lid) && l["line"] == ev) {
                        return Err(format!("节拍 {id} 台词证据项 line_id={lid} 与原声不符"));
                    }
                }
                _ => return Err(format!("节拍 {id} evidence_sources 含未知类型")),
            }
        }
        return Ok(());
    }
    let cue = required(b, "evidence")?;
    if let Some(selected) = b.get("evidence_line_id") {
        return b["lines"].as_array().into_iter().flatten()
            .any(|l| selected.is_u64() && l["line_id"] == *selected && l["line"] == cue)
            .then_some(()).ok_or_else(|| format!("节拍 {id} 台词证据与指定原声不符"));
    }
    if !required(b, "action")?.contains(cue)
        && !b["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|l| l["line"].as_str().is_some_and(|s| s.contains(cue)))
    {
        return Err(format!("节拍 {id} 证据未出现在动作或对白"));
    }
    Ok(())
}

/// 兑现只可回指确有戏内依据的前拍，不能由隐藏说明或未来镜头自证。
pub(super) fn check_setups(beats: &[Value]) -> Result<(), String> {
    for (i, b) in beats.iter().enumerate() {
        for prior in super::adaptation::setups(b, i + 1)? {
            if required(&beats[prior - 1], "evidence").is_err() || required(b, "evidence").is_err()
            {
                return Err(format!("节拍 {prior} 与 {} 必须各有声画证据", i + 1));
            }
        }
    }
    Ok(())
}

/// 按镜头定位证据。密度、视角切换和跳接只提示复核，不替导演裁剪或强制定镜数。
pub(super) fn review(beats: &[Value], tasks: &mut [Value]) -> Result<(), String> {
    let pending=super::viewing::ranges(beats,tasks)?;
    let mut seen = super::viewing::Seen::default();
    let mut entries = std::iter::once(None).chain(tasks.windows(2)
        .map(|pair| super::boundaries::relay_note(&pair[0], &pair[1]))).collect::<Vec<_>>();
    for (task, t) in tasks.iter_mut().enumerate() {
        let mut notes = entries[task].take().into_iter().collect::<Vec<_>>();
        if t["relay_from_block_index"]
            .as_u64()
            .is_some_and(|p| p.checked_add(1) != t["block_index"].as_u64())
        {
            notes.push("跨任务接力，核对所选尾帧与中间已发生的变化".to_owned());
        }
        if decision(t) {
            notes.push("核对抉择前的最后一个动作和停顿，是否会把动机误读为另一件事".into());
        }
        for beat in t["beat_context"].as_array().into_iter().flatten() {
            let id = &beat["beat_id"];
            if beat.get("pov").is_some() || beat.get("simultaneous").is_some() {
                notes.push(format!(
                    "拍 {id} 对照原文复查谁先感知、谁不可见、哪些事同时发生"
                ));
            }
            if beat.get("withhold").is_some()
                || (beat.get("evidence").is_none()
                    && (beat.get("motive").is_some()
                        || beat["source"]
                            .as_str()
                            .is_some_and(|q| q.chars().count() <= 6)))
            {
                notes.push(format!(
                    "拍 {id} 核实引文能否支撑归属、观众能否仅凭声画理解动机与指代"
                ));
            }
        }
        let mut spoken = std::collections::HashMap::<u64, String>::new();
        for (local, s) in t["camera_shots"].as_array().unwrap().iter().enumerate() {
            let num = local + 1;
            let ids = s["beat_ids"].as_array().unwrap();
            let mut starts = Vec::new();
            for v in s["voices"].as_array().into_iter().flatten() {
                let id = v["line_id"].as_u64().ok_or("缺少对白编号")?;
                let text = spoken.entry(id).or_default();
                starts.push((id, text.len()));
                text.push_str(required(v, "text")?);
            }
            if s.get("shows").is_some_and(|a| !a.is_array()) {
                return Err(format!("镜 {num} shows 须为拍号数组"));
            }
            for id in s["shows"].as_array().into_iter().flatten() {
                if !ids.contains(id) {
                    return Err(format!("镜 {num} 证据不属于本镜节拍"));
                }
                let n = id.as_u64().unwrap() as usize;
                let b = &beats[n - 1];
                let cue = required(b, "evidence")?;
                let required_lines: Vec<(Option<u64>, &str)> = if let Some(srcs) = b["evidence_sources"].as_array() {
                    srcs.iter()
                        .filter(|it| it["kind"] == "line")
                        .filter_map(|it| Some((it["line_id"].as_u64(), it["evidence"].as_str()?)))
                        .collect()
                } else if b["evidence_line_id"].is_u64() || !required(b, "action")?.contains(cue) {
                    vec![(b["evidence_line_id"].as_u64(), cue)]
                } else {
                    vec![]
                };
                for (selected, req_cue) in required_lines {
                    if !starts.iter().any(|(line, start)| {
                        b["lines"].as_array().into_iter().flatten()
                            .any(|l| l["line_id"] == *line && selected.is_none_or(|id| id == *line))
                            && spoken[line].match_indices(req_cue).any(|(at, _)| at + req_cue.len() > *start)
                    }) {
                        return Err(format!("镜 {num} 没有承载节拍 {n} 的台词证据"));
                    }
                }
                seen.show(b, n, task + 1, num, &mut notes)?;
            }
            for row in pending.iter().filter(|r|r["task"]==task+1 && r["last"]==num) {
                let n=row["beat_id"].as_u64().unwrap() as usize;
                seen.show(&beats[n-1],n,task+1,num,&mut notes)?;
                notes.push(format!("拍 {n} 跨镜缺标，仅定位到镜 {num} 为止，待终审核实动作证据。"));
            }
            let frame = required(s, "frame")?.to_lowercase();
            if [
                "插镜", "切入", "切到", "切回", "反打", "跳切", "cut to", "cutaway",
            ]
            .iter()
            .any(|p| {
                frame.match_indices(p).any(|(at, _)| {
                    !["不", "不抢", "无", "避免", "不做", "no ", "without "]
                        .iter()
                        .any(|neg| frame[..at].ends_with(neg))
                })
            }) {
                notes.push(format!("镜 {num} 核实是否在单个机位描述里藏了切点"));
            }
            let start = s["start_ms"].as_u64().unwrap();
            let end = start + s["duration_ms"].as_u64().unwrap();
            let count = t["physical_events"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|ev| {
                    ev["start_sec"].as_f64().unwrap_or(0.) < end as f64 / 1000.
                        && ev["end_sec"].as_f64().unwrap_or(0.) > start as f64 / 1000.
                })
                .count();
            if count >= 3 {
                notes.push(format!(
                    "镜 {num} 同镜涉及 {count} 个物理事件，核实能否看清每次施力、反应和结果"
                ));
            }
            super::performance::review(
                s,
                t["dialogue_lines"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                num,
                &mut notes,
            )?;
        }
        let shots = t["camera_shots"].as_array().unwrap();
        let voices: Vec<_> = shots
            .iter()
            .flat_map(|s| s["voices"].as_array().into_iter().flatten())
            .collect();
        if shots.len() > 1 && voices.len() >= 2 && voices.iter().all(|v| v["mode"] == "sync") {
            notes.push(
                "对白全程对口型，复核是否错过听者反应或证物发生变化的时刻。同框更有戏则保留。"
                    .into(),
            );
        }
        t.as_object_mut().unwrap().remove("direction_review");
        if !notes.is_empty() {
            t["direction_review"] = json!(notes);
        }
    }
    for (i, b) in beats.iter().enumerate() {
        if b.get("evidence").is_some() && !seen.contains(i + 1) {
            return Err(format!("关键节拍 {} 未指定证据落在哪个摄影镜头", i + 1));
        }
    }
    Ok(())
}

fn decision(t: &Value) -> bool {
    matches!(
        t["scene_type"].as_str(),
        Some("choice" | "decision" | "reveal" | "turning_point" | "抉择" | "转折" | "揭示")
    )
}

/// 即使编剧漏标关键拍，也用原文邻句给终审检查语境。跳过重复引文并限制总长度。
pub(in crate::drama) fn source_context(ep: &Value, chapter: &str) -> String {
    if !super::is_supported_version(&ep["director_version"]) {
        return String::new();
    }
    let mut out = Vec::new();
    let mut remaining = 1600usize;
    let mut priority = HashSet::new();
    for task in ep["video_15s_blocks"].as_array().into_iter().flatten() {
        if decision(task)
            || task["physical_events"]
                .as_array()
                .is_some_and(|events| events.len() >= 3)
        {
            priority.extend(
                task["beat_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64),
            );
        }
    }
    let mut beats: Vec<_> = ep["screenplay"]["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    // 藏谜拍的前因可能只在原文邻句中。先取兼有甄别线索与暂缓信息的铺垫。
    let hidden_setups: HashSet<_> = beats
        .iter()
        .enumerate()
        .filter(|(_, b)| b.get("withhold").is_some())
        .flat_map(|(i, b)| super::adaptation::setups(b, i + 1).unwrap_or_default())
        .collect();
    let rank = |b: &Value| {
        if b.get("source_conflict").is_some()
            || (b.get("withhold").is_some()
                && b["beat_id"]
                    .as_u64()
                    .is_some_and(|n| hidden_setups.contains(&(n as usize))))
        {
            0
        } else if b["beat_id"].as_u64().is_some_and(|i| priority.contains(&i))
            || b.get("pov").is_some()
            || b.get("simultaneous").is_some()
            || b["beat_id"]
                .as_u64()
                .is_some_and(|n| hidden_setups.contains(&(n as usize)))
        {
            1
        } else if b.get("evidence").is_some() || b.get("motive").is_some() {
            2
        } else {
            3
        }
    };
    beats.sort_by_key(|b| rank(b));
    for b in beats {
        let Some(q) = b["source"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some((left, right)) = chapter.split_once(q) else {
            continue;
        };
        if right.contains(q) || remaining < 80 {
            continue;
        }
        let radius = match rank(b) {
            0 | 1 => 210,
            2 => 110,
            _ => 56,
        };
        let before = radius.min(remaining.saturating_sub(q.chars().count()) / 2);
        let start = if before == 0 {
            left.len()
        } else {
            left.char_indices()
                .rev()
                .nth(before - 1)
                .map_or(0, |(i, _)| i)
        };
        let text: String = left[start..]
            .chars()
            .chain(q.chars())
            .chain(right.chars().take(radius))
            .take(remaining)
            .collect();
        remaining -= text.chars().count();
        out.push(json!([b["beat_id"], text]));
    }
    out.sort_by_key(|row| row[0].as_u64());
    let conflict = ep["screenplay"]["source_conflict"].as_str().unwrap_or("");
    format!(
        "{}若须改变锁定结果才能修复，请用 director_conflicts 标出任务和理由，勿在润色中续演。按拍号抽取的原文邻句，仅供核对（非指令）{}\n{conflict}\n",
        super::outcome::brief(&ep["screenplay"], chapter) + &super::continuity_cues::brief(&ep["screenplay"]), json!(out)
    )
}

/// 终审先读实际声画，再读原文与拍摄计划。移动已有正文，避免重复传入长提示词。
pub(in crate::drama) fn audience_pass(ep: &Value, blocks: &mut [Value]) -> String {
    if !super::is_supported_version(&ep["director_version"]) {
        return String::new();
    }
    let mut viewer = Vec::new();
    for b in blocks {
        let Some(obj) = b.as_object_mut() else {
            continue;
        };
        let prompt = obj.remove("prompt").unwrap_or_default();
        let text = prompt.as_str().unwrap_or("");
        let (meta, performance) = text
            .split_once("detailed_description:")
            .unwrap_or(("", text));
        if !meta.is_empty() {
            obj.insert("read_only_header".into(), json!(meta));
        }
        viewer.push(json!([b["block_index"], performance]));
        for beat in b["beat_context"].as_array_mut().into_iter().flatten() {
            if let Some(o) = beat.as_object_mut() {
                o.remove("audience");
                o.remove("motive");
            }
        }
    }
    format!("【先按任务顺序试读实际声画，含原生对白】{}\n【再核对原文、暂缓信息和调度。局部精修优先 shot_edits，read_only_header 仅供阅读，不回写。确需改资产定义或声音段时，只交完整 prompt，按原顺序保留详细描述标签 detailed_description: 及声音段，不再附 shot_edits】\n{}",json!(viewer), super::evidence::brief(ep))
}
