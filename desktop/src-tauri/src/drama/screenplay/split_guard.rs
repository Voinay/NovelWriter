//! 导演 `shows` 结构化对象校验归一化、受权状态安全拆分边界执行器与唯一无引号引文定位。
//!
//! 关键不变量：
//! 1. `shows` 允许结构化对象（如 `{"beat_id": N, "evidence": ...}`），仅当 `beat_id` 合法且附带事实不与该拍矛盾时归一化并保留 `shows_provenance`；
//! 2. 受权拆分必须提供可证分界状态 `boundary_state`（左段终态 == 右段初态，禁止复制整场初态/终态），并同步重映射后续任务接力父号与配乐 `block_id`；缺可信边界时局部退回导演。

use serde_json::{json, Value};
use std::collections::HashSet;

fn char_overlap_ratio(needle: &str, haystack: &str) -> f64 {
    let n_chars: HashSet<char> = needle.chars().filter(|c| !c.is_whitespace()).collect();
    if n_chars.is_empty() { return 1.0; }
    let h_chars: HashSet<char> = haystack.chars().filter(|c| !c.is_whitespace()).collect();
    n_chars.intersection(&h_chars).count() as f64 / n_chars.len() as f64
}

fn verify_show_object_against_beat(obj: &Value, beat: &Value, loc: &str, beat_id: usize) -> Result<(), String> {
    if let Some(lid) = obj.get("line_id").and_then(Value::as_u64) {
        let has_line = beat["lines"].as_array().into_iter().flatten().any(|l| l["line_id"].as_u64() == Some(lid));
        let conflict_selected = beat["evidence_line_id"].as_u64().is_some_and(|e| e != lid);
        if !has_line || conflict_selected {
            return Err(format!("{loc} shows 对象附带 line_id={lid} 与节拍 {beat_id} 证据不符"));
        }
    }
    if let Some(kind) = obj.get("kind").or_else(|| obj.get("source_type")).and_then(Value::as_str) {
        if kind == "action" && beat.get("evidence_line_id").is_some() {
            return Err(format!("{loc} shows 对象声称 action，但节拍 {beat_id} 证据锁定在台词"));
        }
        if kind == "line" && beat["lines"].as_array().map_or(true, Vec::is_empty) {
            return Err(format!("{loc} shows 对象声称 line，但节拍 {beat_id} 无台词"));
        }
    }
    for key in ["evidence", "claim", "text", "summary"] {
        if let Some(claim) = obj.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            let mut corpus = String::new();
            for field in ["evidence", "action", "source", "audience"] {
                if let Some(s) = beat[field].as_str() { corpus.push_str(s); corpus.push('\n'); }
            }
            for line in beat["lines"].as_array().into_iter().flatten() {
                if let Some(s) = line["line"].as_str() { corpus.push_str(s); corpus.push('\n'); }
            }
            let direct = corpus.contains(claim) || beat["evidence"].as_str().is_some_and(|e| claim.contains(e) || e.contains(claim));
            if !direct && char_overlap_ratio(claim, &corpus) < 0.30 {
                return Err(format!("{loc} shows 对象附带事实「{claim}」与节拍 {beat_id} 锁定证据矛盾，拒绝静默吞掉"));
            }
        }
    }
    Ok(())
}

/// 归一化导演镜头的 `shows` 数组：兼容整型拍号与结构化对象，保留旁证并拦截附带事实矛盾。
pub(super) fn normalize_shows(beats: &[Value], tasks: &mut [Value]) -> Result<(), String> {
    for (ti, task) in tasks.iter_mut().enumerate() {
        for (si, shot) in task["camera_shots"].as_array_mut().into_iter().flatten().enumerate() {
            let Some(arr) = shot.get("shows").and_then(Value::as_array) else { continue };
            if !arr.iter().any(Value::is_object) { continue; }
            let loc = format!("任务 {} 镜 {}", ti + 1, si + 1);
            let beat_ids: Vec<u64> = shot["beat_ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            let mut normalized = Vec::with_capacity(arr.len());
            let mut provenance = Vec::new();
            for entry in arr {
                if let Some(n) = entry.as_u64() { normalized.push(json!(n)); continue; }
                let Some(obj) = entry.as_object() else { return Err(format!("{loc} shows 条目必须为正整数拍号或含 beat_id 的对象")); };
                let Some(n) = obj.get("beat_id").and_then(Value::as_u64).filter(|&v| v > 0) else { return Err(format!("{loc} shows 对象缺少有效 beat_id")); };
                if n as usize > beats.len() || !beat_ids.contains(&n) { return Err(format!("{loc} shows 对象 beat_id={n} 不属于本镜节拍")); }
                verify_show_object_against_beat(entry, &beats[n as usize - 1], &loc, n as usize)?;
                if !normalized.contains(&json!(n)) { normalized.push(json!(n)); }
                provenance.push(entry.clone());
            }
            shot["shows_normalized_from"] = shot["shows"].clone();
            shot["shows_provenance"] = json!(provenance);
            shot["shows"] = json!(normalized);
        }
    }
    Ok(())
}

struct SplitCandidate {
    after_shot: usize,
    next_mode: String,
    boundary_state: Option<Value>,
    boundary_unchanged: bool,
    boundary_basis: Option<String>,
    left_goal: Option<String>,
    right_goal: Option<String>,
}

fn authorized_boundaries(task: &Value) -> Vec<SplitCandidate> {
    let mut out = Vec::new();
    let raw = task.get("allowed_split_after_shot").or_else(|| task.get("split_boundaries"));
    for item in raw.and_then(Value::as_array).into_iter().flatten() {
        if let Some(k) = item.as_u64().filter(|&v| v > 0) {
            out.push(SplitCandidate { after_shot: k as usize, next_mode: "independent".into(), boundary_state: None, boundary_unchanged: false, boundary_basis: None, left_goal: None, right_goal: None });
        } else if let Some(k) = item.get("after_shot").and_then(Value::as_u64).filter(|&v| v > 0) {
            let next_mode = item.get("next_continuity_mode").and_then(Value::as_str)
                .filter(|m| matches!(*m, "independent" | "continue_tail")).unwrap_or("independent").to_string();
            let boundary_state = item.get("boundary_state").filter(|v| v.is_object()).cloned();
            let boundary_unchanged = item.get("boundary_unchanged").and_then(Value::as_bool).unwrap_or(false);
            let boundary_basis = item.get("boundary_basis").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            let left_goal = item.get("left_goal").and_then(Value::as_str).map(String::from);
            let right_goal = item.get("right_goal").and_then(Value::as_str).map(String::from);
            out.push(SplitCandidate { after_shot: k as usize, next_mode, boundary_state, boundary_unchanged, boundary_basis, left_goal, right_goal });
        }
    }
    out.sort_by_key(|c| c.after_shot);
    out.dedup_by_key(|c| c.after_shot);
    out
}

fn resolve_provable_boundary_state(task: &Value, shots: &[Value], cand: &SplitCandidate, left_ms: u64) -> Result<Value, String> {
    let shot_exit = shots.get(cand.after_shot - 1).and_then(|s| s.get("exit_state")).filter(|v| v.is_object()).cloned();
    if let (Some(se), Some(bs)) = (&shot_exit, &cand.boundary_state) {
        if se != bs {
            return Err(format!("边界 after_shot={} 的 boundary_state 与分界镜自身 exit_state 不一致", cand.after_shot));
        }
    }
    let state = shot_exit
        .or_else(|| cand.boundary_state.clone())
        .ok_or_else(|| format!("边界 after_shot={} 缺少可证分界状态 boundary_state，禁止复制整场初态/终态", cand.after_shot))?;
    if !crate::drama::storyboard_state::valid(&state) {
        return Err(format!("边界 after_shot={} 的 boundary_state 非有效状态对象", cand.after_shot));
    }
    let (orig_entry, orig_exit) = (&task["entry_state"], &task["exit_state"]);
    if orig_entry != orig_exit && &state == orig_exit {
        return Err(format!("边界 after_shot={} 的 boundary_state 照抄整场 exit_state，会在前半段提前宣告后半段结果", cand.after_shot));
    }
    if orig_entry != orig_exit && &state == orig_entry {
        let left_sec = left_ms as f64 / 1000.0;
        let left_completed_event = task["physical_events"].as_array().into_iter().flatten()
            .any(|ev| ev["end_sec"].as_f64().is_some_and(|e| e <= left_sec + 1e-6));
        let attested = cand.boundary_unchanged || cand.boundary_basis.is_some();
        if !attested || left_completed_event {
            return Err(format!(
                "边界 after_shot={} 的 boundary_state 照抄整场 entry_state 且缺少静止/回位依据（或前段已完成物理事件），请提供真实分界状态或显式标注 boundary_unchanged:true",
                cand.after_shot
            ));
        }
    }
    Ok(state)
}

fn boundary_cuts_event_or_line(task: &Value, shots: &[Value], split_idx: usize, split_ms: u64) -> Option<String> {
    let split_sec = split_ms as f64 / 1000.0;
    for ev in task["physical_events"].as_array().into_iter().flatten() {
        let (a, b) = (ev["start_sec"].as_f64().unwrap_or(-1.0), ev["end_sec"].as_f64().unwrap_or(-1.0));
        if a >= 0.0 && a < split_sec && split_sec < b {
            return Some(format!("会切断连续物理事件 {}（{a}–{b}s）", ev["event_id"].as_str().unwrap_or("event")));
        }
    }
    let (left_last, right_first) = (shots.get(split_idx - 1)?, shots.get(split_idx)?);
    if let (Some(lv), Some(rv)) = (left_last["voices"].as_array(), right_first["voices"].as_array()) {
        if let (Some(a), Some(b)) = (lv.last(), rv.first()) {
            if a["line_id"].is_u64() && a["line_id"] == b["line_id"] {
                return Some(format!("会切断同一句对白 {}", a["line_id"]));
            }
            if a["continues"] == true || a.get("through").is_some() {
                return Some("会切断跨镜半句对白".into());
            }
        }
    }
    None
}

fn derive_goal(shots: &[Value], fallback: &Value) -> Value {
    let joined: Vec<&str> = shots.iter().filter_map(|s| s["purpose"].as_str().map(str::trim).filter(|x| !x.is_empty())).collect();
    if joined.is_empty() { fallback.clone() } else { json!(joined.join("→")) }
}

fn scope_refs_for_half(refs: Option<&Vec<Value>>, shots: &[Value]) -> Value {
    let Some(arr) = refs else { return Value::Null };
    let visible: HashSet<&str> = shots.iter()
        .flat_map(|s| s["visible"].as_array().into_iter().flatten().filter_map(Value::as_str))
        .collect();
    let kept: Vec<Value> = arr.iter().filter(|tok| {
        let s = tok.as_str().unwrap_or("");
        if s.contains("scene-") || s.contains("prop-") || s.contains("#voice/") { return true; }
        let name = s.rsplit_once(':').map(|(_, n)| n.trim_end_matches('}')).unwrap_or("");
        name.is_empty() || visible.is_empty() || visible.contains(name)
    }).cloned().collect();
    json!(kept)
}

fn split_task_at(
    task: &Value, cand: &SplitCandidate, split_ms: u64, boundary_state: Value, left_new_idx: usize,
) -> (Value, Value) {
    let shots = task["camera_shots"].as_array().unwrap();
    let (l_shots, r_shots) = (&shots[..cand.after_shot], &shots[cand.after_shot..]);
    let split_sec = split_ms as f64 / 1000.0;
    let (mut left, mut right) = (task.clone(), task.clone());
    left["camera_shots"] = json!(l_shots);
    right["camera_shots"] = json!(r_shots);
    left["exit_state"] = boundary_state.clone();
    right["entry_state"] = boundary_state;
    left["beat_goal"] = cand.left_goal.as_ref().map(|g| json!(g)).unwrap_or_else(|| derive_goal(l_shots, &task["beat_goal"]));
    right["beat_goal"] = cand.right_goal.as_ref().map(|g| json!(g)).unwrap_or_else(|| derive_goal(r_shots, &task["beat_goal"]));
    if let Some(refs) = task["referenced_assets"].as_array() {
        left["referenced_assets"] = scope_refs_for_half(Some(refs), l_shots);
        right["referenced_assets"] = scope_refs_for_half(Some(refs), r_shots);
    }
    if let Some(evs) = task["physical_events"].as_array() {
        let (mut l_evs, mut r_evs) = (Vec::new(), Vec::new());
        for ev in evs {
            if ev["end_sec"].as_f64().unwrap_or(0.0) <= split_sec + 1e-6 {
                l_evs.push(ev.clone());
            } else {
                let mut shifted = ev.clone();
                if let (Some(s), Some(e)) = (ev["start_sec"].as_f64(), ev["end_sec"].as_f64()) {
                    shifted["start_sec"] = json!(((s - split_sec).max(0.0) * 1000.0).round() / 1000.0);
                    shifted["end_sec"] = json!(((e - split_sec).max(0.0) * 1000.0).round() / 1000.0);
                }
                r_evs.push(shifted);
            }
        }
        left["physical_events"] = json!(l_evs);
        right["physical_events"] = json!(r_evs);
    }
    right["continuity_mode"] = json!(cand.next_mode);
    if cand.next_mode == "continue_tail" {
        right["opening_frame_mode"] = json!("relay_tail");
        right["relay_from_block_index"] = json!(left_new_idx);
    } else {
        right["opening_frame_mode"] = json!("in_medias_res");
        right["relay_from_block_index"] = Value::Null;
    }
    right["split_from_authorized_boundary"] = json!(true);
    for t in [&mut left, &mut right] {
        if let Some(o) = t.as_object_mut() {
            o.remove("allowed_split_after_shot");
            o.remove("split_boundaries");
        }
    }
    (left, right)
}

fn remap_bgm_block_id(raw: &str, old_to_new: &[(usize, usize)]) -> String {
    let parse = |tok: &str| -> Option<(char, usize)> {
        let mut ch = tok.chars();
        let prefix = ch.next()?;
        if !matches!(prefix, 'T' | 'S') { return None; }
        let n: usize = ch.as_str().parse().ok()?;
        (n > 0 && n <= old_to_new.len()).then_some((prefix, n))
    };
    if let Some((a, b)) = raw.split_once('-') {
        if let (Some((p1, n1)), Some((p2, n2))) = (parse(a.trim()), parse(b.trim())) {
            return format!("{p1}{:02}-{p2}{:02}", old_to_new[n1 - 1].0, old_to_new[n2 - 1].1);
        }
    } else if let Some((p, n)) = parse(raw.trim()) {
        let (lo, hi) = old_to_new[n - 1];
        return if lo == hi { format!("{p}{lo:02}") } else { format!("{p}{lo:02}-{p}{hi:02}") };
    }
    raw.to_string()
}

/// 仅当任务超出单次生成上限时，尝试沿导演声明且带可证 `boundary_state` 的 `allowed_split_after_shot` 安全拆分，
/// 并重映射所有后续任务的 `relay_from_block_index` 与 `bgm_cue_sheet` 任务标识。
pub(super) fn apply_authorized_splits(tasks: &mut Vec<Value>, plan: &mut Value, max: u32) -> Result<(), String> {
    let cap_ms = u64::from(max.min(15)) * 1000;
    let mut out: Vec<Value> = Vec::with_capacity(tasks.len());
    let mut old_to_new: Vec<(usize, usize)> = Vec::with_capacity(tasks.len());
    let mut any_split = false;

    for (idx, task) in tasks.iter().enumerate() {
        let first_new = out.len() + 1;
        let Some(shots) = task["camera_shots"].as_array() else {
            out.push(task.clone());
            old_to_new.push((first_new, first_new));
            continue;
        };
        let total_ms: u64 = shots.iter().filter_map(|s| s["duration_ms"].as_u64()).sum();
        if total_ms <= cap_ms {
            out.push(task.clone());
            old_to_new.push((first_new, first_new));
            continue;
        }
        let bounds = authorized_boundaries(task);
        if bounds.is_empty() {
            return Err(format!("任务 {} 总时长 {}ms 超过单次上限 {}ms，且未提供导演受权拆分边界 allowed_split_after_shot", idx + 1, total_ms, cap_ms));
        }
        let mut chosen = None;
        let mut blocked = Vec::new();
        for cand in &bounds {
            let k = cand.after_shot;
            if k == 0 || k >= shots.len() { blocked.push(format!("边界 after_shot={k} 越界")); continue; }
            let left_ms: u64 = shots[..k].iter().filter_map(|s| s["duration_ms"].as_u64()).sum();
            let right_ms = total_ms.saturating_sub(left_ms);
            if left_ms > cap_ms || right_ms > cap_ms {
                blocked.push(format!("边界 after_shot={k} 拆分后仍超上限（左 {left_ms}ms / 右 {right_ms}ms）"));
                continue;
            }
            if let Some(reason) = boundary_cuts_event_or_line(task, shots, k, left_ms) {
                blocked.push(format!("边界 after_shot={k} 不可用：{reason}"));
                continue;
            }
            match resolve_provable_boundary_state(task, shots, cand, left_ms) {
                Ok(bs) => { chosen = Some((cand, left_ms, bs)); break; }
                Err(e) => blocked.push(e),
            }
        }
        let Some((cand, left_ms, bs)) = chosen else {
            return Err(format!("任务 {} 总时长 {}ms 超过上限 {}ms，所有受权拆分边界均冲突：{}", idx + 1, total_ms, cap_ms, blocked.join("；")));
        };
        let (left, right) = split_task_at(task, cand, left_ms, bs, first_new);
        out.push(left);
        out.push(right);
        old_to_new.push((first_new, first_new + 1));
        any_split = true;
    }

    if any_split {
        for t in &mut out {
            if t.get("split_from_authorized_boundary") == Some(&json!(true)) { continue; }
            if let Some(old_p) = t["relay_from_block_index"].as_u64().map(|v| v as usize) {
                if old_p > 0 && old_p <= old_to_new.len() {
                    t["relay_from_block_index"] = json!(old_to_new[old_p - 1].1);
                }
            }
        }
        if let Some(cues) = plan.pointer_mut("/bgm_cue_sheet/cues").and_then(Value::as_array_mut) {
            for cue in cues {
                if let Some(bid) = cue["block_id"].as_str() {
                    cue["block_id"] = json!(remap_bgm_block_id(bid, &old_to_new));
                }
            }
        }
    }
    *tasks = out;
    Ok(())
}

/// 唯一引文兜底：仅当剥离引号与换行后在原文中严格唯一匹配（且有效长度 >= 6）且输入本身不含引号时还原原始原文切片。
pub(super) fn locate_unquoted_unique<'a>(src: &'a str, q: &str) -> Option<&'a str> {
    if q.contains(['“', '”', '‘', '’', '"', '\'']) { return None; }
    let keep = |c: char| !matches!(c, '“' | '”' | '‘' | '’' | '"' | '\'' | '\r' | '\n');
    let needle: String = q.chars().filter(|&c| keep(c)).collect();
    if needle.chars().count() < 6 { return None; }
    let (mut key, mut offsets) = (String::with_capacity(src.len()), Vec::with_capacity(src.len()));
    for (i, c) in src.char_indices() {
        if keep(c) { offsets.push(i); key.push(c); }
    }
    let at = key.find(&needle)?;
    if key.rfind(&needle) != Some(at) { return None; }
    let start = key[..at].chars().count();
    let end_idx = offsets[start + needle.chars().count() - 1];
    Some(&src[offsets[start]..end_idx + src[end_idx..].chars().next()?.len_utf8()])
}

#[cfg(test)]
#[path = "p1a_tests.rs"]
mod p1a_tests;
