//! 统一工作台路由、短片只读投影、H3 提示词规范与同步权限的 Phase 1 回归测试。
use super::film_delivery::{prepare, FilmDeliveryInput, FilmOptions};
use super::film_projection_view::{build_film_projection_view, FilmProjectionInput};
use crate::drama::short_film::prod_store_board::{save_film_storyboard, SaveFilmStoryboardInput};
use crate::drama::short_film::prod_store_write::{import_film_script, ImportFilmScriptInput};
use crate::drama::short_film::prod_types::{FilmStoryboardShot, ProductionRevisionGuard};
use crate::drama::short_film::tests::init_basic;
use crate::drama::short_film::tests_p0_production::seed_storyboard_rev1;
use crate::novel::workspace_descriptor::describe_workspace;
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn make_film_project(root: &std::path::Path, slug: &str) -> (u32, u32, String, u32, String) {
    fs::create_dir_all(root.join("projects")).unwrap();
    let comm = init_basic(root, slug, None).latest_commission.unwrap();
    let comm_rev = comm.revision;
    let sc = import_film_script(
        root,
        ImportFilmScriptInput {
            slug: slug.into(),
            title: "到站请叫我".into(),
            script_text: "【场景】旧车站。小铁人卸下右踝滑轮。".into(),
            expected_commission_rev: Some(comm_rev),
            expected_active_script_rev: None,
            note: None,
        },
    )
    .unwrap()
    .active_script
    .unwrap();
    let mut s1 = FilmStoryboardShot {
        shot_id: "S01".into(),
        shot_number: 1,
        start_sec: 0.0,
        end_sec: 6.0,
        duration_sec: 6.0,
        scene_heading: "内景·旧车站·傍晚".into(),
        shot_size: "中近景".into(),
        camera_movement: "缓慢推近".into(),
        visual_action: "小铁人弯腰拧下右踝滑轮，换成短金属支脚站稳。".into(),
        dialogue: vec![],
        characters: vec!["小铁人".into()],
        locations: vec!["旧车站".into()],
        props: vec![],
        asset_refs: vec![],
        reference_intent: None,
        transition: "硬切".into(),
        subtitle_text: String::new(),
        ambient_sfx: "金属卡扣轻响".into(),
        music_cue: String::new(),
        director_note: None,
    };
    let b0 = seed_storyboard_rev1(&root.join("projects").join(slug), &comm, &sc, vec![s1.clone()]);
    s1.reference_intent = Some(serde_json::from_value(json!({
        "spaceGroup": "旧车站·傍晚",
        "visualRefs": [
            {"assetKey": "tin", "stateLabel": "有滑轮", "required": true},
            {"assetKey": "tin", "stateLabel": "无滑轮", "required": true}
        ],
        "stateTransition": "右踝从有滑轮变为无滑轮"
    })).unwrap());
    let b1 = save_film_storyboard(
        root,
        SaveFilmStoryboardInput {
            slug: slug.into(),
            title: "到站请叫我".into(),
            director_plan: "童话定格".into(),
            shots: vec![s1],
            core_assets: Some(serde_json::from_value(json!([
                {"assetKey": "tin", "name": "小铁人", "kind": "character", "stateLabel": "有滑轮", "visualSummary": "旧金属小人，右踝带滑轮。"},
                {"assetKey": "tin", "name": "小铁人", "kind": "character", "stateLabel": "无滑轮", "visualSummary": "旧金属小人，右踝滑轮已卸下。"}
            ])).unwrap()),
            guard: ProductionRevisionGuard { expected_rev: b0.storyboard_rev, expected_content_sha256: b0.content_sha256 },
            note: None,
        },
    )
    .unwrap()
    .active_storyboard
    .unwrap();
    (comm_rev, sc.script_rev, sc.content_sha256, b1.storyboard_rev, b1.content_sha256)
}

#[test]
fn workspace_routing_matrix_covers_serial_film_mixed_campaign_and_readonly() {
    let dir = tempdir().unwrap();
    // 1. 纯短片：隐藏小说与有声，默认进 setup + short_film
    let film_dir = dir.path().join("film");
    fs::create_dir_all(film_dir.join("state/short_film")).unwrap();
    fs::write(film_dir.join("state/short_film/manifest.json"), r#"{"enabled":true,"currentCommissionRev":1}"#).unwrap();
    let ws_film = describe_workspace(&film_dir, &json!({"project_mode":"ip_story","short_film_enabled":true}), &json!({}), 0);
    assert!(ws_film.routing.standalone_film);
    assert_eq!(ws_film.routing.default_source, "short_film");
    assert_eq!(ws_film.routing.default_stage, "setup");
    assert!(!ws_film.routing.can_switch_source);
    assert_eq!(ws_film.routing.visible_stages_by_source["short_film"], vec!["setup", "script", "assets", "board", "export"]);

    // 2. 传统小说：保留全部 7 台
    let novel_dir = dir.path().join("novel");
    fs::create_dir_all(&novel_dir).unwrap();
    let ws_novel = describe_workspace(&novel_dir, &json!({}), &json!({}), 2);
    assert_eq!(ws_novel.routing.entry_kind, "serial_novel");
    assert_eq!(ws_novel.routing.default_stage, "novel");
    assert_eq!(ws_novel.routing.visible_stages_by_source["chapters"].len(), 7);

    // 3. 混合 IP（章节 + 短片）：允许切换来源
    let ws_mixed = describe_workspace(&film_dir, &json!({"project_mode":"ip_story","short_film_enabled":true}), &json!({}), 1);
    assert!(ws_mixed.routing.can_switch_source);
    assert_eq!(ws_mixed.routing.available_sources, vec!["chapters", "short_film"]);

    // 4. 商业活动（含短片）：默认进 campaign + setup，可切到 short_film
    let ws_camp = describe_workspace(&film_dir, &json!({"project_mode":"commercial_campaign"}), &json!({}), 0);
    assert_eq!(ws_camp.routing.default_source, "campaign");
    assert_eq!(ws_camp.routing.default_stage, "setup");
    assert!(ws_camp.routing.can_switch_source);
    assert!(!ws_camp.routing.visible_stages_by_source["campaign"].contains(&"novel".to_string()));

    // 5. 元数据冲突：只读
    let ws_conflict = describe_workspace(&novel_dir, &json!({"project_mode":"ip_story"}), &json!({"project_mode":"serial_novel"}), 0);
    assert_eq!(ws_conflict.routing.entry_kind, "readonly");
}

#[test]
fn film_projection_view_is_readonly_and_h3_prompts_bind_subjects_style_and_states() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    let (comm_rev, sc_rev, sc_sha, sb_rev, sb_sha) = make_film_project(root, "tinman_proj");
    let proj_dir = root.join("projects/tinman_proj");
    fs::create_dir_all(proj_dir.join("drama")).unwrap();
    fs::write(
        proj_dir.join("drama/styled_assets.json"),
        json!({"visual_style_anchor": "温暖童话微缩定格动画", "character_sheets": [], "scene_sheets": [], "prop_sheets": []}).to_string(),
    ).unwrap();

    // 调用只读投影（关闭 assets 仍应继承项目真实画风，且不带入资产卡）
    let view_no_assets = build_film_projection_view(root, &FilmProjectionInput {
        slug: "tinman_proj".into(),
        dialect: Some("minimax_h3".into()),
        aspect: Some("16:9".into()),
        assets: Some(false),
        ..Default::default()
    }).unwrap();
    assert_eq!(view_no_assets.status, "ready");
    assert_eq!(view_no_assets.style.anchor, "温暖童话微缩定格动画");
    assert!(view_no_assets.tasks[0].prompt.as_deref().unwrap().contains("Visual style: 温暖童话微缩定格动画."));

    // 开启 assets 时的完整只读投影
    let view = build_film_projection_view(root, &FilmProjectionInput {
        slug: "tinman_proj".into(),
        dialect: Some("minimax_h3".into()),
        aspect: Some("16:9".into()),
        assets: Some(true),
        ..Default::default()
    }).unwrap();
    assert_eq!(view.status, "ready");
    assert_eq!(view.counts.shot_count, 1);
    assert_eq!(view.counts.task_count, 1);
    assert_eq!(view.style.anchor, "温暖童话微缩定格动画");
    assert!(view.plan_hash.is_some());
    // 只读投影绝不落盘 drama_pack.json 或 chapters
    assert!(!proj_dir.join("drama/drama_pack.json").exists());
    assert!(!proj_dir.join("chapters/ch_001.md").exists());

    // 核验 H3 本地草稿已包含画风、<Subject N> 正文引用、多视图防串图和双态说明
    let p = view.tasks[0].prompt.as_deref().unwrap();
    assert!(p.contains("Visual style: 温暖童话微缩定格动画."), "prompt was:\n{p}");
    assert!(p.contains("Refs: <Subject 1>, <Subject 2>."), "prompt was:\n{p}");
    assert!(p.contains("never reproduce multi-view turnaround sheets"));
    assert!(p.contains("before/after states of the same entity"));

    // 核验非 H3 模型（HappyWan）不套 H3 六段标题
    let hw_input = FilmDeliveryInput {
        slug: "tinman_proj".into(),
        commission_rev: comm_rev,
        script_rev: sc_rev,
        script_sha: sc_sha,
        storyboard_rev: Some(sb_rev),
        storyboard_sha: Some(sb_sha),
        format: "canvas".into(),
        aspect: "16:9".into(),
        dialect: "happywan".into(),
        assets: true,
        voices: false,
        music: false,
        adapt: false,
        options: FilmOptions::default(),
    };
    let hw_mat = prepare(root, &hw_input).unwrap();
    let hw_prompt = hw_mat.pack["episodes"][0]["video_15s_blocks"][0]["prompt"].as_str().unwrap();
    assert!(!hw_prompt.contains("subject_definitions:"));
    assert!(hw_prompt.contains("画面风格：温暖童话微缩定格动画。"));
}

#[test]
fn p0_round2_h3_per_shot_order_extra_missing_clock_coverage_swap_and_speaker() {
    let t1 = "@drama{char-film-1:小铁人·有滑轮}";
    let t2 = "@drama{char-film-2:小铁人·无滑轮}";
    let mk_h3 = |body: &str| format!(
        "subject_definitions: <Subject 1> is {t1}; <Subject 2> is {t2}\nsummary: Test.\nretention_analysis: Single continuous shot.\ndetailed_description: {body}\noverall_soundscape: wind\nnon_diegetic_music: N/A"
    );
    let one_shot = json!({"episodes":[{"video_15s_blocks":[{
        "block_id":"B1","generation_duration_sec":6,"target_duration_sec":6.0,"no_sub_no_bgm_lock":true,
        "referenced_assets":[t1,t2],"reference_policy":"film_planned_v1","dialogue_lines":[],
        "camera_shots":[{"id":"S01","start_ms":0,"end_ms":6000,"visual_tags":[t1,t2]}]
    }]}]});
    let two_shots = json!({"episodes":[{"video_15s_blocks":[{
        "block_id":"B1","generation_duration_sec":12,"target_duration_sec":12.0,"no_sub_no_bgm_lock":true,
        "referenced_assets":[t1,t2],"reference_policy":"film_planned_v1","dialogue_lines":[],
        "camera_shots":[
            {"id":"S01","start_ms":0,"end_ms":6000,"visual_tags":[t1,t2]},
            {"id":"S02","start_ms":6000,"end_ms":12000,"visual_tags":[]}
        ]
    }]}]});
    let run = |src: &serde_json::Value, body: &str| {
        let mut a = src.clone();
        a["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(mk_h3(body));
        super::film_projection::check_adaptation(src, &a, "minimax_h3").is_ok()
    };
    assert!(run(&one_shot, "[Shot 1] 0-6s <Subject 1> removes wheel and becomes <Subject 2>."));
    assert!(!run(&one_shot, "[Shot 1] 0-1s <Subject 1> becomes <Subject 2>. [Shot 99] 1-6s <Subject 2> stops."));
    assert!(!run(&one_shot, "[Shot 1] <Subject 1> removes wheel and becomes <Subject 2>."));
    assert!(!run(&one_shot, "[Shot 1] 0-1s <Subject 1> removes wheel and becomes <Subject 2>."));
    assert!(run(&two_shots, "[Shot 1] 0-6s <Subject 1> removes wheel into <Subject 2>. [Shot 2] 6-12s Empty platform."));
    assert!(!run(&two_shots, "[Shot 2] 0-6s <Subject 2> stops. [Shot 1] 6-12s <Subject 1> runs."));
    assert!(!run(&two_shots, "[Shot 1] 0-6s Empty platform. [Shot 2] 6-12s <Subject 1> becomes <Subject 2>."));

    let spk = json!({"episodes":[{"video_15s_blocks":[{
        "block_id":"B1","generation_duration_sec":6,"target_duration_sec":6.0,"no_sub_no_bgm_lock":true,
        "referenced_assets":[t1],"reference_policy":"film_planned_v1",
        "dialogue_lines":[{"speaker":"Sam","line":"Hello."}],
        "camera_shots":[{"id":"S01","start_ms":0,"end_ms":6000,"visual_tags":[t1]}]
    }]}]});
    let run_spk = |line_body: &str| {
        let mut a = spk.clone();
        a["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(format!(
            "subject_definitions: <Subject 1> is {t1}\nsummary: Test.\nretention_analysis: Single shot.\ndetailed_description: [Shot 1] 0-6s <Subject 1> stands. {line_body}\noverall_soundscape: room\nnon_diegetic_music: N/A"
        ));
        super::film_projection::check_adaptation(&spk, &a, "minimax_h3").is_ok()
    };
    assert!(run_spk("Sam says <d>Hello.</d>"));
    assert!(run_spk("Sam says to Jane <d>Hello.</d>"));
    assert!(!run_spk("Jane says to Sam <d>Hello.</d>"));
    assert!(!run_spk("Samantha says <d>Hello.</d>"));
    assert!(!run_spk("Jane says <d>Hello.</d>"));
    assert!(!run_spk("Jane says <d>Hello. This is extra.</d>"));
}

#[test]
fn legacy_film_manifest_routes_and_opens_without_migration() {
    use crate::drama::short_film::store::{get_short_film_workspace, read_manifest_strict};
    let ws = tempdir().unwrap();
    let root = ws.path();
    let (rev, ..) = make_film_project(root, "legacy");
    let dir = root.join("projects/legacy");
    let meta = serde_json::from_slice(&fs::read(dir.join("project.json")).unwrap()).unwrap();
    let path = dir.join("state/short_film/manifest.json");
    let route = || describe_workspace(&dir, &meta, &json!({}), 0).routing.entry_kind;
    for compact in [
        json!({"enabled":true}),
        json!({"enabled":true, "currentCommissionRev":rev, "activeBatchId":null}),
    ] {
        let bytes = serde_json::to_vec(&compact).unwrap();
        fs::write(&path, &bytes).unwrap();
        assert_eq!(route(), "standalone_film");
        let state = get_short_film_workspace(root, "legacy").unwrap();
        assert!(state.enabled);
        assert_eq!(state.latest_commission.unwrap().revision, rev);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::write(&path, r#"{"enabled":true,"currentCommissionRev":1,"activeBatchId":"batch-original"}"#).unwrap();
    let manifest = read_manifest_strict(&dir).unwrap().unwrap();
    assert_eq!(manifest.active_batch_id.as_deref(), Some("batch-original"));
    for broken in [
        json!([true, 1, null]),
        json!({"enabled":true, "schemaVersion":"short-film/1.0", "currentCommissionRev":1}),
        json!({"enabled":true, "updatedAt":"", "currentCommissionRev":1}),
        json!({"enabled":true, "currentCommissionRev":"1"}),
        json!({"enabled":true, "currentCommissionRev":-1}),
        json!({"enabled":true, "activeBatchId":42}),
    ] {
        fs::write(&path, broken.to_string()).unwrap();
        assert_eq!(route(), "readonly");
        assert!(get_short_film_workspace(root, "legacy").is_err());
    }
}

#[tokio::test]
async fn p0_round2_readonly_chapter_broken_manifest_script_only_and_no_negotiate() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    let (comm_rev, script_rev, script_sha, _, _) = make_film_project(root, "r2");
    let dir = root.join("projects/r2");

    let script_in = FilmDeliveryInput {
        slug: "r2".into(), commission_rev: comm_rev, script_rev, script_sha,
        storyboard_rev: None, storyboard_sha: None, format: "script".into(),
        aspect: "16:9".into(), dialect: "minimax_h3".into(),
        assets: false, voices: false, music: false, adapt: false, options: FilmOptions::default(),
    };
    let m = prepare(root, &script_in).unwrap();
    fs::create_dir_all(dir.join("drama")).unwrap();
    fs::write(dir.join("drama/voice_casting.json"), r#"{"characters":[]}"#).unwrap();
    assert!(super::film_delivery::publish(root, &script_in, m).is_ok());

    fs::write(dir.join("state/short_film/manifest.json"), b"{").unwrap();
    assert!(crate::drama::asset_stylist::save_styled_assets_doc(root, "r2", json!({"visual_style_anchor": "CORRUPT_WRITE"})).is_err());
    assert!(!fs::read_to_string(dir.join("drama/styled_assets.json")).unwrap_or_default().contains("CORRUPT_WRITE"));

    fs::write(dir.join("state/short_film/manifest.json"), r#"{"enabled":true,"currentCommissionRev":1}"#).unwrap();
    fs::create_dir_all(dir.join("chapters")).unwrap();
    fs::write(dir.join("chapters/ch_001.md"), "ORIGINAL").unwrap();
    fs::write(dir.join("story_bible.json"), r#"{"project_mode":"serial_novel"}"#).unwrap();
    assert!(crate::novel::continuity_flash::save_or_polish_chapter(root, "r2", 1, "CHANGED", None).await.is_err());
    assert_eq!(fs::read_to_string(dir.join("chapters/ch_001.md")).unwrap(), "ORIGINAL");

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = calls.clone();
    let out = crate::novel::llm_negotiate::run_with_policy(
        "openai_chat", "m", false, false,
        serde_json::Map::from_iter([("response_format".into(), json!({"type":"json_object"}))]),
        move |_| {
            c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { crate::novel::llm_negotiate::HttpStepOutcome::HttpError { status: 400, body: "response_format unsupported".into() } }
        },
    ).await;
    assert!(out.result.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}
