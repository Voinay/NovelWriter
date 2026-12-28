//! 将导演分组投影为兼容蓝图和扁平任务。时钟、台词、切点从唯一来源派生。
use super::{required, ScriptCompileConfig};
use serde_json::{json, Value};
use std::collections::HashSet;

fn array<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>, String> {
    v[k].as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| format!("缺少 {k}"))
}

struct Lines<'a> {
    ordered: Vec<(usize, &'a Value)>,
    next: usize,
    consumed: usize,
}

impl Lines<'_> {
    fn place(
        &mut self,
        shot: &mut Value,
        dialogue: &mut Vec<Value>,
        speakers: &mut Vec<String>,
        ordinal: &mut usize,
    ) -> Result<(), String> {
        let mut fragments = Vec::new();
        if shot.get("voices").is_some() && !shot["voices"].is_array() {
            return Err("voices 格式错误".into());
        }
        for voice in shot["voices"].as_array().into_iter().flatten() {
            let (beat, line) = *self.ordered.get(self.next).ok_or("存在多余对白")?;
            let id = self.next + 1;
            if voice["line_id"] != id
                || !shot["beat_ids"].as_array().unwrap().contains(&json!(beat))
            {
                return Err(format!("对白 {id} 漏句、乱序或脱离起源节拍"));
            }
            let speaker = required(line, "speaker")?;
            let mode = required(voice, "mode")?;
            super::voice::validate(shot, voice, speaker, required(line, "voice_source_type")?)
                .map_err(|err| format!("对白 {id} {err}"))?;
            let full = required(line, "line")?;
            let rest = &full[self.consumed..];
            let part = if voice.get("through").is_some() {
                super::voice::prefix(rest, voice).map_err(|e| format!("对白 {id} {e}"))?
            } else if voice.get("part").is_some() {
                required(voice, "part")?
            } else {
                rest
            };
            if !rest.starts_with(part) {
                return Err(format!("对白 {id} 片段不匹配"));
            }
            let from = self.consumed != 0;
            if !from {
                dialogue.push(line.clone());
            }
            self.consumed += part.len();
            let more = self.consumed < full.len();
            if !speakers.iter().any(|s| s == speaker) {
                speakers.push(speaker.into());
            }
            let tag = speakers.iter().position(|s| s == speaker).unwrap() + 1;
            *ordinal += 1;
            let lang = line["language"].as_str().unwrap_or("Chinese");
            if !lang
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '-')
                || lang.trim().is_empty()
            {
                return Err("language 需为英文语言名".into());
            }
            fragments.push(json!({"line_id":id,"speaker":speaker,"slot":format!("[[V{}]]",*ordinal),"mode":mode,
              "speaker_no":tag,"text":part,"language":lang,"from_previous":from,"continues":more}));
            if let Some(detail) = voice.get("partial_view") {
                fragments.last_mut().unwrap()["partial_view"] = detail.clone();
            }
            if voice["mouth_visible"] == false {
                fragments.last_mut().unwrap()["mouth_visible"] = json!(false);
                if let Some(vp) = voice.get("visible_part") {
                    fragments.last_mut().unwrap()["visible_part"] = vp.clone();
                }
            }
            if let Some(window) = voice.get("reveal") {
                fragments.last_mut().unwrap()["reveal"] = window.clone();
            }
            if !more {
                self.next += 1;
                self.consumed = 0;
            }
        }
        if self.consumed != 0
            && (fragments.is_empty()
                || fragments
                    .iter()
                    .take(fragments.len() - 1)
                    .any(|f| f["continues"] == true))
        {
            return Err("跨切点台词必须相邻接续".into());
        }
        if fragments.iter().skip(1).any(|f| f["from_previous"] == true) {
            return Err("同镜不得拆半句".into());
        }
        shot["voices"] = json!(fragments);
        Ok(())
    }
}

fn check_events(
    task: &Value,
    cuts: &[f64],
    end: f64,
    events: &mut HashSet<String>,
) -> Result<(), String> {
    if task.get("physical_events").is_some_and(|v| !v.is_array()) {
        return Err("事件格式错误".into());
    }
    for ev in task["physical_events"].as_array().into_iter().flatten() {
        let id = required(ev, "event_id")?;
        if ev.get("start_ms").is_some() || ev.get("end_ms").is_some() {
            return Err(format!("任务层事件 {id} 请用 start_sec/end_sec，镜内毫秒须写在对应摄影镜头下"));
        }
        if !events.insert(id.trim().to_string()) {
            return Err(format!("连续事件 {id} 重复或被拆到不同任务"));
        }
        let a = ev["start_sec"].as_f64().unwrap_or(-1.);
        let b = ev["end_sec"].as_f64().unwrap_or(-1.);
        if a < 0. || a >= b || b > end {
            return Err(format!("事件 {id} 缺少合法局部时段，须在 0 至 {end}s 之间"));
        }
        if ev["camera_cut_policy"] != "allow_match_cut" {
            if let Some((i,cut)) = cuts.iter().enumerate().find(|(_,t)| a < **t && **t < b) {
                return Err(format!("事件 {id}（{a}–{b}s）被 {cut}s 切点中途切断（摄影镜头 {}→{}）。连续施力请保留到结果可见再切；若实际是观察后另起动作，请分别标出真实受力时段。",i+1,i+2));
            }
        }
    }
    Ok(())
}

/// 严格按导演给定的边界分组。不能满足生成条件时回报具体冲突。
pub(super) fn project(
    doc: &Value,
    mut plan: Value,
    cfg: &ScriptCompileConfig,
    min: u32,
    max: u32,
) -> Result<(Value, Value), String> {
    let beats = array(doc, "beats")?;
    super::contract::planning(doc, &plan, cfg.no_sub_no_bgm_lock)?;
    let mut lines = Lines {
        ordered: beats
            .iter()
            .enumerate()
            .flat_map(|(i, b)| {
                b["lines"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(move |l| (i + 1, l))
            })
            .collect(),
        next: 0,
        consumed: 0,
    };
    let mut covered = 0;
    let mut events = HashSet::new();
    let mut tasks = array(&plan, "tasks")?.clone();
    super::split_guard::apply_authorized_splits(&mut tasks, &mut plan, max)?;
    super::split_guard::normalize_shows(beats, &mut tasks)?;
    super::schedule_review::evidence(beats, &mut tasks);
    super::scheduling::locate(beats,&mut tasks);
    let mut shot_no = 0;
    for (i, task) in tasks.iter_mut().enumerate() {
        let idx = i + 1;
        if let Some(o)=task.as_object_mut(){o.remove("event_timing_notes");o.remove("action_timing_notes");}
        crate::drama::spatial_evidence::normalize(task);
        let mut shots = array(task, "camera_shots")?.clone();
        let mut elapsed = 0;
        let mut cuts = vec![];
        let mut ids = vec![];
        let mut speakers = vec![];
        let mut dialogue = vec![];
        let mut ordinal = 0;
        for (j, shot) in shots.iter_mut().enumerate() {
            shot_no += 1;
            required(shot, "frame")?;
            required(shot, "purpose")?;
            if !shot["visible"]
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string))
            {
                return Err(format!("摄影镜头 {shot_no} 缺 visible"));
            }
            for n in array(shot, "beat_ids")? {
                let id = n.as_u64().unwrap_or(0) as usize;
                if id == 0 || id > beats.len() || id > covered + 1 {
                    return Err(format!("摄影镜头 {shot_no} 节拍缺失或越序"));
                }
                covered = covered.max(id);
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            let ms = shot["duration_ms"]
                .as_u64()
                .filter(|&v| v > 0 && v <= 15000)
                .ok_or("非法摄影镜头时长")?;
            super::cut_boundary::validate_shot_directives(shot, j, ms)
                .map_err(|err| format!("任务 {idx} {err}"))?;
            if j > 0 {
                cuts.push(elapsed as f64 / 1000.);
            }
            shot["shot_id"] = json!(shot_no);
            shot["start_ms"] = json!(elapsed);
            elapsed += ms;
            lines
                .place(shot, &mut dialogue, &mut speakers, &mut ordinal)
                .map_err(|err| format!("任务 {idx} 摄影镜头 {} {err}", j + 1))?;
            super::voice::check_shot(task, shot)
                .map_err(|err| format!("任务 {idx} 摄影镜头 {} {err}", j + 1))?;
        }
        super::boundaries::project_events(task, &mut shots, idx)?;
        if lines.consumed != 0 {
            return Err(format!("任务 {idx} 将半句对白切到下一次生成"));
        }
        if !dialogue.is_empty() {
            elapsed=super::scheduling::settle(task,&mut shots,&cuts,elapsed,min,max);
        }
        let seconds = elapsed as f64 / 1000.;
        let generation = (seconds.ceil() as u32).max(min);
        if seconds < 1.5
            || generation > max.min(15)
            || elapsed % 100 != 0
            || (!dialogue.is_empty() && seconds != generation as f64)
        {
            // 当前分组必定退回，只附加已能确定的事件冲突，不调整导演给定的时钟。
            let detail = check_events(task, &cuts, seconds, &mut events)
                .err().map(|e| format!("。{e}")).unwrap_or_default();
            return Err(format!(
                "任务 {idx} 时长 {seconds}s 非法，请按0.1秒分组，含对白须完整占用请求时长{detail}"
            ));
        }
        super::performance::rehearse(task, &mut shots, &dialogue, &mut cuts)?;
        check_events(task, &cuts, seconds, &mut events).map_err(|e|format!("任务 {idx} {e}"))?;
        super::scheduling::relay(task,idx)?;
        if task["continuity_mode"] == "independent" && !task["relay_from_block_index"].is_null() {
            return Err(format!("任务 {idx} 独立起幅却指定接力"));
        }
        let mut context = Vec::new();
        for id in &ids {
            context.push(super::adaptation::context(beats, *id)?);
        }
        let existing_trim = task.get("trim_hint").filter(|v| v.is_object()).cloned();
        let obj = task.as_object_mut().unwrap();
        for key in [
            "prompt",
            "subshots",
            "prompt_variants",
            "trim_hint",
            "relay_from_block_key",
            "row_id",
        ] {
            obj.remove(key);
        }
        if seconds < generation as f64 {
            task["trim_hint"] = existing_trim.unwrap_or_else(|| {
                json!({"policy": "keep_head", "target_duration_sec": seconds, "generation_duration_sec": generation})
            });
        }
        if !matches!(
            task["narrative_time"].as_str(),
            Some("simultaneous" | "insert" | "flashback" | "time_skip")
        ) {
            task["narrative_time"] = json!("sequential");
        }
        task["director_version"] = json!(super::target_version(cfg));
        task["no_sub_no_bgm_lock"] = json!(cfg.no_sub_no_bgm_lock);
        task["block_index"] = json!(idx);
        task["source_blueprint_index"] = json!(idx);
        task["beat_ids"] = json!(ids);
        task["beat_context"] = json!(context);
        task["must_keep_beats"] = json!(shots.iter().map(|s| &s["frame"]).collect::<Vec<_>>());
        task["beat_summary"] = task["beat_goal"].clone();
        task["camera_shots"] = json!(shots);
        task["camera_cut_points"] = json!(cuts);
        task["dialogue_lines"] = json!(dialogue);
        task["target_duration_sec"] = json!(seconds);
        task["generation_duration_sec"] = json!(generation);
        task["aspect_ratio"] = json!(cfg.aspect_ratio);
        task["silence_lock"] = json!(cfg.silence_lock);
    }
    if covered != beats.len() || lines.next != lines.ordered.len() {
        return Err("剧本末尾节拍或对白未覆盖".into());
    }
    plan.as_object_mut().unwrap().remove("tasks");
    super::direction::review(beats, &mut tasks)?;
    let mut compatibility = tasks.clone();
    for b in &mut compatibility {
        let obj = b.as_object_mut().unwrap();
        for k in [
            "beat_context",
            "camera_shots",
            "dialogue_lines",
            "direction_review",
        ] {
            obj.remove(k);
        }
    }
    plan["block_blueprints"] = json!(compatibility);
    crate::drama::director_plan::validate_director_plan_completeness(&plan, max, 1)
        .map_err(|errs| errs.join("，"))?;
    let episode = json!({"video_15s_blocks":tasks,"episode_outline":doc["episode_outline"],"lighting_color_bible":plan["lighting_color_bible"],"bgm_cue_sheet":plan["bgm_cue_sheet"]});
    Ok((episode, plan))
}
