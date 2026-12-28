//! 导演返回边界只恢复完整任务表的外层结构。拍号、时长、表演和接力仍由投影与终审校验。
use super::required;
use serde_json::{json, Value};

fn standalone(t: &Value) -> bool {
    [
        "tasks",
        "beats",
        "lighting_color_bible",
        "bgm_cue_sheet",
        "characters",
        "episode_outline",
    ]
    .iter()
    .all(|k| t.get(k).is_none())
        && ["camera", "lighting", "continuity_mode", "beat_goal"]
            .iter()
            .all(|k| required(t, k).is_ok())
        && t["camera_shots"].as_array().is_some_and(|shots| {
            !shots.is_empty()
                && shots.iter().all(|s| {
                    required(s, "frame").is_ok()
                        && required(s, "purpose").is_ok()
                        && s["visible"].is_array()
                        && s["duration_ms"].as_u64().is_some_and(|ms| ms > 0)
                        && s["beat_ids"].as_array().is_some_and(|ids| {
                            !ids.is_empty()
                                && ids.iter().all(|id| id.as_u64().is_some_and(|n| n > 0))
                        })
                })
        })
}

/// 兼容协议层拆开的单任务。逐组光色原样经 staging::with_openings 传递，不把某组布光外推到全片。
pub(super) fn prepare(plan: &mut Value) -> Result<(), String> {
    if let Some(obj) = plan.as_object_mut() {
        obj.remove("music_source_task");
    }
    lift_music(plan)?;
    crate::drama::output_rows::envelope(
        plan,
        "tasks",
        standalone,
        "导演缺完整任务表，不能用节拍、混合数组或零散镜头代替",
    )?;
    if let Some(bible) = plan.get("lighting_color_bible") {
        return required(bible, "one_line_style_anchor").map(|_| ());
    }
    if !plan["tasks"].as_array().unwrap().iter().all(standalone) {
        return Err("导演缺全片光色，且任务表或逐组布光不完整".into());
    }
    plan["lighting_color_bible"] = json!({
        "one_line_style_anchor":"逐组遵循各自 lighting，连续场景保持光源和色温衔接，保留指定的光色变化。",
        "anchor_source":"task_lighting"
    });
    Ok(())
}

// 只校正唯一、完整的末项全片表。范围和时间仍由 timeline::align 核对。
fn lift_music(plan: &mut Value) -> Result<(), String> {
    let tasks = if plan.is_array() {
        plan.as_array()
    } else {
        plan["tasks"].as_array()
    };
    let Some(tasks) = tasks else { return Ok(()) };
    let mut nested = tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.get("bgm_cue_sheet").is_some());
    let Some((i, task)) = nested.next() else {
        return Ok(());
    };
    let music = &task["bgm_cue_sheet"];
    if nested.next().is_some()
        || i + 1 != tasks.len()
        || plan.get("bgm_cue_sheet").is_some()
        || !music["cues"]
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(|c| required(c, "block_id").is_ok()))
    {
        return Err("配乐表须唯一且在任务列表外，不能合并多份或丢弃残缺的任务配乐".into());
    }
    let music = music.clone();
    if plan.is_array() {
        let rows = plan.take();
        *plan = json!({"tasks":rows});
    }
    plan["tasks"][i]
        .as_object_mut()
        .unwrap()
        .remove("bgm_cue_sheet");
    plan["bgm_cue_sheet"] = music;
    plan["music_source_task"] = json!(i + 1);
    Ok(())
}

#[test]
fn restore_only_complete_local_plans() {
    let task = json!({"camera":"推近","lighting":"晨光","continuity_mode":"independent","beat_goal":"找到钥匙",
        "camera_shots":[{"frame":"钥匙落地","purpose":"揭示","duration_ms":2200,"visible":[],"beat_ids":[1]}]});
    let mut second = task.clone();
    second["lighting"] = json!("烛光");
    let mut list = json!([task, second]);
    let original = list.clone();
    prepare(&mut list).unwrap();
    assert_eq!(list["tasks"], original);
    assert_eq!(
        list["lighting_color_bible"]["anchor_source"],
        "task_lighting"
    );
    let mut single = task.clone();
    prepare(&mut single).unwrap();
    assert_eq!(single["tasks"], json!([task]));
    let mut canonical = json!({"tasks":[task],"lighting_color_bible":{"one_line_style_anchor":"黑白"},"extra":"作品"});
    let saved = canonical.clone();
    prepare(&mut canonical).unwrap();
    assert_eq!(saved, canonical);
    for mut bad in [
        json!([]),
        json!([task,{"scene":"晨"}]),
        json!({"tasks":[task],"lighting_color_bible":null}),
        json!({"tasks":[]}),
        json!([{"camera_shots":[]}]),
    ] {
        assert!(prepare(&mut bad).is_err());
    }
    for key in ["lighting", "camera_shots"] {
        let mut broken = task.clone();
        broken[key] = Value::Null;
        assert!(prepare(&mut broken).is_err());
    }
}

#[test]
fn recover_a_single_complete_terminal_cue_sheet_only() {
    let task = json!({"lighting":"穿窗光","camera":"留在门外","beat_goal":"待客","continuity_mode":"independent",
        "camera_shots":[{"beat_ids":[1],"duration_ms":4500,"frame":"打开门","purpose":"见客","visible":[]}]});
    let music = json!({"cues":[{"block_id":"T01","action":"渐弱"}]});
    let mut last = task.clone();
    last["bgm_cue_sheet"] = music.clone();
    for mut plan in [json!([task, last]), json!({"tasks":[task,last]})] {
        prepare(&mut plan).unwrap();
        assert_eq!(plan["music_source_task"], 2);
        assert_eq!(plan["bgm_cue_sheet"], music);
        assert_eq!(plan["tasks"][1], task);
    }
    for mut bad in [
        json!([last, task]),
        json!([last, last]),
        json!({"tasks":[last],"bgm_cue_sheet":music}),
        json!([{"bgm_cue_sheet":{"cues":[{}]}}]),
    ] {
        assert!(prepare(&mut bad).is_err());
    }
}
