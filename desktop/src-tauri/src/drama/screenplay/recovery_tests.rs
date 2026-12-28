//! 断点复验只使用临时文件。禁止把冲突、隐式停顿和损坏的剧本当成可继续的分镜。
use super::*;
use crate::novel::storage::{atomic_write_json, read_json_opt};

#[test]
fn resume_rejects_stale_inputs_and_preserves_newer_edits() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        ..Default::default()
    };
    let pack = d.join("drama_pack.json");
    let path = d.join("ep001_director_pending.json");
    let writer = json!({"beats":[{"action":"对望"}]});
    let plan = json!({"tasks":[{"frame":"窗外"}]});
    let save = |doc: &Value| {
        pending::Attempt::new(d, 1, "inputs", &cfg, &["context"])
            .unwrap()
            .failure(
                doc,
                Some((plan.clone(), "末镜".into())),
                AppError::llm("分组失败"),
            )
    };
    save(&writer);
    let original = read_json_opt(&path).unwrap();
    let mut req = pending::Resume {
        token: original["token"].as_str().unwrap().into(),
        accept: false,
        low: false,
    };
    let attempt = pending::Attempt::new(d, 1, "inputs", &cfg, &["context"]).unwrap();
    assert_eq!(attempt.restore(&req).unwrap(), (writer.clone(), None));
    req.accept = true;
    assert_eq!(attempt.restore(&req).unwrap(), (writer.clone(), Some(plan.clone())));
    assert!(pending::Attempt::new(d, 1, "different", &cfg, &["context"])
        .unwrap()
        .restore(&req)
        .is_err());
    assert!(pending::Attempt::new(d, 1, "inputs", &cfg, &["updated"])
        .unwrap()
        .restore(&req)
        .is_err());
    let mut damaged = original.clone();
    damaged["data"]["writer"] = json!({});
    atomic_write_json(&path, &damaged).unwrap();
    assert!(attempt.restore(&req).is_err());
    save(&json!({"beats":[{"action":"回头"}]}));
    assert!(attempt.restore(&req).is_err());
    save(&writer);
    let edit = json!({"episodes":[{"episode_num":1,"episode_script":"手改"}]});
    atomic_write_json(&pack, &edit).unwrap();
    assert!(attempt.restore(&req).is_err());
    assert_eq!(read_json_opt(&pack).unwrap(), edit);
}

#[test]
fn duration_offer_is_optional_and_never_consumes_a_protected_instant() {
    let p = json!({"tasks":[{"camera_shots":[{"duration_ms":13000},{"duration_ms":2500,"silent_ms":800,"frame":"留在杯口"}],
        "physical_events":[{"start_sec":1,"end_sec":13}]}]});
    let (candidate, _) = schedule_review::offer(&p, 15).unwrap();
    assert_eq!(p["tasks"][0]["camera_shots"][1]["duration_ms"], 2500);
    let shot = &candidate["tasks"][0]["camera_shots"][1];
    assert_eq!(shot["duration_ms"], 2000);
    assert_eq!(shot["silent_ms"], 800);
    assert_eq!(shot["approved_original_ms"], 2500);
    assert!(schedule_review::offer(&candidate, 15).is_none());
    for (k, v) in [
        ("silent_ms", Value::Null),
        ("silent_ms", json!(2100)),
        ("duration_ms", json!(3500)),
        ("physical_events", json!([{"end_ms":500}])),
        ("voices", json!([{"line_id":1}])),
    ] {
        let mut unsafe_plan = p.clone();
        unsafe_plan["tasks"][0]["camera_shots"][1][k] = v;
        assert!(schedule_review::offer(&unsafe_plan, 15).is_none(), "{k}");
    }
    let mut active = p;
    active["tasks"][0]["physical_events"][0]["end_sec"] = json!(13.1);
    assert!(schedule_review::offer(&active, 15).is_none());
}

#[test]
fn evidence_stays_with_the_explicit_adjacent_silent_beat() {
    let beats = json!([{"action":"提笔","evidence":"提笔"},{"action":"落墨","evidence":"落墨"}]);
    let t = json!({"camera_shots":[{"beat_ids":[1],"shows":[1,2]},{"beat_ids":[2],"shows":[2]}]});
    let run = |item: Value| {
        let mut tasks = vec![item];
        schedule_review::evidence(beats.as_array().unwrap(), &mut tasks);
        tasks[0]["camera_shots"][0].clone()
    };
    assert_eq!(run(t.clone())["shows"], json!([1]));
    for (k, v) in [
        ("shows", json!([])),
        ("voices", json!([{"line_id":1}])),
        ("beat_ids", json!([1, 2])),
    ] {
        let mut changed = t.clone();
        changed["camera_shots"][1][k] = v;
        assert_eq!(run(changed)["shows"], json!([1, 2]));
    }
}

#[test]
fn scoped_retention_keeps_visual_instructions_and_voice() {
    let p="subject_definitions: <Subject 1> is @drama{char-001:田}; <Subject 2> is @drama{char-002:林}.\nsummary: Look up.\nretention_analysis: Keep both silhouettes. The pendant has no separate image reference and is tracked by its rim. @drama{char-001#voice/ref:田}\ndetailed_description: [Shot 1] <Subject 1> points at <Subject 2>.\noverall_soundscape: Wind.\nnon_diegetic_music: N/A";
    let mut b = json!({"director_version":VERSION,"prompt":p});
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    reference::complete(&mut b, spec);
    let expected = p.replace(" has no separate image reference and", "");
    assert_eq!(b["prompt"], expected);
    reference::complete(&mut b, spec);
    assert_eq!(b["prompt"], expected);
}

#[test]
fn two_clocks_are_reviewed_without_discarding_protection() {
    let mut t = json!({"physical_events":[{"event_id":"movement","start_sec":1.2,"end_sec":2.1}]});
    let mut ss = vec![
        json!({"start_ms":1000,"duration_ms":2000,"physical_events":[
        {"event_id":"movement_local","start_ms":420,"end_ms":1500} ]}),
    ];
    boundaries::project_events(&mut t, &mut ss, 1).unwrap();
    assert_eq!(t["physical_events"].as_array().unwrap().len(), 2);
    assert_eq!(t["event_timing_notes"].as_array().unwrap().len(), 1);
}
