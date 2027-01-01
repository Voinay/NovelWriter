//! 通用资产身份兼容离线回归：同键多态合法接纳、保留原始 core_index、缺失/未知态拒绝、六类非法重复拦截与 find_core_asset 对齐。

use super::prod_lint::lint_storyboard_full;
use super::prod_ref_resolve::{
    classify_core_key_groups, resolve_storyboard_visual_refs, resolve_visual_ref,
    CoreKeyGroupKind, ResolvedVisualRef, VisualRefErrorKind,
};
use super::prod_refs::{FilmCoreAsset, FilmShotReferenceIntent, FilmShotVisualRef};
use super::prod_types::{
    compute_asset_roster, compute_total_duration_sec, storyboard_content_sha256_with_assets,
    FilmStoryboardShot, ProductionSourceAnchor, ShortFilmStoryboardRevision,
};
use super::tests::{clean_ws, init_basic, temp_ws};

fn core(key: &str, kind: &str, name: &str, state: Option<&str>, imp: &str, ext: Option<&str>) -> FilmCoreAsset {
    FilmCoreAsset {
        asset_key: key.into(),
        kind: kind.into(),
        name: name.into(),
        state_label: state.map(String::from),
        importance: imp.into(),
        visual_summary: Some(format!("{name} 说明")),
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

fn shot(num: u32, refs: Vec<FilmShotVisualRef>, asset_refs: Vec<&str>) -> FilmStoryboardShot {
    FilmStoryboardShot {
        shot_id: format!("S{num:02}"),
        shot_number: num,
        scene_heading: "内景·测试空间·日".into(),
        start_sec: (num - 1) as f64 * 5.0,
        end_sec: num as f64 * 5.0,
        duration_sec: 5.0,
        shot_size: "中景".into(),
        camera_movement: "固定".into(),
        visual_action: "动作测试。".into(),
        asset_refs: asset_refs.into_iter().map(String::from).collect(),
        reference_intent: Some(FilmShotReferenceIntent { visual_refs: refs, ..Default::default() }),
        ..Default::default()
    }
}

fn dummy_board(assets: Vec<FilmCoreAsset>, shots: Vec<FilmStoryboardShot>) -> ShortFilmStoryboardRevision {
    ShortFilmStoryboardRevision {
        storyboard_rev: 1,
        title: "测试".into(),
        director_plan: "方案".into(),
        total_duration_sec: compute_total_duration_sec(&shots),
        asset_roster: compute_asset_roster(&shots),
        content_sha256: storyboard_content_sha256_with_assets("测试", "方案", &shots, Some(&assets)),
        core_assets: Some(assets),
        shots,
        raw_text: "{}".into(),
        parse_warnings: vec![],
        lint_warnings: vec![],
        origin: "llm_director".into(),
        edited_by_user: false,
        source_anchor: ProductionSourceAnchor {
            source_kind: "imported_script".into(),
            commission_rev: 1,
            commission_hash: "h".into(),
            selection_id: None,
            selection_content_sha256: None,
            brief_rev: None,
            brief_hash: None,
            script_rev: Some(1),
            script_content_sha256: Some("s".into()),
        },
        parent_storyboard_rev: None,
        note: None,
        created_at: "2027-01-01T00:00:00Z".into(),
        stale_branch: false,
        stale_reason: None,
        telemetry: None,
    }
}

#[test]
fn valid_shared_key_multi_state_preserves_core_index_and_supports_dual_state_warning() {
    let ws = temp_ws("p2-shared-valid");
    let comm = init_basic(&ws, "sf_shared", None).latest_commission.unwrap();
    let assets = vec![
        core("char-lin", "character", "林婶", None, "core_continuity", None),
        core("prop-bowl", "prop", "素面青瓷茶碗", Some("碎裂四片缺角态"), "core_continuity", None),
        core(" prop-bowl ", "prop", "素面青瓷茶碗", Some("生漆初合灰补态"), "core_continuity", None),
        core("prop-bowl", "prop", "素面青瓷茶碗", Some("金缮银杏叶完成态"), "single_shot_key", None),
    ];
    let shots = vec![
        shot(1, vec![vref("char-lin", None, true), vref("prop-bowl", Some("碎裂四片缺角态"), true)], vec![]),
        shot(2, vec![vref("prop-bowl", Some("生漆初合灰补态"), false)], vec![]),
        // 单镜绑定同键多态两张卡：应保留原始 core_index 2 与 3，并发出非阻塞双态提醒
        shot(3, vec![vref("prop-bowl", Some("生漆初合灰补态"), true), vref("prop-bowl", Some("金缮银杏叶完成态"), false)], vec![]),
    ];
    let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
    assert!(audit.duplicate_core_keys.is_empty());
    assert!(audit.errors.is_empty());
    assert!(matches!(
        audit.key_groups.get("prop-bowl"),
        Some(CoreKeyGroupKind::SharedKeyMultiState(pairs)) if pairs.len() == 3 && pairs[0].0 == 1 && pairs[1].0 == 2 && pairs[2].0 == 3
    ));
    assert!(matches!(&audit.shots[0].items[1], ResolvedVisualRef::ExactCore { core_index: 1, required: true, .. }));
    assert!(matches!(&audit.shots[1].items[0], ResolvedVisualRef::ExactCore { core_index: 2, required: false, .. }));
    // core_index 3 的 importance=single_shot_key 仍自动提升 required=true
    assert!(matches!(&audit.shots[2].items[1], ResolvedVisualRef::ExactCore { core_index: 3, required: true, .. }));
    assert_eq!(audit.dual_states.len(), 1);
    assert_eq!(audit.dual_states[0].shot_number, 3);

    let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
    assert!(lints.iter().all(|w| w.severity != "error"));
    assert_eq!(lints.iter().filter(|w| w.code == "dual_state_in_single_shot" && w.severity == "warning").count(), 1);

    // 单条 resolve_visual_ref 同样精确定位原始 core_index
    let single = resolve_visual_ref(&assets, &shots[1], &vref("prop-bowl", Some("生漆初合灰补态"), false));
    assert!(matches!(single, ResolvedVisualRef::ExactCore { core_index: 2, required: false, .. }));

    // find_core_asset 对齐：精确状态命中，缺失或未知状态绝不静默返回首卡
    let board = dummy_board(assets, shots);
    assert_eq!(board.find_core_asset("prop-bowl", Some("生漆初合灰补态")).unwrap().state_label.as_deref(), Some("生漆初合灰补态"));
    assert!(board.find_core_asset("prop-bowl", None).is_none());
    assert!(board.find_core_asset("prop-bowl", Some("不存在态")).is_none());
    clean_ws(&ws);
}

#[test]
fn shared_key_missing_or_unknown_state_rejects_with_candidates() {
    let ws = temp_ws("p2-shared-miss");
    let comm = init_basic(&ws, "sf_miss", None).latest_commission.unwrap();
    let assets = vec![
        core("loc-studio", "location", "37层工作室", Some("harsh_fluorescent"), "core_continuity", None),
        core("loc-studio", "location", "37层工作室", Some("blackout"), "core_continuity", None),
        core("loc-studio", "location", "37层工作室", Some("warm_m12_lit"), "core_continuity", None),
    ];
    let shots = vec![
        shot(1, vec![vref("loc-studio", None, true)], vec![]),
        shot(2, vec![vref("loc-studio", Some("daylight"), true)], vec![]),
    ];
    let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
    assert!(audit.duplicate_core_keys.is_empty());
    assert_eq!(audit.errors.len(), 2);
    for err in &audit.errors {
        assert_eq!(err.kind, VisualRefErrorKind::MultiStateAmbiguity);
        assert_eq!(err.available_candidates.len(), 3);
    }
    let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
    assert_eq!(lints.iter().filter(|w| w.code == "multi_state_ambiguity" && w.severity == "error").count(), 2);
    clean_ws(&ws);
}

#[test]
fn rejects_invalid_shared_key_variants_without_silent_fallback() {
    let ws = temp_ws("p2-shared-invalid");
    let comm = init_basic(&ws, "sf_inv", None).latest_commission.unwrap();

    // 各种无法用状态消歧的定义和外部直绑。
    let cases: Vec<(&str, Vec<FilmCoreAsset>, Vec<FilmStoryboardShot>)> = vec![
        ("dup_same_state", vec![
            core("k1", "prop", "茶碗", Some("态A"), "core_continuity", None),
            core("k1", "prop", "茶碗", Some("态A"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k1", Some("态A"), true)], vec![])]),
        ("missing_state", vec![
            core("k2", "prop", "茶碗", None, "core_continuity", None),
            core("k2", "prop", "茶碗", Some("态B"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k2", Some("态B"), true)], vec![])]),
        ("diff_name", vec![
            core("k3", "prop", "茶碗甲", Some("态A"), "core_continuity", None),
            core("k3", "prop", "茶碗乙", Some("态B"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k3", Some("态A"), true)], vec![])]),
        ("diff_kind", vec![
            core("k4", "prop", "工作室", Some("态A"), "core_continuity", None),
            core("k4", "location", "工作室", Some("态B"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k4", Some("态A"), true)], vec![])]),
        ("external_ref", vec![
            core("k5", "character", "主角", Some("常态"), "core_continuity", Some("char-ip-01")),
            core("k5", "character", "主角", Some("雨衣"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k5", Some("常态"), true)], vec![])]),
        ("explicit_binding", vec![
            core("k6", "prop", "船票", Some("正面"), "explicit_binding", None),
            core("k6", "prop", "船票", Some("背面"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k6", Some("正面"), true)], vec![])]),
        ("direct_token_as_shared_key", vec![
            core("@drama{p:扇}", "prop", "扇", Some("开"), "core_continuity", None),
            core("@drama{p:扇}", "prop", "扇", Some("合"), "core_continuity", None),
        ], vec![shot(1, vec![vref("@drama{p:扇}", Some("开"), true)], vec![])]),
        ("bare_asset_ref", vec![
            core("k7", "prop", "船票", Some("正面"), "core_continuity", None),
            core("k7", "prop", "船票", Some("背面"), "core_continuity", None),
        ], vec![shot(1, vec![vref("k7", Some("正面"), true)], vec!["k7"])]),
    ];

    for (label, assets, shots) in cases {
        let key = assets[0].asset_key.clone();
        let groups = classify_core_key_groups(&assets, &shots);
        assert!(matches!(groups.get(&key), Some(CoreKeyGroupKind::InvalidDuplicate { .. })), "case {label} must reject");
        let audit = resolve_storyboard_visual_refs(&shots, Some(&assets));
        assert_eq!(audit.duplicate_core_keys, vec![key.clone()], "case {label} duplicate_core_keys");
        assert_eq!(audit.errors[0].kind, VisualRefErrorKind::DuplicateCoreAssetKey, "case {label} error kind");
        let lints = lint_storyboard_full(&shots, Some(&assets), &comm);
        assert!(lints.iter().any(|w| w.code == "duplicate_core_asset_key" && w.severity == "error"), "case {label} lint");
        let board = dummy_board(assets, shots);
        assert!(board.find_core_asset(&key, Some("态A")).is_none(), "case {label} find_core_asset");
        assert!(board.find_core_asset(&key, Some("正面")).is_none(), "case {label} find_core_asset front");
    }
    clean_ws(&ws);
}
