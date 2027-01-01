//! P1 参考意图与核心资产离线回归：旧分镜哈希兼容、显式无图 vs 旧稿缺省、单镜关键物、状态变体与声源分离。

use std::fs;

use crate::novel::storage::atomic_write_json;

use super::prod_lint::lint_storyboard_full;
use super::prod_parser::parse_storyboard_reply_full;
use super::prod_prompts::build_director_system_prompt;
use super::prod_refs::{
    FilmCoreAsset, FilmShotReferenceIntent, FilmShotVisualRef, StoryboardReferenceMode,
};
use super::prod_store_board::{save_film_storyboard, SaveFilmStoryboardInput};
use super::prod_store_read::{prod_root, read_storyboard_rev_strict};
use super::prod_store_write::{import_film_script, ImportFilmScriptInput};
use super::prod_types::{
    compute_asset_roster, compute_total_duration_sec, storyboard_content_sha256,
    storyboard_content_sha256_with_assets, FilmShotDialogueLine, FilmStoryboardShot,
    ProductionManifest, ProductionRevisionGuard, ProductionSourceAnchor,
    ShortFilmStoryboardRevision,
};
use super::tests::{clean_ws, init_basic, temp_ws};

#[test]
fn legacy_storyboard_preserves_exact_sha256_and_never_treats_empty_as_no_images() {
    let ws = temp_ws("p1-legacy-compat");
    let sf = init_basic(&ws, "sf_leg", None);
    let comm = sf.latest_commission.unwrap();
    let proj_dir = ws.join("projects").join("sf_leg");

    let shots = vec![FilmStoryboardShot {
        shot_id: "S01".into(),
        shot_number: 1,
        scene_heading: "内景·旧地铁隧道·深夜".into(),
        start_sec: 0.0,
        end_sec: 5.0,
        duration_sec: 5.0,
        shot_size: "全景".into(),
        camera_movement: "固定".into(),
        visual_action: "末班车红尾灯拐过弯，铁栅栏轻颤。".into(),
        dialogue: vec![FilmShotDialogueLine {
            speaker: "车站广播".into(),
            line: "今日运营已结束。".into(),
            vocal_note: None,
            delivery: Some("phone_or_speaker".into()),
        }],
        ambient_sfx: "列车远去".into(),
        music_cue: "无配乐".into(),
        subtitle_text: String::new(),
        transition: "硬切".into(),
        characters: vec!["车站广播".into()],
        locations: vec!["旧地铁隧道".into()],
        props: vec!["末班车".into(), "铁栅栏".into()],
        asset_refs: vec![],
        reference_intent: None,
        director_note: None,
    }];

    // 旧版 SHA-256（无 coreAssets、无 referenceIntent 字段）
    let legacy_sha = storyboard_content_sha256("到站请叫我", "旧版方案", &shots);
    let legacy_json = serde_json::json!({
        "storyboardRev": 1,
        "title": "到站请叫我",
        "directorPlan": "旧版方案",
        "totalDurationSec": 5.0,
        "shots": shots,
        "assetRoster": {
            "characters": ["车站广播"],
            "locations": ["旧地铁隧道"],
            "props": ["末班车", "铁栅栏"],
            "assetRefs": []
        },
        "rawText": "{}",
        "parseWarnings": [],
        "lintWarnings": [],
        "contentSha256": legacy_sha,
        "origin": "llm_director",
        "editedByUser": false,
        "sourceAnchor": {
            "sourceKind": "imported_script",
            "commissionRev": comm.revision,
            "commissionHash": comm.commission_hash,
            "scriptRev": 1,
            "scriptContentSha256": "abc"
        },
        "createdAt": "2027-01-01T00:00:00Z",
        "staleBranch": false
    });
    // 确认序列化后的旧稿 JSON 不含 coreAssets 或 referenceIntent
    let text = serde_json::to_string(&legacy_json).unwrap();
    assert!(!text.contains("coreAssets"));
    assert!(!text.contains("referenceIntent"));

    atomic_write_json(
        &prod_root(&proj_dir).join("storyboards").join("rev_0001.json"),
        &legacy_json,
    )
    .unwrap();
    let loaded = read_storyboard_rev_strict(&proj_dir, 1).unwrap().unwrap();
    assert_eq!(loaded.content_sha256, legacy_sha);
    assert_eq!(loaded.reference_mode(), StoryboardReferenceMode::LegacyUnspecified);
    assert!(loaded.declared_core_assets().is_none());

    // 空 assetRefs + 无 referenceIntent 绝不能当成“明确不用图”
    let intents = loaded.resolve_shot_ref_intents();
    assert_eq!(intents.len(), 1);
    assert!(!intents[0].has_explicit_intent);
    assert!(!intents[0].explicitly_no_visual_refs);
    // 设备播报说话人自动归入 voice_only_speakers，并从 legacy_characters 与 roster.characters 剥离
    assert_eq!(intents[0].voice_only_speakers, vec!["车站广播".to_string()]);
    assert!(intents[0].legacy_characters.is_empty());
    assert!(intents[0].voice_ref_speakers.is_empty());
    let roster = compute_asset_roster(&loaded.shots);
    assert!(roster.characters.is_empty());
    assert_eq!(roster.voice_speakers, vec!["车站广播".to_string()]);

    clean_ws(&ws);
}

#[test]
fn new_schema_core_assets_states_single_shot_key_and_hash_protection() {
    let ws = temp_ws("p1-new-refs");
    let sf = init_basic(&ws, "sf_refs", None);
    let comm = sf.latest_commission.unwrap();
    let proj_dir = ws.join("projects").join("sf_refs");

    let sys = build_director_system_prompt(&comm).unwrap();
    assert!(sys.contains("coreAssets") && sys.contains("referenceIntent") && sys.contains("single_shot_key"));

    let raw = r#"{
      "title": "到站请叫我",
      "directorPlan": "区分带轮与拆轮状态，纸条单镜关键留图，广播不建人卡。",
      "coreAssets": [
        {
          "assetKey": "tinman-wheeled",
          "kind": "character",
          "name": "小铁人",
          "stateLabel": "带右脚滑轮",
          "importance": "core_continuity",
          "visualSummary": "旧站牌胸甲，右脚踝嵌金属小滑轮",
          "bundledDetails": ["长钩", "提灯"]
        },
        {
          "assetKey": "note-card",
          "kind": "prop",
          "name": "车底纸条",
          "importance": "single_shot_key",
          "visualSummary": "手写字：到站请叫我。"
        }
      ],
      "shots": [
        {
          "shotId": "S01",
          "shotNumber": 1,
          "sceneHeading": "内景·旧地铁隧道·深夜",
          "startSec": 0.0,
          "endSec": 5.0,
          "shotSize": "全景",
          "cameraMovement": "固定",
          "visualAction": "黑场渐显末班车尾灯。",
          "dialogue": [{"speaker": "车站广播", "line": "今日运营已结束。", "delivery": "phone_or_speaker"}],
          "characters": [],
          "locations": ["旧地铁隧道"],
          "props": [],
          "assetRefs": [],
          "referenceIntent": {
            "visualRefs": [],
            "noVisualRefsNeeded": true,
            "voiceOnlySpeakers": ["车站广播"],
            "voiceRefSpeakers": [],
            "setDressing": ["铁栅栏"],
            "spaceGroup": "tunnel-night"
          }
        },
        {
          "shotId": "S02",
          "shotNumber": 2,
          "sceneHeading": "内景·站台失物窗·深夜",
          "startSec": 5.0,
          "endSec": 11.0,
          "shotSize": "特写",
          "cameraMovement": "固定",
          "visualAction": "小铁人按平车底纸条。",
          "dialogue": [],
          "characters": ["小铁人"],
          "locations": ["站台失物窗"],
          "props": ["车底纸条", "软布"],
          "assetRefs": ["@drama{ip-bus-01:定制黄巴士}"],
          "referenceIntent": {
            "visualRefs": [
              {"assetKey": "tinman-wheeled", "stateLabel": "带右脚滑轮", "role": "subject", "required": true},
              {"assetKey": "note-card", "role": "key_prop", "required": true, "reason": "单镜关键字迹特写"}
            ],
            "noVisualRefsNeeded": false,
            "voiceOnlySpeakers": [],
            "voiceRefSpeakers": [],
            "setDressing": ["软布", "矮台"],
            "spaceGroup": "booth-night",
            "stateTransition": "车底纸条首次揭晓"
          }
        }
      ]
    }"#;

    let parsed = parse_storyboard_reply_full(raw, "回退").unwrap();
    assert!(parsed.parse_warnings.is_empty());
    let core = parsed.core_assets.clone().unwrap();
    assert_eq!(core.len(), 2);
    assert_eq!(core[1].importance, "single_shot_key");

    // 写入磁盘并验证新结构 SHA-256、显式无图、显式 assetRefs 保留、coreAssets 防篡改
    let sc_st = import_film_script(
        &ws,
        ImportFilmScriptInput {
            expected_active_script_rev: None,
            slug: "sf_refs".into(),
            title: "到站请叫我".into(),
            script_text: "第一场 正文".into(),
            note: None,
            expected_commission_rev: Some(comm.revision),
        },
    )
    .unwrap();
    let sc = sc_st.active_script.unwrap();
    let sha = storyboard_content_sha256_with_assets(
        &parsed.title,
        &parsed.director_plan,
        &parsed.shots,
        parsed.core_assets.as_deref(),
    );
    let doc = ShortFilmStoryboardRevision {
        storyboard_rev: 1,
        title: parsed.title,
        director_plan: parsed.director_plan,
        total_duration_sec: compute_total_duration_sec(&parsed.shots),
        core_assets: parsed.core_assets.clone(),
        asset_roster: compute_asset_roster(&parsed.shots),
        lint_warnings: lint_storyboard_full(&parsed.shots, parsed.core_assets.as_deref(), &comm),
        shots: parsed.shots,
        raw_text: raw.into(),
        parse_warnings: vec![],
        content_sha256: sha.clone(),
        origin: "llm_director".into(),
        edited_by_user: false,
        source_anchor: ProductionSourceAnchor {
            source_kind: "imported_script".into(),
            commission_rev: comm.revision,
            commission_hash: comm.commission_hash.clone(),
            selection_id: None,
            selection_content_sha256: None,
            brief_rev: None,
            brief_hash: None,
            script_rev: Some(sc.script_rev),
            script_content_sha256: Some(sc.content_sha256),
        },
        parent_storyboard_rev: None,
        note: None,
        created_at: "2027-01-01T00:00:00Z".into(),
        stale_branch: false,
        stale_reason: None,
        telemetry: None,
    };
    assert!(doc.lint_warnings.iter().all(|w| w.code != "voice_only_in_visual_refs" && w.code != "unresolved_core_asset_key"));
    assert_eq!(doc.reference_mode(), StoryboardReferenceMode::Explicit);
    assert!(doc.find_core_asset("tinman-wheeled", Some("带右脚滑轮")).is_some());
    assert!(doc.find_core_asset("tinman-wheeled", Some("拆轮后无滑轮")).is_none());

    let intents = doc.resolve_shot_ref_intents();
    assert!(intents[0].explicitly_no_visual_refs);
    assert!(!intents[1].explicitly_no_visual_refs);
    assert_eq!(intents[1].explicit_asset_refs, vec!["@drama{ip-bus-01:定制黄巴士}".to_string()]);
    assert_eq!(intents[1].visual_refs.len(), 2);

    atomic_write_json(&prod_root(&proj_dir).join("storyboards").join("rev_0001.json"), &serde_json::to_value(&doc).unwrap()).unwrap();
    atomic_write_json(
        &prod_root(&proj_dir).join("manifest.json"),
        &serde_json::to_value(&ProductionManifest {
            schema_version: "nw-short-film-prod/1.0".into(),
            active_script_rev: Some(1),
            active_storyboard_rev: Some(1),
            updated_at: "2027-01-01T00:00:00Z".into(),
        })
        .unwrap(),
    )
    .unwrap();

    // 旧前端不传 core_assets 保存手改时，自动保留已有 core_assets 不丢失
    let saved = save_film_storyboard(
        &ws,
        SaveFilmStoryboardInput {
            slug: "sf_refs".into(),
            title: doc.title.clone(),
            director_plan: doc.director_plan.clone(),
            core_assets: None,
            shots: doc.shots.clone(),
            guard: ProductionRevisionGuard { expected_rev: 1, expected_content_sha256: sha },
            note: Some("仅改备注".into()),
        },
    )
    .unwrap();
    assert_eq!(saved.active_storyboard.as_ref().unwrap().core_assets.as_ref().unwrap().len(), 2);

    // 篡改磁盘 coreAssets 触发严格 SHA-256 拒绝
    let p = prod_root(&proj_dir).join("storyboards").join("rev_0002.json");
    let bad = fs::read_to_string(&p).unwrap().replace("车底纸条", "被篡改纸条");
    fs::write(&p, bad).unwrap();
    assert!(read_storyboard_rev_strict(&proj_dir, 2).is_err());

    // 0ms 校验检出仅发声进视觉参考与悬空 assetKey
    let mut bad_shot = doc.shots[0].clone();
    bad_shot.reference_intent = Some(FilmShotReferenceIntent {
        visual_refs: vec![
            FilmShotVisualRef { asset_key: "车站广播".into(), state_label: None, role: "subject".into(), required: true, reason: None },
            FilmShotVisualRef { asset_key: "missing-key".into(), state_label: None, role: "key_prop".into(), required: true, reason: None },
        ],
        no_visual_refs_needed: false,
        voice_only_speakers: vec!["车站广播".into()],
        voice_ref_speakers: vec![],
        set_dressing: vec![],
        space_group: None,
        state_transition: None,
    });
    let lints = lint_storyboard_full(&[bad_shot], Some(&[FilmCoreAsset { asset_key: "ok".into(), kind: "prop".into(), name: "ok".into(), importance: "core_continuity".into(), ..Default::default() }]), &comm);
    assert!(lints.iter().any(|w| w.code == "voice_only_in_visual_refs"));
    assert!(lints.iter().any(|w| w.code == "unresolved_core_asset_key"));

    clean_ws(&ws);
}
