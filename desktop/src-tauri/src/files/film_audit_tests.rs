//! Phase 1 独立复审反例与工程完整性回归测试集（覆盖全部 P0/P1 阻断项）。

use super::film_delivery::{prepare, publish, FilmDeliveryInput, FilmOptions};
use super::film_projection::check_adaptation;
use super::film_projection_view::{build_film_projection_view, FilmProjectionInput};
use crate::drama::asset_stylist::save_styled_assets_doc;
use crate::drama::short_film::prod_store_board::{save_film_storyboard, SaveFilmStoryboardInput};
use crate::drama::short_film::prod_store_write::{import_film_script, ImportFilmScriptInput};
use crate::drama::short_film::prod_types::{FilmStoryboardShot, ProductionRevisionGuard};
use crate::drama::short_film::tests::init_basic;
use crate::drama::short_film::tests_p0_production::seed_storyboard_rev1;
use crate::drama::shotlist_postprocess::bind_block_voice_tokens;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::novel::workspace_descriptor::describe_workspace;
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn base_shot() -> FilmStoryboardShot {
    FilmStoryboardShot {
        shot_id: "S01".into(), shot_number: 1, start_sec: 0.0, end_sec: 6.0, duration_sec: 6.0,
        scene_heading: "内景·旧车站·傍晚".into(), shot_size: "中近景".into(), camera_movement: "缓慢推近".into(),
        visual_action: "小铁人弯腰拧下右踝滑轮，换成短金属支脚站稳。".into(),
        dialogue: vec![], characters: vec!["小铁人".into()], locations: vec!["旧车站".into()],
        props: vec![], asset_refs: vec![], reference_intent: None, transition: "硬切".into(),
        subtitle_text: String::new(), ambient_sfx: "金属卡扣轻响".into(), music_cue: String::new(), director_note: None,
    }
}

fn seed_custom(root: &std::path::Path, slug: &str, shots: Vec<FilmStoryboardShot>) -> (u32, u32, String, u32, String) {
    fs::create_dir_all(root.join("projects")).unwrap();
    let comm = init_basic(root, slug, None).latest_commission.unwrap();
    let sc = import_film_script(
        root,
        ImportFilmScriptInput {
            slug: slug.into(),
            title: "到站请叫我".into(),
            script_text: "【场景】旧车站。小铁人卸下右踝滑轮。".into(),
            expected_commission_rev: Some(comm.revision),
            expected_active_script_rev: None,
            note: None,
        },
    )
    .unwrap()
    .active_script
    .unwrap();
    let b0 = seed_storyboard_rev1(&root.join("projects").join(slug), &comm, &sc, vec![shots[0].clone()]);
    let b1 = save_film_storyboard(
        root,
        SaveFilmStoryboardInput {
            slug: slug.into(),
            title: "到站请叫我".into(),
            director_plan: "童话定格".into(),
            shots,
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
    (comm.revision, sc.script_rev, sc.content_sha256, b1.storyboard_rev, b1.content_sha256)
}

#[test]
fn p0_1_reject_invalid_h3_structure_timecode_subject_and_unverified_formal_publish() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    let mut s1 = base_shot();
    s1.reference_intent = Some(serde_json::from_value(json!({
        "spaceGroup": "旧车站·傍晚",
        "visualRefs": [
            {"assetKey": "tin", "stateLabel": "有滑轮", "required": true},
            {"assetKey": "tin", "stateLabel": "无滑轮", "required": true}
        ],
        "stateTransition": "右踝从有滑轮变为无滑轮"
    })).unwrap());
    let (comm_rev, script_rev, script_sha, sb, sha) = seed_custom(root, "audit_h3", vec![s1]);
    let mut input = FilmDeliveryInput {
        slug: "audit_h3".into(),
        commission_rev: comm_rev,
        script_rev,
        script_sha,
        storyboard_rev: Some(sb),
        storyboard_sha: Some(sha),
        format: "canvas".into(),
        aspect: "16:9".into(),
        dialect: "minimax_h3".into(),
        assets: true,
        voices: false,
        music: false,
        adapt: true,
        options: FilmOptions::default(),
    };
    input.options.expected_plan_hash = Some(super::film_delivery::preflight(root, &input).unwrap().plan_hash);
    let m = prepare(root, &input).unwrap();
    // 1. 缺段 + 超时 0-999s + 越界 <Subject 99> 必须被 check_adaptation 拒绝
    let mut bad = m.pack.clone();
    bad["episodes"][0]["video_15s_blocks"][0]["prompt"] =
        json!("detailed_description: [Shot 1] 0-999s <Subject 99> walks.");
    assert!(check_adaptation(&m.pack, &bad, "minimax_h3").is_err());

    // 2. 六段齐全但出现越界 Subject 99 或超时码 0-999s 仍必须拒绝
    let orig = m.pack["episodes"][0]["video_15s_blocks"][0]["prompt"].as_str().unwrap();
    let mut bad_time = m.pack.clone();
    bad_time["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(orig.replace("0–6s", "0-999s"));
    assert!(check_adaptation(&m.pack, &bad_time, "minimax_h3").is_err());
    let mut bad_sub = m.pack.clone();
    bad_sub["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(orig.replace("<Subject 1>", "<Subject 99>"));
    assert!(check_adaptation(&m.pack, &bad_sub, "minimax_h3").is_err());

    // 3. 未通过 translate 的 adapt=true 材料绝不能被 publish 标记为 adapted_formal
    assert!(publish(root, &input, m).is_err());
}

#[test]
fn p0_1_reject_wrong_speaker_and_misplaced_dialogue_in_summary() {
    let before = json!({"episodes":[{"video_15s_blocks":[{
        "block_id": "EP001-B01",
        "generation_duration_sec": 6,
        "referenced_assets": [],
        "reference_policy": "film_planned_v1",
        "dialogue_lines": [{"speaker": "Sam", "line": "Hello."}]
    }]}]});
    let mut after = before.clone();
    after["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(
        "subject_definitions: N/A\nsummary: Hello.\nretention_analysis: N/A\ndetailed_description: [Shot 1] 0-6s Jane says <d>Goodbye.</d>\noverall_soundscape: quiet\nnon_diegetic_music: N/A"
    );
    assert!(check_adaptation(&before, &after, "minimax_h3").is_err());
}

#[test]
fn p0_5_readonly_conflict_blocks_styled_asset_write() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    seed_custom(root, "ro_proj", vec![base_shot()]);
    let dir = root.join("projects/ro_proj");
    fs::write(dir.join("story_bible.json"), r#"{"project_mode":"serial_novel"}"#).unwrap();
    let meta: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("project.json")).unwrap()).unwrap();
    let desc = describe_workspace(&dir, &meta, &json!({"project_mode":"serial_novel"}), 0);
    assert!(desc.metadata_conflict);
    assert_eq!(desc.routing.entry_kind, "readonly");
    assert!(save_styled_assets_doc(root, "ro_proj", json!({"visual_style_anchor": "WRITE_TEST"})).is_err());
    let content = fs::read_to_string(dir.join("drama/styled_assets.json")).unwrap_or_default();
    assert!(!content.contains("WRITE_TEST"));
}

#[test]
fn p1_reject_changed_asset_snapshot_mid_publish() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    let (comm_rev, script_rev, script_sha, sb, sha) = seed_custom(root, "snap", vec![base_shot()]);
    let style = root.join("projects/snap/drama/styled_assets.json");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::write(&style, r#"{"visual_style_anchor":"PAPER ART"}"#).unwrap();
    let input = FilmDeliveryInput {
        slug: "snap".into(),
        commission_rev: comm_rev,
        script_rev,
        script_sha,
        storyboard_rev: Some(sb),
        storyboard_sha: Some(sha),
        format: "canvas".into(),
        aspect: "16:9".into(),
        dialect: "minimax_h3".into(),
        assets: true,
        voices: false,
        music: false,
        adapt: false,
        options: FilmOptions::default(),
    };
    let m = prepare(root, &input).unwrap();
    fs::write(&style, r#"{"visual_style_anchor":"oil painting"}"#).unwrap();
    assert!(publish(root, &input, m).is_err());
}

#[test]
fn p1_routing_handles_first_campaign_film_legacy_copy_only_and_corrupt_manifest() {
    let ws = tempdir().unwrap();
    let dir = ws.path();
    fs::create_dir_all(dir.join("state/brief")).unwrap();
    fs::write(dir.join("state/brief/rev_0001.json"), r#"{"revision":1,"brief":{"durationBudget":{"deliveryKind":"short_story_and_copy"}}}"#).unwrap();
    let first = describe_workspace(dir, &json!({"project_mode":"commercial_campaign"}), &json!({}), 0);
    assert!(first.allowed_actions.contains(&"short_film_open".to_string()));
    assert!(first.routing.available_sources.contains(&"short_film".to_string()));

    fs::remove_file(dir.join("state/brief/rev_0001.json")).unwrap();
    fs::create_dir_all(dir.join("state/short_film")).unwrap();
    let m = dir.join("state/short_film/manifest.json");
    fs::write(&m, r#"{"enabled":true,"currentCommissionRev":1}"#).unwrap();
    let legacy = describe_workspace(dir, &json!({"project_mode":"ip_story"}), &json!({}), 0);
    assert_eq!(legacy.routing.entry_kind, "legacy_film_compat");

    let copy_only = describe_workspace(
        dir,
        &json!({"project_mode":"ip_story","short_film_enabled":true,"delivery_kind":"short_story_and_copy","story_type":"copy_only"}),
        &json!({}),
        0,
    );
    assert!(!copy_only.allowed_actions.contains(&"short_film_open".to_string()));
    assert!(!copy_only.routing.available_sources.contains(&"short_film".to_string()));

    fs::write(&m, b"{").unwrap();
    let broken = describe_workspace(dir, &json!({"project_mode":"ip_story","short_film_enabled":true}), &json!({}), 0);
    assert_eq!(broken.routing.entry_kind, "readonly");
    assert!(broken.routing.legacy_film_notice.is_some());
}

#[test]
fn p1_style_invariant_optional_voice_per_shot_usage_and_dual_state_direction() {
    let ws = tempdir().unwrap();
    let root = ws.path();
    let mut s1 = base_shot();
    s1.reference_intent = Some(serde_json::from_value(json!({
        "spaceGroup": "旧车站·傍晚",
        "visualRefs": [
            {"assetKey": "tin", "stateLabel": "有滑轮", "required": false},
            {"assetKey": "tin", "stateLabel": "无滑轮", "required": true}
        ],
        "stateTransition": "右踝从有滑轮变为无滑轮"
    })).unwrap());
    let mut s2 = base_shot();
    s2.shot_id = "S02".into();
    s2.shot_number = 2;
    s2.start_sec = 6.0;
    s2.end_sec = 12.0;
    s2.characters = vec![];
    s2.visual_action = "车站灯亮起，站台空无一人".into();
    s2.reference_intent = Some(serde_json::from_value(json!({"spaceGroup":"旧车站·傍晚","visualRefs":[],"noVisualRefsNeeded":true})).unwrap());
    seed_custom(root, "combo", vec![s1, s2]);
    let drama = root.join("projects/combo/drama");
    fs::create_dir_all(&drama).unwrap();
    fs::write(
        drama.join("styled_assets.json"),
        json!({"visual_style_anchor":"高质感电影光影","character_sheets":[{"asset_id":"char-xyz","name":"无关角色"}]}).to_string(),
    ).unwrap();

    // 1. 四模型方言在 assets=true/false 下画风完全一致，且仅 H3 使用六段壳
    for dialect in ["minimax_h3", "happywan", "seedance_2_0", "seedance_2_5"] {
        let on = build_film_projection_view(root, &FilmProjectionInput { slug: "combo".into(), dialect: Some(dialect.into()), assets: Some(true), voices: Some(false), music: Some(false), ..Default::default() }).unwrap();
        let off = build_film_projection_view(root, &FilmProjectionInput { slug: "combo".into(), dialect: Some(dialect.into()), assets: Some(false), voices: Some(false), music: Some(false), ..Default::default() }).unwrap();
        assert_eq!(on.style.anchor, "高质感电影光影");
        assert_eq!(off.style.anchor, "高质感电影光影");
        assert_eq!(on.tasks[0].prompt.as_deref().unwrap().contains("subject_definitions:"), dialect == "minimax_h3");
        if dialect == "minimax_h3" {
            // 2. 排除无关资产 + 逐镜归属精确到 S01
            assert!(!on.asset_cards.iter().any(|c| c.name == "无关角色"));
            assert_eq!(on.asset_cards[0].used_in_shots, vec!["S01"]);
            // 3. 双态时序独立于 required/optional 优先级（始终从 有滑轮 -> 无滑轮）
            let p = on.tasks[0].prompt.as_deref().unwrap();
            let start = if p.find("有滑轮").unwrap() < p.find("无滑轮").unwrap() { 1 } else { 2 };
            assert!(p.contains(&format!("State transition of same subject: <Subject {start}> -> <Subject {}>", 3 - start)), "prompt:\n{p}");
        }
    }

    // 4. film_planned_v1 可选音色不被通用 bind_block_voice_tokens 强行塞入
    let mut block = json!({
        "block_id": "EP001-B01", "generation_duration_sec": 6,
        "referenced_assets": [], "reference_policy": "film_planned_v1",
        "dialogue_lines": [{"speaker": "Sam", "line": "Hi."}],
        "prompt": "subject_definitions: N/A\nsummary: A greeting.\nretention_analysis: N/A\ndetailed_description: [Shot 1] 0-6s Sam says <d>[English] Hi.</d>\noverall_soundscape: birds\nnon_diegetic_music: N/A"
    });
    let source = json!({"episodes":[{"video_15s_blocks":[block.clone()]}]});
    let voices = json!({"characters":[{"character_id":"char-001","name":"Sam","local_reference_audio":{"rel_path":"existing.wav"}}]});
    bind_block_voice_tokens(&mut block, &voices, resolve_video_model_spec("minimax_h3"));
    let mut after = source.clone();
    after["episodes"][0]["video_15s_blocks"][0]["prompt"] = block["prompt"].clone();
    assert!(check_adaptation(&source, &after, "minimax_h3").is_ok());
}

#[test]
fn p0_round3_per_shot_voice_subrange_precision_typed_manifest_and_plan_hash() {
    let t1 = "@drama{char-film-1:小铁人·有滑轮}";
    let t2 = "@drama{char-film-2:小铁人·无滑轮}";
    let mk_h3 = |body: &str| format!(
        "subject_definitions: <Subject 1> is {t1}; <Subject 2> is {t2}\nsummary: Test.\nretention_analysis: Single continuous shot.\ndetailed_description: {body}\noverall_soundscape: wind\nnon_diegetic_music: N/A"
    );
    let one = json!({"episodes":[{"video_15s_blocks":[{
        "block_id":"B1","generation_duration_sec":6,"target_duration_sec":6.0,"no_sub_no_bgm_lock":true,
        "referenced_assets":[t1,t2],"reference_policy":"film_planned_v1","dialogue_lines":[],
        "camera_shots":[{"id":"S01","start_ms":0,"end_ms":6000,"visual_tags":[t1,t2],"voices":[]}]
    }]}]});
    let two_v = json!({"episodes":[{"video_15s_blocks":[{
        "block_id":"B1","generation_duration_sec":12,"target_duration_sec":12.0,"no_sub_no_bgm_lock":true,
        "referenced_assets":[t1,t2],"reference_policy":"film_planned_v1",
        "dialogue_lines":[{"speaker":"小铁人","line":"等一等！"}],
        "camera_shots":[
            {"id":"S01","start_ms":0,"end_ms":6000,"visual_tags":[t1,t2],"voices":[{"speaker":"小铁人","text":"等一等！"}]},
            {"id":"S02","start_ms":6000,"end_ms":12000,"visual_tags":[],"voices":[]}
        ]
    }]}]});
    let ok = |src: &serde_json::Value, body: &str| {
        let mut a = src.clone();
        a["episodes"][0]["video_15s_blocks"][0]["prompt"] = json!(mk_h3(body));
        check_adaptation(src, &a, "minimax_h3").is_ok()
    };
    assert!(ok(&one, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. 1-2s wheel detaches."));
    assert!(!ok(&one, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. 6-18s More action."));
    assert!(!ok(&one, "[Shot 1] 0-5s <Subject 1> becomes <Subject 2>."));
    assert!(!ok(&one, "[Shot 1] 0-7s <Subject 1> becomes <Subject 2>."));
    assert!(ok(&two_v, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. 小铁人 (S1) says <d>[Chinese] 等一等！</d> [Shot 2] 6-12s Empty platform."));
    assert!(ok(&two_v, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. <Subject 1> (S1) calls <d>[Chinese] 等一等！</d> [Shot 2] 6-12s Empty platform."));
    assert!(!ok(&two_v, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. [Shot 2] 6-12s Empty platform. 小铁人 (S1) says <d>[Chinese] 等一等！</d>"));
    assert!(!ok(&two_v, "[Shot 1] 0-6s <Subject 1> becomes <Subject 2>. Facing 小铁人, Jane says <d>[Chinese] 等一等！</d> [Shot 2] 6-12s Empty platform."));

    let ws = tempdir().unwrap();
    let root = ws.path();
    let (comm_rev, script_rev, script_sha, sb, sha) = seed_custom(root, "r3", vec![base_shot()]);
    let dir = root.join("projects/r3");
    let style = dir.join("drama/styled_assets.json");
    fs::create_dir_all(style.parent().unwrap()).unwrap();
    fs::write(&style, r#"{"visual_style_anchor":"PAPER ART"}"#).unwrap();

    // 1. 预检指纹绑定提交：画风改动后携带旧 plan_hash 必须在 prepare 阶段直接拒签
    let mut req = FilmDeliveryInput {
        slug: "r3".into(), commission_rev: comm_rev, script_rev, script_sha,
        storyboard_rev: Some(sb), storyboard_sha: Some(sha), format: "canvas".into(),
        aspect: "16:9".into(), dialect: "minimax_h3".into(),
        assets: true, voices: false, music: false, adapt: false, options: FilmOptions::default(),
    };
    let prev = super::film_delivery::preflight(root, &req).unwrap();
    fs::write(&style, r#"{"visual_style_anchor":"oil painting"}"#).unwrap();
    req.options.expected_plan_hash = Some(prev.plan_hash);
    assert!(prepare(root, &req).is_err());

    // 2. assets=false 且显式画风覆盖时，仅改 styled_assets.json 排版空格不影响发布
    req.assets = false;
    req.options.visual_style = "CUSTOM".into();
    req.options.expected_plan_hash = None;
    let m = prepare(root, &req).unwrap();
    fs::write(&style, "{\n  \"visual_style_anchor\" : \"oil painting\"\n}\n").unwrap();
    assert!(publish(root, &req, m).is_ok());

    // 3. 合法 JSON 但字段类型错误的 manifest 必须进 readonly 并拦截资产写入
    let mf_path = dir.join("state/short_film/manifest.json");
    let mut mf: serde_json::Value = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
    mf["currentCommissionRev"] = json!("1");
    fs::write(&mf_path, mf.to_string()).unwrap();
    let meta: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("project.json")).unwrap()).unwrap();
    assert_eq!(describe_workspace(&dir, &meta, &json!({}), 0).routing.entry_kind, "readonly");
    assert!(save_styled_assets_doc(root, "r3", json!({"visual_style_anchor": "TYPE_ERR"})).is_err());
}
