//! 无模型离线复验。校验器只授予局部修订权，问题消失须由编译器复算确认。
use super::*;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;

fn answer(path: &str, value: Value) -> Value {
    json!({"edits":[{"path":path,"value":value}]})
}

#[test]
fn writer_collects_violations_without_losing_dialogue() {
    let speaker = json!({"speaker":"录音员","voice_source_type":"named_offscreen","line":"请开始。","receiver":"女孩"});
    let voice = json!({"speaker":"旁白","voice_source_type":"named_announcer","line":"下雪了。","receiver":"观众"});
    let beat = json!({"scene":"室外","source":"雪落下。","action":"女孩仰头","audience":"风停了","lines":[voice,speaker],"evidence_source":[{"kind":"line","line_index":1}]});
    let doc = json!({"beats":[beat,beat]});
    let cfg = ScriptCompileConfig::default();
    let issue = writer(&doc, "雪落下。", 22, &cfg).unwrap();
    assert!(issue.allowed.contains("/beats/1/lines"));
    assert!(!issue.allowed.contains("/beats/0/source"));
    let mut edits = vec![];
    for i in 0..2 {
        for (field, value) in [
            ("lines", json!([speaker])),
            ("action", json!("雪落在女孩摊开的掌心。")),
            ("evidence_source", json!({"kind":"action"})),
        ] {
            edits.push(json!({"path":format!("/beats/{i}/{field}"),"value":value}));
        }
    }
    let next = merge(&doc, json!({"edits":edits}), &issue).unwrap();
    assert!(writer(&next, "雪落下。", 22, &cfg).is_none());
    edits[0]["value"] = json!([]);
    assert!(merge(&doc, json!({"edits":edits}), &issue).is_err());
    let silent = ScriptCompileConfig {
        adaptation_goal: Some(crate::novel::adaptation_goal::AdaptationGoal::Silent),
        ..cfg
    };
    assert!(writer(&next, "雪落下。", 22, &silent).unwrap().silent);
}

#[test]
fn exact_local_repair_precedes_feedback_even_on_mixed_error() {
    let doc =
        json!({"beats":[{"source":"她回头。","action":"她回头","lines":[{"speaker":"旁白"}]}]});
    let fault = writer(
        &doc,
        "她回头，雪落下。",
        18,
        &ScriptCompileConfig::default(),
    )
    .unwrap();
    let local = focused::restore(&doc, &fault, "她回头，雪落下。").unwrap();
    assert_eq!(local["beats"][0]["source"], "她回头");
    assert_eq!(local["beats"][0]["lines"], doc["beats"][0]["lines"]);
    assert!(writer(
        &local,
        "她回头，雪落下。",
        18,
        &ScriptCompileConfig::default()
    )
    .is_some());
}

#[test]
fn director_missing_arrays_are_limited_to_the_named_shots() {
    let plan = json!({"tasks":[{"camera_shots":[{"beat_ids":[1],"duration_ms":2300},{"beat_ids":[2],"duration_ms":3400}]}]});
    for (reason, path) in [
        (
            "关键节拍 2 未指定证据落在哪个摄影镜头，请核对 shows",
            "/tasks/0/camera_shots/1/shows",
        ),
        ("节拍 1 T01.C1 漏挂对白 1", "/tasks/0/camera_shots/0/voices"),
    ] {
        let mut fault = Fault::default();
        intake::direction(&mut fault, &plan, reason);
        assert_eq!(fault.allowed, BTreeSet::from([path.into()]));
        assert!(merge(&plan, answer(path, json!("bad")), &fault).is_err());
        let next = merge(&plan, answer(path, json!([2])), &fault).unwrap();
        assert_eq!(next.pointer(path), Some(&json!([2])));
    }
    let mut fault = Fault::default();
    intake::direction(&mut fault, &plan, "拍前对时 · 导演成片计划超过上限");
    assert_eq!(fault.allowed.len(), 2);
    assert!(fault.allowed.iter().all(|p| p.ends_with("/duration_ms")));
}

#[test]
fn translator_feedback_repairs_only_existing_shot_and_metadata() {
    let mut doc = json!({"blocks":[{"block_index":1,"shots":[{"shot":1}],"retention_notes":{"a/b":"[Shot 1]"}}]});
    translation_input(&mut doc).unwrap();
    let issue = translator(&doc, &[], &[], &[], &[]).unwrap();
    assert!(issue.allowed.contains("/blocks/0/retention_notes/a~1b"));
    assert!(issue.allowed.contains("/blocks/0/shots/0/segments"));
    assert!(!issue.allowed.contains("/blocks/0/block_index"));
    let mut next = merge(
        &doc,
        json!({"edits":[
            {"path":"/blocks/0/shots/0/segments","value":["Snow."]},
            {"path":"/blocks/0/retention_notes/a~1b","value":"Snow."}
        ]}),
        &issue,
    )
    .unwrap();
    v2_guard::validate_v2_batch_response(&mut next).unwrap();
}

#[test]
fn stale_arithmetic_requires_independent_proof_preserving_other_objections() {
    let old = json!({"block_index":1,"reason":"总时长 12.6 秒超出上限"});
    let actual = json!({"block_index":2,"reason":"抢先揭示身份，人物反应缺失"});
    let doc = json!({"blocks":[],"director_conflicts":[old,actual]});
    let mut ep = json!({"duration_ceiling":true,"director_target_sec":12,"timing_adjustment":{"before_ms":12600},
        "video_15s_blocks":[{"duration_sec":5},{"duration_sec":7}]});
    let spec = resolve_video_model_spec("minimax_h3");
    let fault = verdict::inspect(&doc, &mut ep, spec).unwrap();
    assert_eq!(fault.allowed, BTreeSet::from(["/clock_check/0".into()]));
    let proof = json!({"reason":"5+7=12","task_ms":[5000,7000],"planned_ms":12000,"only_calculation_error":true});
    let fix = |v| merge(&doc, answer("/clock_check/0", v), &fault);
    for key in ["planned_ms", "task_ms", "only_calculation_error", "reason"] {
        let mut wrong = proof.clone();
        wrong[key] = Value::Null;
        assert!(fix(wrong).is_err());
    }
    let next = fix(proof).unwrap();
    assert_eq!(next["director_conflicts"], json!([actual]));
    assert_eq!(next["advisories"][0]["previous_conflict"], old);
    ep["director_target_sec"] = json!(11);
    assert!(verdict::inspect(&doc, &mut ep, spec).is_none());
}

#[test]
fn post_review_binding_uses_visual_text_only() {
    let prompt="subject_definitions: <Subject 1> is @drama{prop-123:老伞}.\nsummary: wet\ndetailed_description:\n[Shot 1] A wet umbrella on wet stone. <d>Open it</d>\noverall_soundscape: wet";
    let mut ep = json!({"video_15s_blocks":[{"prompt":prompt}]});
    let doc = json!({"blocks":[]});
    let spec = resolve_video_model_spec("minimax_h3");
    let issue = verdict::inspect(&doc, &mut ep, spec).unwrap();
    let bind = |s| merge(&doc, answer("/bind/1", json!({"<Subject 1>":s})), &issue);
    for invalid in [
        "wet",
        "Open it",
        "Shot",
        "mbrella",
        "secret",
        "stone. <d>Open",
    ] {
        assert!(bind(invalid).is_err(), "{invalid}");
    }
    let patch = bind("umbrella").unwrap();
    assert_eq!(
        patch["blocks"][0]["prompt"],
        prompt.replace("umbrella", "<Subject 1> umbrella")
    );
    ep["video_15s_blocks"][0]["prompt"] = patch["blocks"][0]["prompt"].clone();
    assert!(verdict::inspect(&patch, &mut ep, spec).is_none());
    ep["video_15s_blocks"][0]["prompt"] = json!(prompt.replace("umbrella", "老伞"));
    assert!(verdict::inspect(&doc, &mut ep, spec).is_none());
}
#[test]
fn scoped_fields_can_be_missing_but_never_ambiguous() {
    let beat = json!({"scene":"山路","action":"她开灯","audience":"路上有人"});
    let doc = json!({"beats":[beat]});
    let issue = writer(&doc, "她开灯。", 18, &ScriptCompileConfig::default()).unwrap();
    let fixed = merge(&doc, answer("/beats/0/source", json!("她开灯。")), &issue).unwrap();
    assert!(writer(&fixed, "她开灯。", 18, &ScriptCompileConfig::default()).is_none());
    assert!(merge(&doc, answer("/beats/0/source", json!([])), &issue).is_err());
    let plan = json!({"tasks":[{"camera_shots":[{"beat_ids":[1],"shows":[1]},{"beat_ids":[2],"shows":[3]}]}]});
    for reason in [
        "任务 1 镜 2 shows 对象不属于本镜节拍",
        "镜 2 证据不属于本镜节拍",
    ] {
        let mut fault = Fault::default();
        intake::direction(&mut fault, &plan, reason);
        assert_eq!(
            fault.allowed,
            BTreeSet::from(["/tasks/0/camera_shots/1/shows".into()])
        );
    }
}
