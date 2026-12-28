//! 离线核对摘句、铺垫、切点、任务边界和终审补丁，测试数据与小说无关。
use super::{
    tests::{kitchen, project},
    *,
};
use crate::drama::video_prompt_adapter::resolve_video_model_spec;

#[test]
fn recover_only_unique_complete_dialogue_tail() {
    let q = "“下午不开门。”";
    let (actual, span) = review::locate("😀“早上来。下午不开门。”", q).unwrap();
    assert_eq!(actual, "下午不开门。");
    assert_eq!(span, json!([7, 13]));
    for text in [
        "“他说明天下午不开门。”",
        "“早上来。下午不开门。是吗？”",
        "下午不开门。",
        "“早上来。下午不开门。”下午不开门。",
        "“早上来。下午不关门。”",
    ] {
        assert!(review::locate(text, q).is_none(), "{text}");
    }
    assert!(review::locate("“早上来。下午不开门。”", "“下午不开门。").is_none());
}

#[test]
fn two_ends_must_be_on_screen_in_order() {
    let (mut d, mut plan) = kitchen();
    d["beats"][0]["evidence"] = json!("讲往事");
    d["beats"]
        .as_array_mut()
        .unwrap()
        .push(json!({"beat_id":2,"action":"碗边见到裂纹","setup_beat":1,"evidence":"裂纹"}));
    let shots = &mut plan["tasks"][0]["camera_shots"];
    shots[0]["shows"] = json!([1]);
    shots[2]["beat_ids"] = json!([2]);
    shots[2]["shows"] = json!([2]);
    assert!(direction::check_setups(d["beats"].as_array().unwrap()).is_ok());
    let episode = project(&d, plan.clone()).unwrap().0;
    let mut batch = json!({});
    add_context(&episode["video_15s_blocks"][0], &mut batch);
    assert_eq!(batch["beat_context"][1]["setup_evidence"], "讲往事");
    shots_order_reversed(&d, plan);
    d["beats"][1]["setup_beat"] = json!(2);
    assert!(direction::check_setups(d["beats"].as_array().unwrap()).is_err());
}
fn shots_order_reversed(doc: &Value, mut plan: Value) {
    let s = &mut plan["tasks"][0]["camera_shots"];
    s[0]["shows"] = json!([2]);
    s[0]["beat_ids"] = json!([1, 2]);
    s[2]["shows"] = json!([1]);
    s[2]["beat_ids"] = json!([1]);
    assert!(project(doc, plan).unwrap_err().contains("铺垫"));
}

#[test]
fn bridge_moves_only_when_free_and_updates_native_header() {
    let (d, mut p) = kitchen();
    let s = &mut p["tasks"][0]["camera_shots"];
    s[0]["duration_ms"] = json!(9300);
    s[1]["duration_ms"] = json!(1200);
    let (ep, bp) = project(&d, p.clone()).unwrap();
    let t = &ep["video_15s_blocks"][0];
    let at = t["camera_shots"][1]["start_ms"].as_u64().unwrap();
    assert!(at < 9300);
    assert_eq!(t["camera_cut_points"], json!([at as f64 / 1000., 10.5]));
    assert_eq!(
        t["camera_cut_points"],
        bp["block_blueprints"][0]["camera_cut_points"]
    );
    assert_eq!(t["target_duration_sec"], 12.);
    let prompt=native::expand(t,"detailed_description: [Shot 1] A [[V1]] [Shot 2] B [[V2]] [Shot 3] C\noverall_soundscape: rain.".into());
    assert!(prompt.contains(&format!("At 00:{:02}.{:03}", at / 1000, at % 1000)));
    assert!(
        grouping::alternatives(t, resolve_video_model_spec("minimax_h3"))
            .iter()
            .all(|s| !s.contains("C1后"))
    );
    let mut fixed = p.clone();
    fixed["tasks"][0]["camera_shots"][0]["silent_ms"] = json!(500);
    assert_eq!(
        project(&d, fixed).unwrap().0["video_15s_blocks"][0]["camera_cut_points"][0],
        9.3
    );
    p["tasks"][0]["physical_events"] = json!([{"event_id":"run","start_sec":8.5,"end_sec":9.3}]);
    assert_eq!(
        project(&d, p).unwrap().0["video_15s_blocks"][0]["camera_cut_points"][0],
        9.3
    );
}

#[test]
fn budget_preserves_unlocked_locations_and_protected_actions() {
    let spec = resolve_video_model_spec("minimax_h3");
    let t = json!({"missing_entry_scenes":["scene-a","scene-a__state-03","scene-b"],"camera_shots":[{"duration_ms":3400},{"duration_ms":2600,"start_ms":3400}],
 "physical_events":[{"start_sec":2.5,"end_sec":4.0,"camera_cut_policy":"allow_match_cut"}]});
    assert_eq!(crate::drama::reference_review::scene_reserve(&t, &[]), 2);
    assert!(grouping::alternatives(&t, spec).is_empty());
}

#[test]
fn relay_defaults_to_adjacent_without_overwriting_crosscut() {
    let (d, mut p) = kitchen();
    let mut extra = p["tasks"][0].clone();
    extra["camera_shots"] = json!([extra["camera_shots"][2]]);
    extra["opening_frame_mode"] = json!("relay_tail");
    extra["continuity_mode"] = json!("continue_tail");
    let tasks = p["tasks"].as_array_mut().unwrap();
    tasks.push(extra.clone());
    extra["relay_from_block_index"] = json!(1);
    tasks.push(extra);
    let mut e = project(&d, p).unwrap().0;
    e["director_version"] = json!(VERSION);
    assert_eq!(e["video_15s_blocks"][1]["relay_from_block_index"], 1);
    assert_eq!(e["video_15s_blocks"][2]["relay_from_block_index"], 1);
    assert!(native::conflicts(&mut e)
        .iter()
        .any(|s| s.contains("隔组接力")));
    e["video_15s_blocks"][2]["relay_reason"] = json!("其间只切旁观者，回到未移动的手");
    assert!(!native::conflicts(&mut e)
        .iter()
        .any(|s| s.contains("隔组接力")));
}

#[test]
fn localized_patches_preserve_relay_chain_without_passing_episode() {
    let spec = resolve_video_model_spec("minimax_h3");
    let one = json!({"director_version":VERSION,"camera_shots":[{"start_ms":0,"duration_ms":2000}],"camera_cut_points":[],"prompt":"detailed_description: [Shot 1] She opens the window.\noverall_soundscape: wind."});
    let mut two = one.clone();
    two["continuity_mode"] = json!("continue_tail");
    two["relay_from_block_index"] = json!(1);
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[one,two,one,one]});
    let mut patches:Vec<_>=(1..=4).map(|i|json!({"block_index":i,"needs_rewrite":true,"prompt":"detailed_description: [Shot 1] She opens the window slowly.\noverall_soundscape: wind."})).collect();
    patches[3]["prompt"] =
        json!("detailed_description: [Shot 1] Extra. [Shot 2] Angle.\noverall_soundscape: wind.");
    let res = json!({"director_conflicts":[{"block_index":1,"reason":"调度需重排"}]});
    review::record(&mut ep, &res, "").unwrap();
    let n = revisions::apply(&mut ep, &res, &patches, &json!({}), &json!({}), &[], spec).unwrap();
    assert_eq!(n, 1, "{}", ep["screenplay_review"]);
    assert_eq!(ep["screenplay_review"]["revisions"]["applied"], json!([3]));
    assert_eq!(
        ep["screenplay_review"]["revisions"]["deferred"],
        json!([1, 2, 4])
    );
    assert_eq!(ep["video_15s_blocks"][3], one);
    assert_eq!(native::conflicts(&mut ep).len(), 2);
}

/// 已有文字稿的分阶段回放，期望值由调用者提供，不在源码保存项目名、剧情或素材。
#[test]
#[ignore = "需 NW_REPLAY 与 NW_EXPECT，只读文字和场景文件名"]
fn replay_rehearsal() {
    let dir = std::path::PathBuf::from(std::env::var("NW_REPLAY").unwrap());
    let expected: Value = serde_json::from_str(&std::env::var("NW_EXPECT").unwrap()).unwrap();
    let read = |name: &str| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let src = std::fs::read_to_string(dir.join("chapters/ch_001.md")).unwrap();
    let mut doc = read("logs/screenplay_raw.json");
    let old = doc.clone();
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        target_episode_sec: 120,
        ..Default::default()
    };
    script(&mut doc, &src, cfg.max_line_chars as usize).unwrap();
    let beats = doc["beats"].as_array().unwrap();
    let mut restored = 0;
    for (i, b) in beats.iter().enumerate() {
        assert!(src.contains(b["source"].as_str().unwrap()));
        if old["beats"][i]["source"] != b["source"] {
            restored += 1;
            let utf: Vec<_> = src.encode_utf16().collect();
            let span = &b["source_utf16"];
            assert_eq!(
                String::from_utf16(
                    &utf[span[0].as_u64().unwrap() as usize..span[1].as_u64().unwrap() as usize]
                )
                .unwrap(),
                b["source"].as_str().unwrap()
            );
        }
    }
    println!("剧本 {} 拍，恢复引文 {restored}", beats.len());
    assert_eq!(expected["beats"], beats.len());
    assert_eq!(expected["quotes"], restored);
    if !dir.join("logs/director_raw.json").is_file() {
        assert!(expected["tasks"].is_null());
        return;
    }
    let raw = read("logs/director_raw.json");
    let (mut ep, mut bp) = projection::project(&doc, raw.clone(), &cfg, 4, 15).unwrap();
    let styled = read("drama/styled_assets.json");
    let cast = read("drama/voice_casting.json");
    scenes::select(&mut ep, &mut bp, &styled, &dir.join("drama"));
    timeline::align(&mut ep).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["screenplay"] = doc;
    let spec = resolve_video_model_spec("minimax_h3");
    let roster = crate::drama::voice_requirements::VoiceRoster::new(&styled, &cast);
    let tasks = ep["video_15s_blocks"].as_array().unwrap();
    let mut cuts = vec![];
    let mut tight = 0;
    let mut reserved = vec![];
    for (i, b) in tasks.iter().enumerate() {
        let cameras = b["camera_shots"].as_array().unwrap();
        let sum = |s: &Value| {
            s["camera_shots"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["duration_ms"].as_u64().unwrap())
                .sum::<u64>()
        };
        assert_eq!(sum(b), sum(&raw["tasks"][i]));
        assert!(sum(b) <= 15000);
        assert_eq!(
            b["camera_cut_points"],
            bp["block_blueprints"][i]["camera_cut_points"]
        );
        for v in b["bridge_adjustments"].as_array().into_iter().flatten() {
            cuts.push(json!([i + 1, v["from_ms"], v["to_ms"]]));
        }
        tight += b["direction_review"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n.as_str().unwrap().contains("对白紧"))
            .count();
        let info = crate::drama::reference_review::add_budget(b, json!({}), spec);
        if info["image_budget"]["excess"].as_u64().unwrap_or(0) > 0 {
            reserved.push(i + 1)
        }
        assert_eq!(
            b["camera_cut_points"].as_array().unwrap().len() + 1,
            cameras.len()
        );
    }
    println!(
        "任务 {}，声桥调整 {cuts:?}，对白紧 {tight}，含场景预留超限 {reserved:?}",
        tasks.len()
    );
    let err = contract::check_budget(&ep, spec, &roster)
        .err()
        .unwrap_or_default();
    println!("实际提交预算 {err}");
    assert_eq!(expected["tasks"], tasks.len());
    assert_eq!(expected["cuts"], json!(cuts));
    assert_eq!(expected["tight"], tight);
    assert_eq!(expected["reserved"], json!(reserved));
    assert_eq!(expected["budget_ok"], err.is_empty());
    let draft = "drama/ep001_audit_pending_draft.json";
    if !dir.join(draft).is_file() {
        return;
    }
    let mut previous = read(draft);
    let blocks = previous["video_15s_blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), tasks.len());
    let mut passed = 0;
    for (b, old) in tasks.iter().zip(blocks) {
        let mut block = b.clone();
        block["prompt"] = json!(native::expand(b, native::reconstruct(old)));
        native::check(&block).unwrap();
        passed += 1;
    }
    let old_issues = native::conflicts(&mut previous);
    println!(
        "原提示词按新时钟在内存展开 {passed} 组，旧稿隔组接力缺依据 {} 处",
        old_issues.iter().filter(|s| s.contains("隔组接力")).count()
    );
    assert_eq!(
        expected["relay"],
        old_issues.iter().filter(|s| s.contains("隔组接力")).count()
    );
    if dir.join("logs/critic_raw.json").is_file() {
        let res = read("logs/critic_raw.json");
        review::record(&mut previous, &res, &src).unwrap();
        let rows = crate::drama::critic_output::reviewed(&res, tasks.len()).unwrap();
        let frozen = previous["video_15s_blocks"].clone();
        assert!(revisions::apply(&mut previous, &res, rows, &styled, &cast, &[], spec).is_err());
        assert_eq!(frozen, previous["video_15s_blocks"]);
        println!(
            "旧终审全局待复核，{}",
            previous["screenplay_review"]["revisions"]
        );
    }
}
