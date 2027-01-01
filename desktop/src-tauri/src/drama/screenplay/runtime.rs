//! 编导共用的成片对时。只解释取舍和可执行的剪辑时长，不修改表演、对白或成片。
mod comparison;
use super::{boundaries, performance, ScriptCompileConfig};
use serde_json::{json, Value};

/// 导演拿到已锁剧本时先知晓原声压力。语速估计不会成为硬门禁。
pub(super) fn rehearsal(doc: &Value, cfg: &ScriptCompileConfig, min: u32) -> String {
    if cfg.target_episode_sec == 0 {
        return String::new();
    }
    let mut note = format!("单次生成至少{min}秒。小于此值的独立短段需留可安全裁去的余量。");
    let voice = performance::spoken_ms(doc);
    if voice > 0 {
        let delta = i64::from(cfg.target_episode_sec) * 1000 - voice as i64;
        note.push_str(&format!("若顺序说完，原声粗估{voice}毫秒，距目标余量{delta}毫秒（负值表示压力）。只作试排提示，换人和独占停顿另计。不能靠加速或删词消除差额。"));
    }
    note
}

fn changed_lines(before: &Value, after: &Value) -> Vec<String> {
    let lines = |ep: &Value| {
        ep["episode_script"]
            .as_str()
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !(s.starts_with('【') && s.ends_with('】')))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let new = lines(after);
    lines(before)
        .into_iter()
        .filter(|s| !new.contains(s))
        .take(2)
        .map(|s| s.chars().take(90).collect())
        .collect()
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.
}

/// 保存真实排演结果与两稿文字片段。只展示文本差异，不把措辞变化推断为剧情删减。
pub(in crate::drama) fn publish(ep: &mut Value, previous: Option<&Value>) {
    publish_from(ep, previous, "")
}

/// 只读当集原文用于两版对齐，无额外模型调用。
pub(in crate::drama) fn publish_from(ep: &mut Value, previous: Option<&Value>, chapter: &str) {
    let total = boundaries::planned_ms(ep);
    let mut protected = 0;
    let mut held = 0;
    let mut generated = 0;
    for block in ep["video_15s_blocks"].as_array().into_iter().flatten() {
        let kept = boundaries::task_ms(block);
        held += block["final_hold_ms"].as_u64().unwrap_or_default();
        let ms = |key: &str| block[key].as_f64().map(|v| (v * 1000.).round() as u64);
        generated += ms("generation_duration_sec")
            .or(ms("duration_sec"))
            .unwrap_or(kept);
        protected += kept.saturating_sub(ms("target_duration_sec").unwrap_or(kept));
    }
    ep["planned_cut_sec"] = json!(seconds(total));
    ep["target_duration_sec"] = json!(seconds(total).round() as u32);
    let mut report = json!({
        "script_sha256":ep["script_sha256"],"schedule_key":comparison::signature(ep),
        "settled_ms":held,"adjustment":ep.get("timing_adjustment"),
        "generated_sec":seconds(generated), "retained_extra_sec":seconds(protected),
        "note":ep["timing_note"].as_str().map(str::trim).filter(|s|!s.is_empty()).map(|s|s.chars().take(240).collect::<String>())
    });
    if let Some(old) = previous.filter(|v| {
        v["video_15s_blocks"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    }) {
        if let Some(rows) = comparison::compare(old, ep, chapter) {
            report["changes"] = rows;
        }
        report["previous_sec"] = json!(seconds(boundaries::planned_ms(old)));
        report["before"] = json!(changed_lines(old, ep));
        report["after"] = json!(changed_lines(ep, old));
    }
    ep["duration_report"] = report;
}

/// 人工稿重算计划，不让旧稿的判断替新稿背书。其它审核问题原样保留。
pub(in crate::drama) fn refresh_saved(ep: &mut Value) {
    if !ep["video_15s_blocks"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        return;
    }
    if !ep["duration_report"].is_object() && ep.get("director_target_sec").is_none() {
        return;
    }
    let script_changed = ep["duration_report"]["script_sha256"]
        .as_str()
        .is_some_and(|v| ep["script_sha256"] != v);
    let old = ep["duration_report"].clone();
    if script_changed {
        ep["timing_note"] = Value::Null;
    }
    let schedule_changed = old["schedule_key"]
        .as_str()
        .is_some_and(|k| k != comparison::signature(ep));
    if script_changed || schedule_changed {
        if let Some(o) = ep.as_object_mut() {
            o.remove("timing_adjustment");
        }
    }
    publish(ep, None);
    if script_changed || old["script_edited"] == true {
        ep["duration_report"]["script_edited"] = json!(true);
        ep["quality_gate_status"] = json!("needs_review");
    }
    if !script_changed && !schedule_changed {
        for k in ["previous_sec", "before", "after", "changes"] {
            if let Some(v) = old.get(k) {
                ep["duration_report"][k] = v.clone();
            }
        }
    }
    let note = boundaries::deviation(ep);
    for path in ["/qa_warnings", "/structural_verification/preflight_notes"] {
        if let Some(warnings) = ep.pointer_mut(path).and_then(Value::as_array_mut) {
            warnings.retain(|v| {
                !v.as_str()
                    .is_some_and(|s| s.starts_with("拍前对时 · 导演成片计划"))
            });
            if let Some(s) = &note {
                warnings.push(json!(s));
            }
        }
    }
    if !boundaries::meets_duration(ep) {
        ep["quality_gate_status"] = json!("needs_review");
    }
    if ep["structural_verification"].is_object() && ep["quality_gate_status"] == "needs_review" {
        ep["structural_verification"]["quality_gate_status"] = json!("needs_review");
    }
}
