//! Offline checks for source isolation, role-specific adaptation, cache separation and silence.
use super::*;
use crate::drama::episode_context::build_role_directive_bundle;
use crate::novel::{
    adaptation_goal::AdaptationGoal::*,
    presets::{import_text, load_creation_profile, CreationProfile},
};
use std::fs;

#[test]
fn one_text_round_trips_as_one_episode_without_sample_or_instruction() {
    let root = tempfile::tempdir().unwrap();
    let profile = CreationProfile {
        adaptation_goal: Some(Tutorial),
        ..Default::default()
    };
    let text = "先压住纸角。\n第一章 折叠\n展开，检查折痕。\nChapter 2\n对齐边缘。";
    import_text(root.path(), "paper", "折纸", text, profile.clone(), true).unwrap();
    let dir = root.path().join("projects/paper");
    let body = dir.join("chapters/ch_001.md");
    assert_eq!(fs::read_to_string(&body).unwrap().trim(), text);
    assert!(!dir.join("chapters/ch_002.md").exists());
    assert_eq!(
        load_creation_profile(&dir, &Value::Null).adaptation_goal,
        Some(Tutorial)
    );
    crate::novel::workspace_descriptor::ensure_workspace_action(&dir, "compile_drama").unwrap();
    assert!(import_text(root.path(), "paper", "替换", "丢弃", profile.clone(), true).is_err());
    assert_eq!(fs::read_to_string(&body).unwrap().trim(), text);
    import_text(root.path(), "serial", "小说", text, profile, false).unwrap();
    assert!(root
        .path()
        .join("projects/serial/chapters/ch_002.md")
        .is_file());
}

#[test]
fn goal_contract_and_keys_cover_every_compile_path() {
    let ws = tempfile::tempdir().unwrap();
    let root = ws.path();
    let project = root.join("projects/work");
    fs::create_dir_all(project.join("drama")).unwrap();
    let profile = CreationProfile::default();
    assert!(json!(profile).get("adaptationGoal").is_none());
    let legacy = ScriptCompileConfig::default();
    assert!(json!(legacy).get("adaptationGoal").is_none());
    assert!(input_key(&legacy, "", &[], &[], root, &project).is_empty());
    let old = build_role_directive_bundle(root, &project, &profile, &legacy);
    assert!(old.planner.is_empty() && old.review.is_empty());
    let mut full = std::collections::HashSet::new();
    let mut stages = std::collections::HashSet::new();
    for goal in [
        Short, Story, Diary, Silent, Experiment, Tutorial, Tour, Ad, Event, Brand, Comparison,
    ] {
        let profile = CreationProfile {
            adaptation_goal: Some(goal),
            ..Default::default()
        };
        for (first, v2) in [(false, false), (true, false), (true, true)] {
            let cfg = ScriptCompileConfig {
                adaptation_goal: Some(goal),
                screenplay_first: first,
                screenplay_v2: v2,
                ..Default::default()
            };
            let bundle = build_role_directive_bundle(root, &project, &profile, &cfg);
            assert_eq!(bundle.legacy_directives, bundle.writer_directives);
            assert_eq!(bundle.planner, bundle.director_skills);
            let marker = "【改编目标·";
            let writer = writer_prompt::build(&cfg, &bundle, 18);
            for actual in [
                &writer,
                &bundle.legacy_directives,
                &bundle.director_skills,
                &bundle.planner,
                &bundle.translator_skills,
                &bundle.review,
            ] {
                assert_eq!(actual.matches(marker).count(), 1, "{goal:?}");
                assert!(!actual.contains("Sammy"));
            }
            assert!(bundle.review.contains("终审："));
            if goal == Short {
                assert!(writer.contains("这篇原稿靠什么成立"));
                assert!(bundle.director_skills.contains("不因画面暂时安静就加戏"));
                assert!(bundle.review.contains("原稿的独特体验"));
                assert!(!writer.contains("写人物要什么"));
            }
            if goal.source_led() {
                assert!(!writer.contains("写人物要什么"));
                assert!(!bundle.legacy_directives.contains("单章目标"));
            }
            let k = input_key(&cfg, "", &["同一篇原文"], &[], root, &project);
            assert_ne!(k, input_key(&cfg, "", &["另一篇原文"], &[], root, &project));
            assert!(full.insert(k));
            if first {
                let key = stage_keys(
                    &cfg,
                    "同一篇原文",
                    "",
                    "",
                    "",
                    &bundle.writer_directives,
                    &bundle.director_skills,
                    &bundle.translator_skills,
                    &[],
                    root,
                    &project,
                );
                for field in ["screenplay_key", "direction_key", "render_prompt_key"] {
                    assert!(stages.insert(key[field].clone().to_string()));
                }
            }
        }
        let cfg = ScriptCompileConfig {
            adaptation_goal: Some(Original),
            ..Default::default()
        };
        let off = build_role_directive_bundle(root, &project, &profile, &cfg);
        assert_eq!(off.writer_directives, old.writer_directives);
        assert_eq!(off.legacy_directives, old.legacy_directives);
        assert!(off.review.is_empty());
    }
}

#[test]
fn explicit_silence_checks_structured_voice_not_environment_or_story_words() {
    let cfg = ScriptCompileConfig {
        adaptation_goal: Some(Silent),
        ..Default::default()
    };
    for bad in [
        json!({"beats":[{"lines":[{"line":"快来"}]}]}),
        json!({"video_15s_blocks":[{"prompt":"detailed_description: (S1) <d>[Chinese] 快来</d>"}]}),
        json!({"video_15s_blocks":[{"dialogue_lines":[{"line":"快来"}]}]}),
        json!({"video_15s_blocks":[{"camera_shots":[{"voices":[{"mode":"offscreen","line_id":1}]}]}]}),
    ] {
        assert!(cfg.check_silence(&bad).is_err());
        assert!(ScriptCompileConfig::default().check_silence(&bad).is_ok());
    }
    cfg.check_silence(&json!({"beats":[{"action":"收音机停止说话，门口铃声响起","lines":[]}]}))
        .unwrap();
}

#[test]
fn contiguous_action_needs_auditor_and_is_bound_to_both_shots() {
    let b = json!({"beat_id":1,"source":"打开门，拿出信。","action":"开门取信","evidence":"开门取信","lines":[],
        "evidence_sources":[{"kind":"action","evidence":"开门取信"}]});
    let a = json!({"beat_ids":[1],"frame":"手推门","duration_ms":900,"visible":["访客"]});
    let z = json!({"beat_ids":[1],"frame":"取出信","duration_ms":1100,"visible":["访客"]});
    let mut ep = json!({"screenplay":{"beats":[b]},"video_15s_blocks":[{"camera_shots":[a,z]}]});
    assert!(!evidence::confirmed(&ep, &b));
    assert!(evidence::brief(&ep).contains("跨镜缺标"));
    let yes = json!({"beat_id":1,"supported":true,"reason":"第一镜门开，第二镜信到访客手中"});
    for rows in [
        vec![],
        vec![yes.clone(), yes.clone()],
        vec![json!({"beat_id":1,"supported":false,"reason":"没拍到"})],
        vec![json!({"beat_id":1,"supported":true,"reason":"  "})],
    ] {
        assert!(evidence::checked(&ep, &rows).is_empty());
    }
    ep["screenplay_review"] = json!({"evidence_checks":evidence::checked(&ep,&[yes])});
    assert!(evidence::confirmed(&ep, &b));
    for i in [0, 1] {
        let mut changed = ep.clone();
        changed["video_15s_blocks"][0]["camera_shots"][i]["frame"] = json!("空镜");
        assert!(!evidence::confirmed(&changed, &b));
    }
    for (k, v) in [
        ("shows", json!([])),
        ("beat_ids", json!([1, 2])),
        ("voices", json!([{}])),
    ] {
        let mut other = z.clone();
        other[k] = v;
        assert!(viewing::ranges(&[b.clone()], &[json!({"camera_shots":[a,other]})]).is_err());
    }
    assert!(viewing::ranges(
        &[b.clone()],
        &[json!({"camera_shots":[a]}), json!({"camera_shots":[z]})]
    )
    .is_err());
    let paid = json!({"beat_id":2,"setup_beat":1,"evidence":"读信","action":"读信"});
    let ordered = vec![b, paid];
    let mut tasks = vec![json!({"camera_shots":[
        {"beat_ids":[1,2],"shows":[2],"frame":"读信","duration_ms":1100,"start_ms":0},
        {"beat_ids":[1],"shows":[1],"frame":"取出信","duration_ms":900,"start_ms":1100}
    ]})];
    assert!(direction::review(&ordered, &mut tasks)
        .unwrap_err()
        .contains("可辨之前"));
}

#[test]
fn delivery_is_separate_from_generation_capacity_and_from_reuse() {
    use crate::drama::episode_verifier::assign_dynamic_clip_timings;
    let mut cfg = ScriptCompileConfig {
        target_episode_sec: 14,
        ..Default::default()
    };
    let mut ep = json!({"video_15s_blocks":[
        {"target_duration_sec":12.0,"generation_duration_sec":8},
        {"target_duration_sec":2.0,"generation_duration_sec":4}
    ]});
    cfg.bind_timing(&mut ep, 15).unwrap();
    assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    assert_eq!(ep["video_15s_blocks"][0]["generation_duration_sec"], 12);
    assert_eq!(boundaries::planned_ms(&ep), 14000);
    assert!(boundaries::deviation(&ep).is_none());
    let tmp = tempfile::tempdir().unwrap();
    let key = |c: &ScriptCompileConfig| input_key(c, "", &[], &[], tmp.path(), tmp.path());
    let old = key(&cfg);
    cfg.target_episode_sec = 13;
    cfg.bind_timing(&mut ep, 15).unwrap();
    assert_ne!(old, key(&cfg));
    let reference = key(&cfg);
    assert!(boundaries::deviation(&ep).unwrap().contains("参考"));
    assert!(boundaries::meets_duration(&ep));
    cfg.duration_ceiling = true;
    cfg.bind_timing(&mut ep, 15).unwrap();
    assert_ne!(reference, key(&cfg));
    assert!(!boundaries::meets_duration(&ep));
    ep["video_15s_blocks"][1]["dialogue_lines"] = json!([{"line":"等等"}]);
    assert_eq!(boundaries::planned_ms(&ep), 16000);
    ep["video_15s_blocks"][0]["target_duration_sec"] = json!(15.2);
    assert!(cfg.bind_timing(&mut ep, 15).is_err());
    cfg.target_episode_sec = 0;
    assert!(validate_config(&cfg).is_err());
}
