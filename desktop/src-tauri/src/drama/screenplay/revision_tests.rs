//! 创作和生产门禁分开测试，不使用付费接口、外部模型或真实媒体。
use super::*;

#[test]
fn exact_then_unambiguous_typography_only() {
    let (s, span) = review::locate("😀他说\"开门\"。", "他说“开门”。").unwrap();
    assert_eq!(s, "他说\"开门\"。");
    assert_eq!(span, json!([2, 9]));
    assert!(review::locate("\"开门\"和\"开门\"", "“开门”").is_none());
    assert!(review::locate("甲开门", "乙开门").is_none());
    assert!(review::locate("甲甲甲", "甲甲").unwrap().1.is_null());
    assert_eq!(
        review::locate("“钥匙”和\"钥匙\"", "\"钥匙\"").unwrap().1,
        json!([5, 9])
    );
}

#[test]
fn breathing_windows_and_handoffs_are_advice_only() {
    let v = json!({"speaker":"甲","line_id":1,"text":"听我说。"});
    let mut s = json!({"duration_ms":1600,"voices":[v],"shows":[1]});
    let mut notes = vec![];
    let check = |s: &Value, notes: &mut Vec<String>| performance::review(s, &[], 1, notes);
    check(&s, &mut notes).unwrap();
    assert!(notes[0].contains("估读后余"));
    notes.clear();
    s["silent_ms"] = json!(800);
    check(&s, &mut notes).unwrap();
    assert!(notes[0].contains("对白紧"));
    notes.clear();
    performance::review(
        &s,
        &[json!({"line_id":1,"vocal_bracket":"抢白"})],
        1,
        &mut notes,
    )
    .unwrap();
    assert!(notes.is_empty());
    s["silent_ms"] = json!(1800);
    assert!(check(&s, &mut notes).is_err());
    s["silent_ms"] = json!(0);
    s["voices"][0]["reveal"] = json!({"start_ms":100,"end_ms":400,"enter_ms":900});
    check(&s, &mut notes).unwrap();
    assert!(notes.iter().any(|s| s.contains("先声窗口")));
    notes.clear();
    check(&json!({"duration_ms":5000,"silent_ms":5000}), &mut notes).unwrap();
    assert!(notes.is_empty());
}

#[test]
fn ruling_must_match_source_beat_and_staged_evidence() {
    let b = json!({"beat_id":1,"source":"她收回手。","action":"她收回手。","source_conflict":"设定为伸手","evidence":"收回手"});
    let mut ep = json!({"director_version":VERSION,"screenplay":{"beats":[b]},
        "video_15s_blocks":[{"beat_ids":[1],"camera_shots":[{"shows":[1]}]}]});
    let mut res = json!({"source_decisions":[{"beat_id":1,"basis":"explicit_source","source":"她收回手。","evidence":"收回手","reason":"原文明确收手"}]});
    for chapter in ["她收回手。她收回手。", "她伸出手。"] {
        review::record(&mut ep, &res, chapter).unwrap();
        assert!(!review::resolved(&ep, &b));
    }
    review::record(&mut ep, &res, "她收回手。").unwrap();
    assert!(review::resolved(&ep, &b));
    ep["video_15s_blocks"][0]["narrative_time"] = json!("flashback");
    review::record(&mut ep, &res, "她收回手。").unwrap();
    assert!(!review::resolved(&ep, &b));
    ep["video_15s_blocks"][0]["narrative_time"] = json!("sequential");
    res["source_decisions"][0]["evidence"] = json!("伸手");
    review::record(&mut ep, &res, "她收回手。").unwrap();
    assert!(!review::resolved(&ep, &b));
}

#[test]
fn separate_notes_missing_anchors_and_story_contradictions() {
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[{}]});
    let mut res = json!({"advisories":[{"block_index":1,"reason":"无名茶杯不用卡"}]});
    review::record(&mut ep, &res, "").unwrap();
    assert!(scenes::gaps(&ep).is_empty());
    res["production_gaps"] = json!([{"block_index":1,"reason":"需要复现同一印章"}]);
    review::record(&mut ep, &res, "").unwrap();
    assert_eq!(scenes::gaps(&ep).len(), 1);
    assert!(guard_revisions(&ep, &res, &[]).is_ok());
    res["director_conflicts"] = json!(["没有人能看到这一幕"]);
    assert!(guard_revisions(&ep, &res, &[]).is_err());
    res["production_gaps"][0]["block_index"] = json!(2);
    assert!(review::record(&mut ep, &res, "").is_err());
}

#[test]
fn invented_clock_on_paper_is_not_a_cut_or_a_camera_setting() {
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[{"prompt":"summary: 01:10\ndetailed_description: 9:16 At 00:04.800, the camera cuts to 『出发 10:00』 and 『抵达 11:00』.\noverall_soundscape: 00:30"}]});
    review::check_clocks(&mut ep, "出发10：00，一小时后抵达。");
    assert_eq!(ep["clock_review"].as_array().unwrap().len(), 1);
    assert!(ep["clock_review"][0].as_str().unwrap().contains("11:00"));
    review::check_clocks(&mut ep, "出发10:00，抵达11:00。");
    assert_eq!(ep["clock_review"], json!([]));
}

#[test]
fn per_task_scene_scope_preserves_legacy_and_rejects_batch_leaks() {
    let all = vec![
        "@drama{scene-001:院子}".into(),
        "@drama{scene-001__state-01:废墟}".into(),
        "@drama{prop-001:水壶}".into(),
    ];
    assert_eq!(scenes::tokens(&all, &[json!({})]), all.join(", "));
    let t = json!({"entry_scene_ids":["scene-001"],"referenced_assets":[all[1]]});
    let allowed = scenes::tokens(&all, std::slice::from_ref(&t));
    assert!(allowed.contains("院子") && allowed.contains("水壶") && !allowed.contains("废墟"));
    assert_eq!(
        scenes::gaps(&json!({"director_version":VERSION,"video_15s_blocks":[t]})).len(),
        1
    );
}

#[test]
fn newly_available_scene_changes_the_input_key_but_unrelated_files_do_not() {
    let dir = std::env::temp_dir().join(format!(
        "nw-scene-cache-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let refs = dir.join("reference_images");
    std::fs::create_dir_all(&refs).unwrap();
    let styled = json!({"scene_sheets":[{"asset_id":"scene-005","name":"巷口"}]});
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        ..Default::default()
    };
    let key = || input_key(&cfg, "", &[], &[&styled], &dir, &dir);
    let a = key();
    assert_ne!(a, input_key(&cfg, "顾青微笑", &[], &[&styled], &dir, &dir));
    std::fs::write(refs.join("notes.txt"), "test").unwrap();
    assert_eq!(a, key());
    // 空文件测试锁图目录的存在性。没有读写媒体内容。
    std::fs::File::create(refs.join("scene-005.png")).unwrap();
    assert_ne!(a, key());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_acting_change_requires_explicit_recompile() {
    let mut ep = json!({"episode_num":1, "video_15s_blocks":[{}]});
    let old = std::slice::from_ref(&ep);
    assert!(reuse(old, 1, "", false).unwrap().is_some());
    assert!(reuse(old, 1, "performance", false).is_err());
    stamp(&mut ep, "performance".into());
    let booked = std::slice::from_ref(&ep);
    assert!(reuse(booked, 1, "performance", false).unwrap().is_some());
    assert!(reuse(booked, 1, "another", false).is_err());
    assert!(reuse(booked, 1, "", false).is_err());
}

#[test]
fn global_suggestions_do_not_assign_shots_or_hide_blockers() {
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[{},{}]});
    let original = ep["video_15s_blocks"].clone();
    let res = json!({"advisories":["任务2的光色可以更冷",{"reason":"保持留白"},
        {"block_index":2,"reason":"让她说完"}],
        "production_gaps":[{"block_index":1,"reason":"证物缺图"}]});
    review::record(&mut ep, &res, "").unwrap();
    let gaps = scenes::gaps(&ep);
    assert_eq!(gaps.len(), 1);
    let warnings = review::warnings(&ep, &gaps);
    assert_eq!(
        warnings,
        [
            "制作缺口 S1 证物缺图",
            "创作建议（全片） 任务2的光色可以更冷",
            "创作建议（全片） 保持留白",
            "创作建议 S2 让她说完"
        ]
    );
    assert_eq!(ep["video_15s_blocks"], original);
    for bad in [
        json!({"production_gaps":["缺图"]}),
        json!({"production_gaps":[{"reason":"未定位"}]}),
        json!({"director_conflicts":[{}]}),
        json!({"advisories":[" "]}),
        json!({"advisories":[{"block_index":3,"reason":"越界"}]}),
    ] {
        let snapshot = ep.clone();
        assert!(review::record(&mut ep, &bad, "").is_err());
        assert_eq!(snapshot, ep);
    }
    review::record(&mut ep, &json!({"advisories":"留住沉默"}), "").unwrap();
    assert_eq!(review::warnings(&ep, &[]), ["创作建议（全片） 留住沉默"]);
    assert!(scenes::gaps(&ep).is_empty());
}
