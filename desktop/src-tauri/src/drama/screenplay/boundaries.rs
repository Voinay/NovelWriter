//! 区分摄影切点、动作保护区间与生成任务边界。只转换显式时钟，不推断动作结束或自动换机位。
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// 摄影镜内事件只接受该镜的整数毫秒。进入排演前投影到原有任务秒表，防止排演移动保护区。
pub(super) fn project_events(
    task: &mut Value,
    shots: &mut [Value],
    number: usize,
) -> Result<(), String> {
    let mut appended = Vec::new();
    for (i, shot) in shots.iter_mut().enumerate() {
        let Some(events) = shot.get("physical_events") else {
            continue;
        };
        let label = format!("任务 {number} 摄影镜头 {}", i + 1);
        let start = shot["start_ms"].as_u64().ok_or("缺摄影起点")?;
        let duration = shot["duration_ms"].as_u64().ok_or("缺摄影时长")?;
        for (event_no, event) in events
            .as_array()
            .ok_or_else(|| format!("{label} 的 physical_events 须为数组"))?
            .iter()
            .enumerate()
        {
            let id = super::required(event, "event_id").map_err(|_|format!("{label} 第 {} 个物理事件缺 event_id，须附本镜 start_ms 和 end_ms，不可推测保护区间",event_no+1))?;
            let (Some(a), Some(b)) = (event["start_ms"].as_u64(), event["end_ms"].as_u64()) else {
                return Err(format!(
                    "{label} 事件 {id} 须用镜内 start_ms/end_ms，整组秒数请放在任务层"
                ));
            };
            if a >= b
                || b > duration
                || event.get("start_sec").is_some()
                || event.get("end_sec").is_some()
            {
                return Err(format!(
                    "{label} 事件 {id} 时钟混用或越界，镜内区间须在 0–{duration}ms，不能跨镜截短"
                ));
            }
            let mut flat = event.clone();
            let obj = flat.as_object_mut().unwrap();
            obj.remove("start_ms");
            obj.remove("end_ms");
            flat["start_sec"] = json!((start + a) as f64 / 1000.);
            flat["end_sec"] = json!((start + b) as f64 / 1000.);
            if flat.get("camera_cut_policy").is_none() {
                flat["camera_cut_policy"] = json!("avoid_during_action");
            }
            appended.push(flat);
        }
        shot.as_object_mut().unwrap().remove("physical_events");
    }
    if !appended.is_empty() {
        if task.get("physical_events").is_none() {
            task["physical_events"] = json!([]);
        }
        super::schedule_review::compare(task, &appended);
        let all = task["physical_events"]
            .as_array_mut()
            .ok_or("任务 physical_events 格式错误")?;
        all.extend(appended);
        all.sort_by(|a, b| {
            a["start_sec"]
                .as_f64()
                .partial_cmp(&b["start_sec"].as_f64())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    Ok(())
}

fn explicit_cut(text: &str) -> bool {
    static CUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)硬切|直接切|跳切|(?:切至|切到|切回)(?:反打|对侧|另一侧|另一机位|主观)|\b(?:hard|jump|smash) cut\b|\bcut to (?:reverse|pov)\b").unwrap()
    });
    static NEG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:不|无|勿|避免|禁止|未)(?:再|要|用|做|立即|直接)?(?:硬切|直接切|跳切|切至|切到|切回)|\b(?:no|avoid|without) (?:a )?(?:hard|jump|smash) cut\b").unwrap()
    });
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:硬切|跳切|直接切)(?:入场|起幅|开场|入画)|(?:开场|入场|起幅)(?:时|用)?(?:硬切|跳切)|\b(?:open|opens|start|starts) with (?:a )?hard cut\b"
    ).unwrap()
    });
    CUT.is_match(&ENTRY.replace_all(&NEG.replace_all(text, " "), " "))
}

/// 只提示相邻任务的明确换机位与强接力冲突。隔组回切、独立任务和连续长镜保留导演决定。
fn cut_relay(prev: &Value, next: &Value) -> Option<String> {
    if next["continuity_mode"] != "continue_tail"
        || !prev["block_index"].is_u64()
        || next["relay_from_block_index"] != prev["block_index"]
        || !explicit_cut(prev["transition"].as_str().unwrap_or(""))
    {
        return None;
    }
    Some(format!(
        "T{:02}→T{:02}",
        prev["block_index"].as_u64()?,
        next["block_index"].as_u64()?
    ))
}

/// 保留导演指定的分组和声桥，提示下游核对入场构图。
pub(super) fn relay_note(prev: &Value, next: &Value) -> Option<String> {
    cut_relay(prev, next).map(|pair| {
        format!("{pair} 换机位与尾帧接力并存。先核对首帧构图、支点与视轴，不能直接跳到新机位。")
    })
}

/// 两条路径共用全片对时，只有结构化摄影表再检查任务间切点。
pub(in crate::drama) fn review(ep: &Value, warnings: &mut Vec<String>) {
    if let Some(note) = deviation(ep) {
        warnings.push(note);
    }
    if !super::is_supported_version(&ep["director_version"]) {
        return;
    }
    let Some(tasks) = ep["video_15s_blocks"].as_array() else {
        return;
    };
    super::preflight::collect(ep, warnings);
    let cuts = tasks
        .windows(2)
        .filter_map(|p| cut_relay(&p[0], &p[1]))
        .collect::<Vec<_>>();
    if !cuts.is_empty() {
        warnings.push(format!(
            "拍前核位 · {} 转场要求切换，但下一任务使用尾帧接力。请核对构图，必要时改为组内切镜或独立起幅。",
            cuts.join("、")
        ));
    }
}

/// 只有可执行的裁剪才扣除补时。含对白或保留全长的任务按实际请求时长计。
pub(in crate::drama) fn planned_ms(ep: &Value) -> u64 {
    ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(task_ms)
        .fold(0, u64::saturating_add)
}

/// 单任务保留时长，供时间轴与整集复核共用。
pub(in crate::drama) fn task_ms(task: &Value) -> u64 {
    let requested = task["generation_duration_sec"]
        .as_f64()
        .or_else(|| task["duration_sec"].as_f64());
    let shots = task["camera_shots"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["duration_ms"].as_u64())
        .fold(0, u64::saturating_add);
    let target = task["target_duration_sec"]
        .as_f64()
        .or_else(|| (shots > 0).then_some(shots as f64 / 1000.))
        .or(requested)
        .unwrap_or(0.);
    let generation = requested.unwrap_or(target);
    let trim = matches!(
        task.pointer("/trim_hint/policy").and_then(Value::as_str),
        Some("keep_head" | "keep_tail")
    ) && !task["dialogue_lines"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
        && !crate::drama::trim_policy::unsafe_trim(task);
    let actual = if trim { target } else { target.max(generation) };
    (actual * 1000.).round() as u64
}

/// 时长复核与桌面展示用同一个成片时钟。
pub(in crate::drama) fn deviation(ep: &Value) -> Option<String> {
    let target = ep["director_target_sec"].as_u64().filter(|n| *n > 0)?;
    let ms = planned_ms(ep);
    let goal = target.saturating_mul(1000);
    let exact = ep["duration_exact"] == true;
    if ms == goal || (ms < goal && !exact) { return None; }
    let mode = if exact { "指定时长" } else if ep["duration_ceiling"] == true { "上限" } else { "参考" };
    let (relation, hint) = if ms > goal {
        ("超过", "先复核重复过场与信息，必要时回到剧本取舍，不截断动作或对白。")
    } else {
        ("短于", "可展开关键反应、必要步骤或结果，勿用静帧凑数。")
    };
    Some(format!("拍前对时 · 导演成片计划 {} 秒，{relation}{mode} {target} 秒，差 {} 秒。{hint}",
        ms as f64 / 1000., ms.abs_diff(goal) as f64 / 1000.))
}

/// 精确要求双向核对，上限允许提前结束，旧参考值不影响质量评级。
pub(in crate::drama) fn meets_duration(ep: &Value) -> bool {
    (ep["duration_ceiling"] != true && ep["duration_exact"] != true) || deviation(ep).is_none()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{kitchen, project};
    use super::*;

    #[test]
    fn project_relative_clock_once_and_keep_voice_cut() {
        let (doc, mut plan) = kitchen();
        let rows = &mut plan["tasks"][0];
        rows["physical_events"] = json!([{"event_id":"return","start_sec":10.5,"end_sec":11.1}]);
        rows["camera_shots"][1]["physical_events"] =
            json!([{"event_id":"lift","start_ms":0,"end_ms":5000,"description":"托起盖子"}]);
        let (ep, blueprint) = project(&doc, plan).unwrap();
        let b = &ep["video_15s_blocks"][0];
        assert_eq!(b["camera_cut_points"], json!([5.5, 10.5]));
        assert_eq!(b["camera_shots"][1]["voices"][0]["from_previous"], true);
        assert!(b["camera_shots"][1].get("physical_events").is_none());
        let e = &b["physical_events"][0];
        assert_eq!(e["start_sec"], 5.5);
        assert_eq!(e["end_sec"], 10.5);
        assert_eq!(e["camera_cut_policy"], "avoid_during_action");
        assert_eq!(e["description"], "托起盖子");
        assert_eq!(
            b["physical_events"],
            blueprint["block_blueprints"][0]["physical_events"]
        );
        let item = crate::drama::staging::with_openings(
            std::slice::from_ref(b),
            0,
            json!({"physical_events":b["physical_events"]}),
        );
        assert!(item["camera_shots"][1].get("physical_events").is_none());
    }

    #[test]
    fn reject_clock_drift_and_split_ids_without_retiming() {
        let (doc, plan) = kitchen();
        for invalid in [
            json!({"event_id":"a","start_ms":0,"end_ms":5001}),
            json!({"event_id":"a","start_ms":0,"end_ms":0}),
            json!({"event_id":"a","start_sec":0,"end_sec":4}),
            json!({"event_id":"a","start_ms":1,"end_ms":2,"start_sec":1}),
        ] {
            let mut p = plan.clone();
            p["tasks"][0]["camera_shots"][1]["physical_events"] = json!([invalid]);
            assert!(project(&doc, p).is_err());
        }
        let mut p = plan.clone();
        for i in 0..2 {
            p["tasks"][0]["camera_shots"][i]["physical_events"] =
                json!([{"event_id":"one","start_ms":100,"end_ms":700}]);
        }
        assert!(project(&doc, p).unwrap_err().contains("重复"));
        let mut p = plan;
        p["tasks"][0]["physical_events"] = json!([{"event_id":"a","start_sec":5.4,"end_sec":6.3,"camera_cut_policy":"allow_match_cut"}]);
        let (ep, _) = project(&doc, p).unwrap();
        let t = &ep["video_15s_blocks"][0];
        let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
        assert!(super::super::grouping::alternatives(t, spec)
            .iter()
            .all(|s| !s.starts_with("C1后")));
    }

    #[test]
    fn watch_only_ambiguous_task_boundaries_without_forcing_a_split() {
        let mut a = json!({"block_index":1,"transition":"硬切接下一组"});
        let mut b =
            json!({"block_index":2,"relay_from_block_index":1,"continuity_mode":"continue_tail"});
        assert!(relay_note(&a, &b).is_some());
        let mut notes = vec![];
        review(
            &json!({"director_version":super::super::VERSION,"director_target_sec":5,"video_15s_blocks":[a,b,{"camera_shots":[{"duration_ms":5500}]}]}),
            &mut notes,
        );
        assert_eq!(notes.len(), 2);
        for transition in [
            "硬切入场",
            "开场硬切",
            "避免硬切",
            "切回同侧，保持原姿",
            "no hard cut",
            "同一轴线缓退",
        ] {
            a["transition"] = json!(transition);
            assert!(relay_note(&a, &b).is_none());
        }
        a["transition"] = json!("硬切入场，结尾硬切到反打");
        assert!(relay_note(&a, &b).is_some());
        a["transition"] = json!("hard cut");
        b["continuity_mode"] = json!("independent");
        assert!(relay_note(&a, &b).is_none());
    }
}
