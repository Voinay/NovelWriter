//! 把剧本中的回扣对应到实际放映顺序，只提示复核，不替观众判定人物关系。
use super::{adaptation::setups, required};
use serde_json::Value;
use std::collections::HashMap;

/// 排练前指出观众从哪里获得依据。不会把剧情说明、旁证或未知信息当成戏内事实。
pub(super) fn brief(doc: &Value) -> Result<String, String> {
    let beats = doc["beats"].as_array().ok_or("空剧本")?;
    let mut rows = Vec::new();
    for (i, b) in beats.iter().enumerate() {
        let n = i + 1;
        let parents = setups(b, n)?;
        if parents.is_empty() {
            continue;
        }
        let mut cues = Vec::new();
        for id in parents.into_iter().chain([n]) {
            let beat = &beats[id - 1];
            let cue = required(beat, "evidence")?;
            let action =
                beat.get("evidence_line_id").is_none() && required(beat, "action")?.contains(cue);
            let spoken = beat["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|line| line["line"].as_str().is_some_and(|s| s.contains(cue)));
            let channel = match (action, spoken) {
                (true, true) => "动作或台词",
                (true, false) => "动作",
                (false, true) => "台词",
                _ => return Err(format!("节拍 {id} 没有可演依据")),
            };
            cues.push(format!("{id}{channel}"));
        }
        let payoff = cues.pop().unwrap();
        let hidden = if b.get("withhold").is_some() {
            "（区分必要前提和悬念）"
        } else {
            ""
        };
        rows.push(format!("{} → {payoff}{hidden}", cues.join("、")));
    }
    if rows.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "\n【铺垫排练，编号是节拍】台词听完整时才成立。动作要可辨，给反应留时。\n{}\n",
        rows.join("\n")
    ))
}

/// 同镜不强迫切开。保留首次可辨的位置，供跨任务和终审回看。
#[derive(Default)]
pub(super) struct Seen(HashMap<usize, (usize, usize)>);

impl Seen {
    /// 数据层只认已声明的先后。事实是否确实可见、可听交终审对照正文。
    pub(super) fn show(
        &mut self,
        b: &Value,
        n: usize,
        task: usize,
        shot: usize,
        notes: &mut Vec<String>,
    ) -> Result<(), String> {
        if self.0.contains_key(&n) {
            return Ok(());
        }
        let mut places = vec![];
        let mut same = false;
        for prior in setups(b, n)? {
            let Some(&(t, s)) = self.0.get(&prior) else {
                return Err(format!(
                    "任务 {task} 镜 {shot} 在铺垫 {prior} 可辨之前兑现节拍 {n}"
                ));
            };
            same |= (t, s) == (task, shot);
            places.push(format!("拍{prior}@T{t}镜{s}"));
        }
        if !places.is_empty() {
            let mut note = format!(
                "镜 {shot} 兑现拍 {n}，回看{}。核实哪些事实、关系或选择已有声画依据。",
                places.join("、")
            );
            if same {
                note.push_str("同镜先后须在表演中可辨。");
            }
            if places.len() > 3 {
                note.push_str("线索多，复核主要刺激是否被淹没。");
            }
            if b.get("withhold").is_some() {
                note.push_str(
                    "遮住说明，区分物证能证明的事、观众在此刻需要懂的代价和仍可隐藏的答案。",
                );
            }
            notes.push(note);
        }
        self.0.insert(n, (task, shot));
        Ok(())
    }

    /// 没有任何摄影镜头承载的证据不得通过。
    pub(super) fn contains(&self, id: usize) -> bool {
        self.0.contains_key(&id)
    }
}

/// 仅定位连续独占同一动作拍的待审范围。不可将末镜当作已证实的 shows。
pub(super) fn candidate(tasks: &[Value], b: &Value, n: usize) -> Option<Value> {
    if b["action"] != b["evidence"]
        || b["action"].as_str()?.trim().is_empty()
        || b.get("source_claim").is_some()
        || b.get("evidence_line_id").is_some()
        || b["lines"].as_array().is_some_and(|v| !v.is_empty())
        || b["evidence_sources"]
            .as_array()
            .is_some_and(|v| v.len() != 1 || v[0]["kind"] != "action")
    {
        return None;
    }
    let id = serde_json::json!(n);
    let mut shots = Vec::new();
    let mut last: Option<(usize, usize)> = None;
    for (t, task) in tasks.iter().enumerate() {
        for (i, s) in task["camera_shots"].as_array()?.iter().enumerate() {
            if !s["beat_ids"].as_array()?.contains(&id) {
                continue;
            }
            if let Some((g, j)) = last {
                let joined = g + 1 == t
                    && i == 0
                    && j + 1 == tasks[g]["camera_shots"].as_array()?.len()
                    && matches!(
                        task["continuity_mode"].as_str(),
                        Some("independent" | "continue_tail")
                    )
                    && task
                        .get("narrative_time")
                        .is_none_or(|time| time == "sequential")
                    && tasks[g]
                        .get("narrative_time")
                        .is_none_or(|time| time == "sequential");
                if !joined && (g != t || j + 1 != i) {
                    return None;
                }
            }
            last = Some((t, i));
            if s["beat_ids"].as_array()?.len() != 1
                || s.get("shows").is_some()
                || s["voices"].as_array().is_some_and(|v| !v.is_empty())
            {
                return None;
            }
            shots.push(serde_json::json!([
                t + 1,
                i + 1,
                s["frame"].as_str()?,
                s["duration_ms"],
                s["visible"]
            ]));
        }
    }
    let (t, end) = last?;
    (shots.len()>1).then(||serde_json::json!({"beat_id":n,"task":t+1,"last":end+1,"shots":shots,"source":b["source"],"action":b["action"]}))
}

/// 区分完全缺标和明确倒序。跨镜候选只作为最晚可能完成的位置传给终审。
pub(super) fn ranges(beats: &[Value], tasks: &[Value]) -> Result<Vec<Value>, String> {
    let mut pending = vec![];
    for (i, b) in beats.iter().enumerate() {
        let n = i + 1;
        if b.get("evidence").is_none()
            || tasks
                .iter()
                .flat_map(|t| t["camera_shots"].as_array().into_iter().flatten())
                .any(|s| {
                    s["shows"]
                        .as_array()
                        .is_some_and(|a| a.contains(&serde_json::json!(n)))
                })
        {
            continue;
        }
        let Some(item) = candidate(tasks, b, n) else {
            return Err(format!(
                "关键节拍 {n} 未指定证据落在哪个摄影镜头，请核对 shows"
            ));
        };
        pending.push(item);
    }
    Ok(pending)
}
