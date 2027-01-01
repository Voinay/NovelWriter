//! 不使用任何模型、音乐或生产项目。覆盖自由、上限、精确、旧参考和编导两条路径。
use super::*;
use crate::drama::episode_context::build_role_directive_bundle;
use crate::drama::episode_verifier::{assign_dynamic_clip_timings, sync_and_verify_episode_refs};
use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::novel::adaptation_goal::AdaptationGoal::*;
use crate::novel::presets::CreationProfile;

fn exact(n: u32) -> ScriptCompileConfig {
    ScriptCompileConfig {
        duration_exact: true,
        target_episode_sec: n,
        ..Default::default()
    }
}

#[test]
fn automatic_legacy_and_conflicting_inputs() {
    let cfg: ScriptCompileConfig = serde_json::from_value(json!({"targetEpisodeSec":127})).unwrap();
    assert!(cfg.timing().contains("全片参考127秒"));
    assert!(json!(cfg).get("durationExact").is_none());
    assert!(validate_config(&exact(0)).is_err());
    assert!(validate_config(&ScriptCompileConfig {
        duration_ceiling: true,
        ..exact(30)
    })
    .is_err());
    assert!(validate_config(&ScriptCompileConfig::default()).is_ok());
    let cfg: ScriptCompileConfig =
        serde_json::from_value(json!({"targetEpisodeSec":427,"durationExact":true})).unwrap();
    assert!(cfg.director_timing().contains("427000毫秒"));
}

#[test]
fn different_works_same_rules_different_stage_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for goal in [Story, Silent, Tutorial, Comparison, Ad, Diary, Tour] {
        let mut cfg = ScriptCompileConfig {
            screenplay_first: true,
            adaptation_goal: Some(goal),
            ..Default::default()
        };
        let bundle = build_role_directive_bundle(root, root, &CreationProfile::default(), &cfg);
        let key = |c: &ScriptCompileConfig| {
            stage_keys(c, "原文", "", "", "", "", "", "", &[], root, root)
        };
        let auto = key(&cfg);
        let prompt = writer_prompt::build(&cfg, &bundle, 18);
        assert!(prompt.contains("自然时长") && !prompt.contains("timing_note"));
        cfg.target_episode_sec = 117;
        cfg.duration_ceiling = true;
        let ceiling = key(&cfg);
        let prompt = writer_prompt::build(&cfg, &bundle, 18);
        assert!(prompt.contains("上限117秒") && prompt.contains("timing_note"));
        cfg.duration_ceiling = false;
        cfg.duration_exact = true;
        let precise = key(&cfg);
        assert!(writer_prompt::build(&cfg, &bundle, 18).contains("正好117秒"));
        for field in ["screenplay_key", "direction_key", "render_prompt_key"] {
            assert_ne!(auto[field], ceiling[field]);
            assert_ne!(precise[field], ceiling[field]);
        }
        cfg.target_episode_sec = 83;
        assert_ne!(key(&cfg)["screenplay_key"], precise["screenplay_key"]);
    }
}

#[test]
fn locked_speech_over_three_angles_has_one_clock() {
    let (doc, plan) = tests::kitchen();
    let (mut ep, _) = tests::project(&doc, plan).unwrap();
    let original = ep["video_15s_blocks"][0]["camera_shots"].clone();
    let cfg = exact(12);
    cfg.bind_timing(&mut ep, 15).unwrap();
    assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    assert!(boundaries::meets_duration(&ep));
    assert_eq!(boundaries::planned_ms(&ep), 12000);
    let read = performance::spoken_ms(&doc);
    assert!(runtime::rehearsal(&doc, &cfg, 4).contains(&format!("余量{}毫秒", 12000 - read)));
    for (n, reason) in [(13, "短于"), (11, "超过")] {
        exact(n).bind_timing(&mut ep, 15).unwrap();
        assert!(boundaries::deviation(&ep).unwrap().contains(reason));
        assert!(!boundaries::meets_duration(&ep));
    }
    assert_eq!(ep["video_15s_blocks"][0]["camera_shots"], original);
}

#[test]
fn review_retains_protected_padding_and_checks_both_directions() {
    let tmp = tempfile::tempdir().unwrap();
    let spec = resolve_video_model_spec("minimax_h3");
    let mut ep = json!({"episode_script":"展开纸角。","video_15s_blocks":[
        {"target_duration_sec":12.0},{"target_duration_sec":2.0}
    ]});
    exact(14).bind_timing(&mut ep, 15).unwrap();
    assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    runtime::publish(&mut ep, None);
    assert_eq!(ep["planned_cut_sec"], 14.);
    assert_eq!(ep["duration_report"]["generated_sec"], 16.);
    assert!(boundaries::meets_duration(&ep));
    let before = ep.clone();
    ep["episode_script"] = json!("展开纸角，展示压痕。");
    ep["video_15s_blocks"][1]["physical_events"] =
        json!([{"camera_cut_policy":"avoid_during_action","start_sec":0.3,"end_sec":3.6}]);
    runtime::publish(&mut ep, Some(&before));
    assert_eq!(ep["planned_cut_sec"], 16.);
    assert_eq!(ep["duration_report"]["previous_sec"], 14.);
    assert_eq!(ep["duration_report"]["retained_extra_sec"], 2.);
    assert_eq!(ep["duration_report"]["before"][0], "展开纸角。");
    assert_eq!(ep["duration_report"]["after"][0], "展开纸角，展示压痕。");
    for target in [14, 17] {
        exact(target).bind_timing(&mut ep, 15).unwrap();
        crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut ep, None);
        let report =
            sync_and_verify_episode_refs(&mut ep, tmp.path(), &json!({}), &json!({}), spec);
        assert_eq!(report["quality_gate_status"], "needs_review");
        assert!(report["preflight_notes"]
            .to_string()
            .contains("导演成片计划"));
    }
    let ceiling = ScriptCompileConfig {
        target_episode_sec: 17,
        duration_ceiling: true,
        ..Default::default()
    };
    ceiling.bind_timing(&mut ep, 15).unwrap();
    assert!(boundaries::meets_duration(&ep));
    runtime::refresh_saved(&mut ep);
    assert!(!ep["qa_warnings"].to_string().contains("导演成片计划"));
    assert_eq!(ep["quality_gate_status"], "needs_review");
}

#[test]
fn manual_revision_drops_stale_explanation_and_does_not_modify_text() {
    let mut ep = json!({"episode_script":"无声实验","script_sha256":"first","timing_note":"保留对照。","video_15s_blocks":[{"target_duration_sec":5.1}]});
    exact(5).bind_timing(&mut ep, 15).unwrap();
    runtime::publish(&mut ep, None);
    assert_eq!(ep["duration_report"]["note"], "保留对照。");
    assert!(!boundaries::meets_duration(&ep));
    ep["script_sha256"] = json!("next");
    ep["episode_script"] = json!("加一个结果对照");
    runtime::refresh_saved(&mut ep);
    assert!(ep["duration_report"]["note"].is_null());
    runtime::refresh_saved(&mut ep);
    assert_eq!(ep["duration_report"]["script_edited"], true);
    assert_eq!(ep["episode_script"], "加一个结果对照");
}

#[test]
fn only_executable_trims_advance_the_next_camera_early() {
    for (policy, ms) in [("keep_full", 4000), ("keep_head", 2200)] {
        let mut ep = json!({"video_15s_blocks":[
            {"target_duration_sec":2.2,"generation_duration_sec":4,"trim_hint":{"policy":policy},"camera_shots":[{"start_ms":0}]},
            {"target_duration_sec":6,"generation_duration_sec":6,"camera_shots":[{"start_ms":0}]}
        ]});
        timeline::align(&mut ep).unwrap();
        assert_eq!(
            ep["video_15s_blocks"][1]["camera_shots"][0]["episode_start_ms"],
            ms
        );
        assert_eq!(boundaries::planned_ms(&ep), ms + 6000);
    }
}

#[test]
fn compare_uses_shared_source_not_beat_numbers_and_drops_stale_on_edit() {
    let text = "开门。看表。收伞。";
    let mut old = json!({"screenplay":{"beats":[
        {"source":"开门。看表。","source_utf16":[0,6]}, {"source":"收伞。","source_utf16":[6,9]}]},
        "video_15s_blocks":[{"camera_shots":[
            {"frame":"门外看表","beat_ids":[1],"duration_ms":6000},
            {"frame":"收伞","beat_ids":[2],"duration_ms":2000}]}]});
    let mut now = json!({"screenplay":{"beats":[{"source":"开门。","source_utf16":[0,3]},
        {"source":"看表。","source_utf16":[3,6]},{"source":"收伞。","source_utf16":[6,9]}]},
        "video_15s_blocks":[{"camera_shots":[
            {"frame":"开门看表","beat_ids":[1,2],"duration_ms":3400},
            {"frame":"收伞","beat_ids":[3],"duration_ms":2400}]}]});
    runtime::publish_from(&mut now, Some(&old), text);
    let changes = now["duration_report"]["changes"].clone();
    assert_eq!(changes.as_array().unwrap().len(), 2);
    assert_eq!(changes[0]["ms"], json!([6000, 3400]));
    assert_eq!(changes[1]["ms"], json!([2000, 2400]));
    runtime::refresh_saved(&mut now);
    assert_eq!(now["duration_report"]["changes"], changes);
    now["video_15s_blocks"][0]["camera_shots"][0]["duration_ms"] = json!(3500);
    runtime::refresh_saved(&mut now);
    assert!(now["duration_report"]["changes"].is_null());
    old["duration_report"] = json!({"script_edited":true});
    runtime::publish_from(&mut now, Some(&old), text);
    assert!(now["duration_report"]["changes"].is_null());
}

#[test]
fn preserve_edits_and_avoid_matching_ambiguous_quotes() {
    let old = json!({"screenplay":{"beats":[{"source":"又响了","source_utf16":[0,3]}]},
        "video_15s_blocks":[{"camera_shots":[{"frame":"铃响","duration_ms":1000,"beat_ids":[1]}]}]});
    let mut newer = old.clone();
    runtime::publish_from(&mut newer, Some(&old), "又响了，又响了");
    let rows = newer["duration_report"]["changes"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["ms"], json!([1000, 0]));
    assert_eq!(rows[1]["ms"], json!([0, 1000]));
}

#[test]
fn spanning_action_is_only_a_candidate_and_requires_evidence() {
    let beat = json!({"beat_id":1,"source":"风停，旗落。","action":"旗子垂下来","evidence":"旗子垂下来","lines":[]});
    let shot =
        |frame: &str| json!({"frame":frame,"beat_ids":[1],"duration_ms":2000,"visible":["旗"]});
    let mut ep = json!({"screenplay":{"beats":[beat]},"video_15s_blocks":[
        {"continuity_mode":"independent","camera_shots":[shot("风停")]},
        {"continuity_mode":"independent","camera_shots":[shot("旗落")]}]});
    let ranges =
        viewing::ranges(&[beat.clone()], ep["video_15s_blocks"].as_array().unwrap()).unwrap();
    assert_eq!(ranges[0]["task"], 2);
    assert!(!evidence::confirmed(&ep, &beat));
    let response = json!({"beat_id":1,"supported":true,"reason":"第一镜风停，第二镜旗落。"});
    ep["screenplay_review"] = json!({"evidence_checks":evidence::checked(&ep,&[response])});
    assert!(evidence::confirmed(&ep, &beat));
    ep["video_15s_blocks"][1]["narrative_time"] = json!("flashback");
    assert!(!evidence::confirmed(&ep, &beat));
    assert!(viewing::ranges(&[beat], ep["video_15s_blocks"].as_array().unwrap()).is_err());
}

#[test]
fn narrator_card_is_excluded_without_banning_in_scene_or_offscreen_voice() {
    let cast = json!({"characters":[{"character_id":"char-narrator","name":"解说"},
        {"name":"广播员"},{"name":"叙述者"},{"name":"其他","is_narrator":true}]});
    assert_eq!(
        contract::screen_cast(&cast)["characters"],
        json!([{"name":"广播员"}])
    );
    assert_eq!(cast["characters"].as_array().unwrap().len(), 4);
    let line = |name: &str| json!({"beats":[{"lines":[{"speaker":name,"line":"请稍候。","voice_source_type":"named_announcer"}]}]});
    assert!(contract::writing(&line("旁白")).is_err());
    assert!(contract::writing(&line("广播员")).is_ok());
}

#[test]
fn beat_reference_has_to_be_an_unambiguous_earlier_id() {
    let mut good = json!({"setup_beat":["beat1",2]});
    adaptation::normalize(&mut good, "", 3).unwrap();
    assert_eq!(adaptation::setups(&good, 3).unwrap(), vec![1, 2]);
    for v in [
        json!("beat3"),
        json!("beat02"),
        json!("beat2+1"),
        json!(["beat2", 2]),
    ] {
        let mut bad = json!({"setup_beat":v});
        adaptation::normalize(&mut bad, "", 3).unwrap();
        assert!(adaptation::setups(&bad, 3).is_err());
    }
}

#[test]
fn padded_speech_is_balanced_only_before_lock_with_verified_slack() {
    let mut plan = json!({"tasks":[
        {"camera_shots":[{"frame":"话音落下","duration_ms":5300,
            "voices":[{"line_id":1}],"physical_events":[{"start_ms":10,"end_ms":1200}]}]},
        {"camera_shots":[{"frame":"留在听者","duration_ms":4700}]}
    ]});
    let ep = json!({"video_15s_blocks":[
        {"dialogue_lines":[{"line_id":1,"line":"好。"}],"target_duration_sec":6,"generation_duration_sec":6,
         "camera_shots":[{"duration_ms":6000,"final_hold_ms":700,"voices":[{"line_id":1,"text":"好。"}]}],"final_hold_ms":700},
        {"dialogue_lines":[],"camera_shots":[{"duration_ms":4700}],"target_duration_sec":4.7,
        "generation_duration_sec":5,"trim_hint":{"policy":"keep_head"}}]});
    let offer =
        |config: &ScriptCompileConfig, p: &Value| rehearse_length::candidate(config, p, &ep, 4, 15);
    let (revised, change) = offer(&exact(10), &plan).unwrap();
    assert_eq!(change["moves"][0]["ms"], 300);
    for i in 0..2 {
        assert_eq!(revised["tasks"][i]["camera_shots"][0]["duration_ms"], 5000);
    }
    assert!(offer(&ScriptCompileConfig::default(), &plan).is_none());
    assert!(offer(&exact(9), &plan).is_none());
    assert!(offer(&exact(11), &plan).is_none());
    assert!(offer(
        &ScriptCompileConfig {
            duration_ceiling: true,
            target_episode_sec: 11,
            ..Default::default()
        },
        &plan
    )
    .is_none());
    for (field, val) in [
        ("silent_ms", json!(400)),
        ("hold_unsafe", json!(true)),
        ("frame", json!("停到5.3秒")),
        (
            "voices",
            json!([{"line_id":1,"reveal":{"start_ms":0,"end_ms":500}}]),
        ),
        ("physical_events", json!([{"start_ms":0,"end_ms":4900}])),
    ] {
        let mut locked = plan.clone();
        locked["tasks"][0]["camera_shots"][0][field] = val;
        assert!(offer(&exact(10), &locked).is_none(), "{field}");
    }
    plan["tasks"][1]["physical_events"] = json!([{"start_sec":0.1,"end_sec":4.7}]);
    assert!(offer(&exact(10), &plan).is_none());
}

#[test]
fn time_gate_is_independent_of_language_and_critic_grading() {
    for tag in ["director_conflicts", "advisories"] {
        let mut ep = json!({"director_target_sec":10,"duration_ceiling":true,"video_15s_blocks":[
            {"target_duration_sec":10.1,"generation_duration_sec":11,"trim_hint":{"policy":"keep_head"}}]});
        ep["screenplay_review"] = json!({tag:["Clock OK"]});
        assert!(rehearse_length::check(&ep).is_err());
        ep["video_15s_blocks"][0]["target_duration_sec"] = json!(9.8);
        assert!(rehearse_length::check(&ep).is_ok());
        ep["duration_ceiling"] = json!(false);
        ep["duration_exact"] = json!(true);
        assert!(rehearse_length::check(&ep).is_err());
        ep["duration_exact"] = json!(false);
        assert!(rehearse_length::check(&ep).is_ok());
    }
}
