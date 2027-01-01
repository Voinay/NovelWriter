//! 反馈修订只能改变明确允许的局部，同一批次全通过才可采用。
use super::*;

#[test]
fn repair_is_scoped_to_v2_and_can_be_disabled() {
    let mut cfg = ScriptCompileConfig::default();
    let budget = |c: &ScriptCompileConfig| Budget::new(c, PathBuf::new(), "key");
    assert!(!budget(&cfg).enabled());
    cfg.screenplay_first = true;
    assert!(!budget(&cfg).enabled());
    cfg.screenplay_v2 = true;
    assert_eq!(budget(&cfg).limit, 2);
    cfg.disable_auto_repair = true;
    assert!(!budget(&cfg).enabled());
    assert_eq!(json!(cfg)["disableAutoRepair"], true);
}

#[test]
fn reject_out_of_scope_or_duplicate_patch_atomically() {
    let doc = json!({"beats":[{"source":"前句","action":"保留动作"}]});
    let fault = Fault {
        allowed: BTreeSet::from(["/beats/0/source".into()]),
        ..Default::default()
    };
    let edit = json!({"path":"/beats/0/source","value":"后句"});
    for answer in [
        json!({"edits":[edit,edit]}),
        json!({"edits":[edit,{"path":"/beats/0/action","value":"偷改"}]}),
        json!({"edits":[edit],"blocks":[]}),
        json!({"edits":[{"path":"/beats/0/source","value":[] }]}),
        json!({"edits":[{"path":"/beats/0/source","value":"前句"}]}),
        json!({"edits":[{"path":"/beats/0/source","value":" " }]}),
        json!({"edits":[]}),
    ] {
        assert!(merge(&doc, answer, &fault).is_err());
    }
    let next = merge(&doc, json!({"edits":[edit]}), &fault).unwrap();
    assert_eq!(doc["beats"][0]["source"], "前句");
    assert_eq!(next["beats"][0]["source"], "后句");
    assert_eq!(next["beats"][0]["action"], "保留动作");
}

#[test]
fn bad_quote_limits_scope_and_rechecks_source() {
    let text = "她关了窗，转身离开。";
    let beat = json!({"scene":"屋里","action":"关窗","source":"她关了窗。","audience":"不留风","lines":[]});
    let mut doc = json!({"beats":[beat,beat]});
    doc["beats"][1]["source"] = json!("转身离开。");
    let fault = writer(&doc, text, 18, &ScriptCompileConfig::default()).unwrap();
    assert_eq!(fault.allowed, BTreeSet::from(["/beats/0/source".into()]));
    for (s, valid) in [("虚构。", false), ("她关了窗，", true)] {
        let next = merge(
            &doc,
            json!({"edits":[{"path":"/beats/0/source","value":s}]}),
            &fault,
        )
        .unwrap();
        assert_eq!(writer(&next, text, 18, &ScriptCompileConfig::default()).is_none(), valid);
    }
}

#[test]
fn translation_tag_repair_cannot_touch_sibling_or_override_final_guard() {
    let mut doc = json!({"blocks":[{"block_index":1,"shots":[
        {"shot":1,"segments":["A quiet room."]},{"shot":2,"segments":["[Shot 2] a face."]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut doc).is_err());
    assert!(translation_input(&mut doc).is_ok());
    let issue = translator(&doc, &[], &[], &[], &[]).unwrap();
    assert_eq!(
        issue.allowed,
        BTreeSet::from(["/blocks/0/shots/1/segments".into()])
    );
    let mut corrected = merge(
        &doc,
        json!({"edits":[{"path":"/blocks/0/shots/1/segments","value":["a face."]}]}),
        &issue,
    )
    .unwrap();
    assert!(v2_guard::validate_v2_batch_response(&mut corrected).is_ok());
    assert!(translator(&corrected, &[], &[], &[], &[]).is_some());
    assert!(translation_input(&mut json!({"blocks":[]})).is_err());
}

#[test]
fn quote_restore_requires_unique_boundary_and_keeps_every_other_field() {
    let doc = json!({"beats":[{"source":"沿着海岸走。","action":"保留"}]});
    let fault = Fault {
        allowed: BTreeSet::from(["/beats/0/source".into()]),
        ..Default::default()
    };
    let valid = focused::restore(&doc, &fault, "沿着海岸走，天快黑了。").unwrap();
    assert_eq!(
        valid["beats"][0],
        json!({"source":"沿着海岸走","action":"保留"})
    );
    for text in [
        "沿着海岸走，沿着海岸走。",
        "沿着海岸走近码头。",
        "沿着海岸走？",
        "海边",
    ] {
        assert!(focused::restore(&doc, &fault, text).is_none());
    }
}

#[test]
fn locked_cut_and_voice_cannot_repair_a_different_shot_or_semantic_change() {
    let task = json!({"block_index":2,"prompt":"subject_definitions: person\nsummary: act",
        "camera_shots":[{"start_ms":0,"frame":"风起"},{"start_ms":1250,"duration_ms":1250,"frame":"她推门","voices":[{"speaker_no":3,"mode":"sync","slot":"[[V4]]","text":"别走"}]}]});
    let path = "/blocks/0/shot_edits/0/body";
    let mut f = Fault {
        allowed: BTreeSet::from([path.into()]),
        reason: "任务 2 镜 2：局部正文含额外控制字段或为空".into(),
        ..Default::default()
    };
    f.locks.insert(
        path.into(),
        focused::lock(&task, &json!({"shot":2})).unwrap(),
    );
    let input =
        |body: &str| json!({"blocks":[{"block_index":2,"shot_edits":[{"shot":2,"body":body}]}]});
    let value =
        input("At 00:01.250 the camera cuts to a door. (S3) speaking with synced lips: [[V4]]");
    let next = focused::restore(&value, &f, "").unwrap();
    assert_eq!(next.pointer(path).unwrap(), "a door. [[V4]]");
    for wrong in [
        "At 00:01.251 the camera cuts to a door.",
        "a door. At 00:01.250 the camera cuts to street.",
        "(S1) speaking with synced lips: [[V4]]",
        "(S3) off screen: [[V4]]",
        "(S3) speaking with synced lips: [[V1]]",
        "(S3) speaking with synced lips: [[V4]] [[V4]]",
    ] {
        assert!(focused::restore(&input(wrong), &f, "").is_none());
    }
    let full = "无关的其他镜头".repeat(200);
    let (_, first) = focused::request(&value, &f, "原文", "规则", &full, "", 1);
    assert!(!first.contains("无关的其他镜头") && first.contains(path) && first.contains("她推门"));
    let (_, second) = focused::request(&value, &f, "原文", "规则", &full, "错误类型", 2);
    assert!(second.contains("错误类型") && second.contains(&full));
    f.reason = "任务 2 镜 2：绑定丢失".into();
    assert!(focused::request(&value, &f, "原文", "规则", &full, "", 1)
        .1
        .contains(&full));
}

#[test]
fn scoped_quote_request_keeps_source_and_original_path_without_full_episode() {
    let doc = json!({"beats":[{"source":"上文"},{"source":"错引","action":"放下"},{"source":"后文"},{"source":"无关"}]});
    let issue = Fault {
        allowed: BTreeSet::from(["/beats/1/source".into()]),
        ..Default::default()
    };
    let (sys, data) = focused::request(
        &doc,
        &issue,
        "原文逐字保留",
        "系统",
        &"大纲".repeat(300),
        "",
        1,
    );
    assert_ne!(sys, INSTRUCTION);
    for s in [
        "原文逐字保留",
        "/beats/1/source",
        "错引",
        "放下",
        "上文",
        "后文",
    ] {
        assert!(data.contains(s));
    }
    assert!(!data.contains("无关"));
}
