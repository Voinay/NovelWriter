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
            let action = beat.get("evidence_line_id").is_none() && required(beat, "action")?.contains(cue);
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
