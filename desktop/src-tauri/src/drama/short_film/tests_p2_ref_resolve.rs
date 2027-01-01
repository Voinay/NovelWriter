//! P2 导演自主选材与统一引用解析离线回归：单卡动态状态、严格防静默回母卡、双态同镜提示、画外声消噪与导演技法护栏。

use crate::novel::skills_parser::collect_all_skills;

use super::creative_context::apply_skills_for_role;
use super::prod_lint::lint_storyboard_full;
use super::prod_prompts::build_director_system_prompt;
use super::prod_ref_resolve::{
    resolve_storyboard_visual_refs, ResolvedVisualRef, VisualRefErrorKind,
};
use super::prod_refs::{FilmCoreAsset, FilmShotReferenceIntent, FilmShotVisualRef};
use super::prod_types::{FilmShotDialogueLine, FilmStoryboardShot, ShortFilmSkillRole};
use super::tests::{clean_ws, init_basic, temp_ws};

fn make_shot(num: u32, start: f64, end: f64, refs: Vec<FilmShotVisualRef>) -> FilmStoryboardShot {
    FilmStoryboardShot {
        shot_id: format!("S{num:02}"),
        shot_number: num,
        scene_heading: "外景·老印刷厂后院雨棚·夜".into(),
        start_sec: start,
        end_sec: end,
        duration_sec: end - start,
        shot_size: "中景".into(),
        camera_movement: "固定".into(),
        visual_action: "人物围绕桌面修补台扇。".into(),
        reference_intent: Some(FilmShotReferenceIntent {
            visual_refs: refs,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn core(key: &str, kind: &str, name: &str, state: Option<&str>, imp: &str, ext: Option<&str>) -> FilmCoreAsset {
    FilmCoreAsset {
        asset_key: key.into(),
        kind: kind.into(),
        name: name.into(),
        state_label: state.map(String::from),
        importance: imp.into(),
        visual_summary: Some(format!("{name} 视觉说明")),
        bundled_details: vec![],
        existing_asset_ref: ext.map(String::from),
    }
}

fn vref(key: &str, state: Option<&str>, required: bool) -> FilmShotVisualRef {
    FilmShotVisualRef {
        asset_key: key.into(),
        state_label: state.map(String::from),
        role: "key_prop".into(),
        required,
        reason: None,
    }
}

#[test]
fn single_base_card_keeps_dynamic_shot_state_without_minting_extra_cards() {
    let ws = temp_ws("p2-dynamic-state");
    let comm = init_basic(&ws, "sf_dyn", None).latest_commission.unwrap();
    let assets = vec![
        core("fan", "prop", "老式铁壳台扇", None, "core_continuity", None),
        core("pot", "prop", "旧电热锅", None, "core_continuity", None),
        core("stop-tag", "prop", "安全报废建议条", None, "single_shot_key", None),
    ];
    let shots = vec![
        make_shot(1, 0.0, 6.0, vec![vref("fan", Some("合盖、停转"), true)]),
        make_shot(2, 6.0, 12.0, vec![vref("fan", Some("开盖、断电"), false), vref("pot", Some("贴条后"), true), vref("stop-tag", None, false)]),
    ];

    let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
    assert!(audit.errors.is_empty());
    assert!(audit.dual_states.is_empty());
    assert!(matches!(
        &audit.shots[0].items[0],
        ResolvedVisualRef::BaseCardWithDynamicState { asset, dynamic_state, required: true, .. }
            if asset.asset_key == "fan" && dynamic_state == "合盖、停转"
    ));
    // single_shot_key 自动视同必选；普通 core_continuity 保留 required=false
    assert!(matches!(
        &audit.shots[1].items[0],
        ResolvedVisualRef::BaseCardWithDynamicState { asset, dynamic_state, required: false, .. }
            if asset.asset_key == "fan" && dynamic_state == "开盖、断电"
    ));
    assert!(matches!(
        &audit.shots[1].items[2],
        ResolvedVisualRef::ExactCore { asset, required: true, .. } if asset.asset_key == "stop-tag"
    ));

    let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
    assert!(lints.iter().all(|w| w.severity != "error"));
    assert_eq!(lints.iter().filter(|w| w.code == "dynamic_shot_state_on_base_card").count(), 3);
    clean_ws(&ws);
}

#[test]
fn bound_locked_and_multi_state_mismatches_never_fallback_and_collect_all_errors() {
    let ws = temp_ws("p2-strict-no-fallback");
    let comm = init_basic(&ws, "sf_strict", None).latest_commission.unwrap();
    let assets = vec![
        core("bus-missing", "prop", "黄色玩具巴士", Some("缺右后轮"), "core_continuity", None),
        core("bus-fixed", "prop", "黄色玩具巴士", Some("装上铁轮"), "core_continuity", None),
        core("hero-ip", "character", "林小满", None, "explicit_binding", Some("char-ip-001")),
        core("fan-base", "prop", "老式铁壳台扇", None, "core_continuity", None),
        core("fan-open", "prop", "老式铁壳台扇", Some("开盖拆底"), "core_continuity", None),
        core("dup-k", "prop", "重复物A", None, "core_continuity", None),
        core("dup-k", "prop", "重复物B", None, "core_continuity", None),
    ];
    let shots = vec![
        // S01: 已锁形态卡请求不同状态 -> LockedStateMismatch（严禁静默当缺轮卡用）
        make_shot(1, 0.0, 5.0, vec![vref("bus-missing", Some("装上铁轮"), true)]),
        // S02: 已绑定外部资产请求未声明状态 -> BoundAssetStateMismatch（严禁静默回母卡）
        make_shot(2, 5.0, 10.0, vec![vref("hero-ip", Some("雨衣版"), true)]),
        // S03: 多态家族基卡请求未登记新状态 + 按名称无状态歧义 -> 两条 MultiStateAmbiguity
        make_shot(3, 10.0, 15.0, vec![vref("fan-base", Some("合盖运行"), true), vref("老式铁壳台扇", None, true)]),
        // S04: 重复键 + 直引 @drama token + 未声明键
        make_shot(4, 15.0, 20.0, vec![
            vref("dup-k", None, true),
            vref("@drama{prop-ip-99:旧怀表}", None, true),
            vref("ghost-prop", None, true),
        ]),
    ];

    let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
    assert_eq!(audit.duplicate_core_keys, vec!["dup-k".to_string()]);
    // 一次性收集全部 6 条错误，绝不在第一镜短路
    assert_eq!(audit.errors.len(), 6);
    assert_eq!(audit.errors[0].kind, VisualRefErrorKind::LockedStateMismatch);
    assert_eq!(audit.errors[0].available_candidates.len(), 2);
    assert_eq!(audit.errors[1].kind, VisualRefErrorKind::BoundAssetStateMismatch);
    assert_eq!(audit.errors[2].kind, VisualRefErrorKind::MultiStateAmbiguity);
    assert_eq!(audit.errors[2].available_candidates.len(), 2);
    assert_eq!(audit.errors[3].kind, VisualRefErrorKind::MultiStateAmbiguity);
    assert_eq!(audit.errors[4].kind, VisualRefErrorKind::DuplicateCoreAssetKey);
    assert_eq!(audit.errors[5].kind, VisualRefErrorKind::NotDeclaredInCoreAssets);
    assert!(matches!(&audit.shots[3].items[1], ResolvedVisualRef::DirectDramaToken { token, .. } if token == "@drama{prop-ip-99:旧怀表}"));

    let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
    assert!(lints.iter().any(|w| w.code == "locked_state_mismatch" && w.severity == "error" && w.shot_number == Some(1)));
    assert!(lints.iter().any(|w| w.code == "bound_asset_state_mismatch" && w.severity == "error" && w.shot_number == Some(2)));
    assert_eq!(lints.iter().filter(|w| w.code == "multi_state_ambiguity" && w.severity == "error" && w.shot_number == Some(3)).count(), 2);
    assert!(lints.iter().any(|w| w.code == "duplicate_core_asset_key" && w.severity == "error"));
    assert!(lints.iter().any(|w| w.code == "unresolved_core_asset_key" && w.shot_number == Some(4)));
    clean_ws(&ws);
}

#[test]
fn dual_state_in_single_shot_warns_without_blocking_and_dedupes_same_card() {
    let ws = temp_ws("p2-dual-state");
    let comm = init_basic(&ws, "sf_dual", None).latest_commission.unwrap();
    let assets = vec![
        core("iron-w", "character", "小铁人", Some("右踝有滑轮"), "core_continuity", None),
        core("iron-b", "character", "小铁人", Some("右踝无滑轮"), "core_continuity", None),
        core("bus-b", "prop", "黄色玩具巴士", Some("缺右后轮"), "core_continuity", None),
        core("bus-f", "prop", "黄色玩具巴士", Some("装上铁轮"), "core_continuity", None),
    ];
    let shots = vec![
        make_shot(1, 0.0, 8.0, vec![
            vref("iron-w", Some("右踝有滑轮"), true),
            vref("iron-b", Some("右踝无滑轮"), true),
            vref("bus-b", Some("缺右后轮"), true),
            vref("bus-f", Some("装上铁轮"), true),
        ]),
        // 重复引用同一张卡不算双态
        make_shot(2, 8.0, 12.0, vec![vref("iron-b", None, true), vref("iron-b", Some("右踝无滑轮"), true)]),
    ];

    let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
    assert!(audit.errors.is_empty());
    assert_eq!(audit.dual_states.len(), 2);
    assert_eq!(audit.shots[0].dual_states.len(), 2);
    assert!(audit.shots[1].dual_states.is_empty());

    let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
    assert!(lints.iter().all(|w| w.severity != "error"));
    assert_eq!(lints.iter().filter(|w| w.code == "dual_state_in_single_shot" && w.severity == "warning").count(), 2);
    clean_ws(&ws);
}

#[test]
fn off_screen_dialogue_and_partial_body_character_tags_do_not_false_positive() {
    let ws = temp_ws("p2-offscreen-lint");
    let comm = init_basic(&ws, "sf_spk", None).latest_commission.unwrap();

    let mut s1 = make_shot(1, 0.0, 6.0, vec![]);
    s1.characters = vec!["邻桌街坊（手部）".into(), "周师傅（手部）".into()];
    s1.dialogue = vec![
        FilmShotDialogueLine { speaker: "邻桌街坊".into(), line: "水壶试一下啊！".into(), vocal_note: None, delivery: Some("off_screen".into()) },
        FilmShotDialogueLine { speaker: "试机志愿者".into(), line: "吹风机还开着呢。".into(), vocal_note: None, delivery: Some("off_screen".into()) },
        FilmShotDialogueLine { speaker: "周师傅".into(), line: "面能换一锅煮。".into(), vocal_note: None, delivery: Some("on_screen".into()) },
    ];
    let mut s2 = make_shot(2, 6.0, 11.0, vec![]);
    s2.characters = vec!["阿哲".into()];
    s2.dialogue = vec![
        FilmShotDialogueLine { speaker: "李阿姨".into(), line: "这锅能修吗？".into(), vocal_note: None, delivery: Some("on_screen".into()) },
    ];

    let lints = lint_storyboard_full(&[s1, s2], None, &comm);
    let spk_warns: Vec<_> = lints.iter().filter(|w| w.code == "speaker_not_in_characters").collect();
    assert_eq!(spk_warns.len(), 1);
    assert_eq!(spk_warns[0].shot_number, Some(2));
    assert!(spk_warns[0].message.contains("李阿姨"));
    clean_ws(&ws);
}

#[test]
fn director_prompt_is_neutral_and_director_skill_guardrail_keeps_source_untouched() {
    let ws = temp_ws("p2-prompt-skill");
    let mut comm = init_basic(&ws, "sf_dir_skill", None).latest_commission.unwrap();

    let sys = build_director_system_prompt(&comm).unwrap();
    assert!(!sys.contains("bus-missing-wheel"));
    assert!(sys.contains("char-a / prop-main"));
    assert!(sys.contains("required=true") && sys.contains("required=false"));
    assert!(sys.contains("不要强塞台词或口播"));

    // 针对真实内置视觉节拍技法，确认导演注入时加护栏且剥离下游视频模型方言段，同时通用 Skill 原文保持完整未改
    let raw_skill = collect_all_skills(&ws)
        .into_iter()
        .find(|s| s.id == "visual-storytelling-beats")
        .expect("visual-storytelling-beats must exist in bundled skills");
    assert!(raw_skill.body.contains("尊重目标视频模型原生方言"));
    comm.enabled_skill_ids = vec!["visual-storytelling-beats".into(), "dialogue-subtext".into()];

    let base_payload = r#"{"用户原话":"无对白小片"}"#.to_string();
    let (dir_payload, dir_manifest) =
        apply_skills_for_role(&ws, &comm, ShortFilmSkillRole::Director, base_payload.clone(), true);
    assert_eq!(dir_manifest.injected_ids, vec!["visual-storytelling-beats".to_string()]);
    assert!(dir_payload.contains("导演参考方法（优先级低于原始委托与原剧本的声音/留白设计"));
    assert!(dir_payload.contains("物理因果四环"));
    assert!(!dir_payload.contains("尊重目标视频模型原生方言"));
    assert!(!dir_payload.contains("HappyWan"));
    assert!(!dir_payload.contains("必须在画面特写与同期台词"));
    assert!(!dir_payload.contains("15 秒"));
    assert!(raw_skill.body.contains("必须在画面特写与同期台词"));

    // 编剧岗位仍保持原有字段名，不受导演专属处理影响
    let (writer_payload, writer_manifest) =
        apply_skills_for_role(&ws, &comm, ShortFilmSkillRole::Writer, base_payload, false);
    assert_eq!(writer_manifest.injected_ids, vec!["dialogue-subtext".to_string()]);
    assert!(writer_payload.contains("作者参考方法"));
    clean_ws(&ws);
}

#[test]
fn missing_key_in_a_declared_selection_reaches_the_shared_check() {
    let mut shot = make_shot(1, 0., 4., vec![]);
    shot.reference_intent = super::prod_parser_refs::parse_shot_reference_intent(&serde_json::json!({
        "referenceIntent": {"visualRefs": [{"assetKey": " ", "stateLabel": "换装"}]}
    }));
    let audit = resolve_storyboard_visual_refs(&[shot], None);
    assert_eq!(audit.errors[0].kind, VisualRefErrorKind::EmptyAssetKey);
}
