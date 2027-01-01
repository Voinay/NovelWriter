//! 短片版本守卫、乐观锁、延迟分支、旧批次禁采纳/禁推荐与损坏恢复离线单测（AC-004 至 AC-005）。

use std::fs;

use super::store::{
    get_short_film_workspace, read_batch_strict, read_latest_commission_strict,
    save_commission_revision, SaveShortFilmCommissionInput,
};
use super::store_async::persist_generated_batch_locked;
use super::store_mutations::{
    ensure_batch_matches_latest_commission, import_source_draft, update_candidate_draft,
    ImportShortFilmSourceInput, UpdateShortFilmCandidateInput,
};
use super::store_selection::{
    restore_short_film_version, revoke_short_film_selection, select_short_film_source,
    RestoreShortFilmVersionInput, SelectShortFilmSourceInput,
};
use super::tests::{clean_ws, init_basic, temp_ws};
use super::{
    candidate_content_sha256, ShortFilmAuthScope, ShortFilmCallTelemetry, ShortFilmCandidate,
    ShortFilmMatchGuard, ShortFilmPitchMode,
};

#[test]
fn ac004_version_guards_stale_branch_old_batch_block_and_restore() {
    let ws = temp_ws("ac004");
    let st1 = init_basic(&ws, "sf_guard", None);
    let comm1 = st1.latest_commission.clone().unwrap();

    // 1. expectedCommissionRev 校验 + 0 调用导入
    assert!(import_source_draft(
        &ws,
        ImportShortFilmSourceInput {
            slug: "sf_guard".into(),
            expected_commission_rev: Some(9),
            working_title: None,
            idea_line: None,
            synopsis: "测试".into(),
            source_note: None,
            select_immediately: false,
        }
    )
    .is_err());
    let imported = import_source_draft(
        &ws,
        ImportShortFilmSourceInput {
            slug: "sf_guard".into(),
            expected_commission_rev: Some(1),
            working_title: Some("慢两分钟".into()),
            idea_line: Some("外公修好慢两分钟的表".into()),
            synopsis: "原版梗概第一稿。".into(),
            source_note: Some("亲历原稿".into()),
            select_immediately: false,
        }
    )
    .unwrap();
    let batch1 = imported.active_batch.clone().unwrap();
    let cand1 = &batch1.candidates[0];
    let guard1 = ShortFilmMatchGuard {
        expected_batch_id: batch1.batch_id.clone(),
        expected_candidate_rev: cand1.candidate_rev,
        expected_content_sha256: cand1.content_sha256.clone(),
    };

    // 2. 手改候选递增 rev 并支持恢复历史 rev 1
    let edited = update_candidate_draft(
        &ws,
        UpdateShortFilmCandidateInput {
            slug: "sf_guard".into(),
            batch_id: batch1.batch_id.clone(),
            candidate_id: cand1.candidate_id.clone(),
            working_title: Some("慢两分钟".into()),
            idea_line: Some("外公修好慢两分钟的表".into()),
            synopsis: "手改后的第二稿。".into(),
            guard: guard1.clone(),
            edit_note: Some("收紧结尾".into()),
        },
    )
    .unwrap();
    assert!(update_candidate_draft(
        &ws,
        UpdateShortFilmCandidateInput {
            slug: "sf_guard".into(),
            batch_id: batch1.batch_id.clone(),
            candidate_id: cand1.candidate_id.clone(),
            working_title: None,
            idea_line: None,
            synopsis: "冲突覆盖".into(),
            guard: guard1,
            edit_note: None,
        },
    )
    .is_err());
    let cand2 = &edited.active_batch.as_ref().unwrap().candidates[0];
    let guard2 = ShortFilmMatchGuard {
        expected_batch_id: batch1.batch_id.clone(),
        expected_candidate_rev: cand2.candidate_rev,
        expected_content_sha256: cand2.content_sha256.clone(),
    };
    let restored = restore_short_film_version(
        &ws,
        RestoreShortFilmVersionInput {
            slug: "sf_guard".into(),
            target_kind: "candidate_rev".into(),
            batch_id: batch1.batch_id.clone(),
            candidate_id: Some(cand2.candidate_id.clone()),
            target_candidate_rev: Some(1),
            guard: Some(guard2),
        },
    )
    .unwrap();
    let cand3 = &restored.active_batch.as_ref().unwrap().candidates[0];
    assert_eq!(cand3.candidate_rev, 3);
    assert_eq!(cand3.synopsis, "原版梗概第一稿。");
    assert_eq!(cand3.revisions.len(), 3);

    // 3. 选定与 expectedSelectionId 防错撤
    let guard3 = ShortFilmMatchGuard {
        expected_batch_id: batch1.batch_id.clone(),
        expected_candidate_rev: cand3.candidate_rev,
        expected_content_sha256: cand3.content_sha256.clone(),
    };
    let selected = select_short_film_source(
        &ws,
        SelectShortFilmSourceInput {
            slug: "sf_guard".into(),
            batch_id: batch1.batch_id.clone(),
            candidate_id: cand3.candidate_id.clone(),
            guard: guard3.clone(),
            note: Some("先用这版".into()),
        },
    )
    .unwrap();
    let sel_id = selected.current_selection.as_ref().unwrap().selection_id.clone();
    assert!(revoke_short_film_selection(&ws, "sf_guard", "误撤", Some("sfsel-wrong")).is_err());
    let revoked = revoke_short_film_selection(&ws, "sf_guard", "改方向", Some(&sel_id)).unwrap();
    assert!(revoked.current_selection.as_ref().unwrap().revoked);

    // 4. 委托升至 rev 2 后：延迟返回的 rev 1 生成批次落入 stale_branch，且切回旧批次禁止推荐和采纳
    let _ = save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "sf_guard".into(),
            expected_rev: 1,
            title: None,
            raw_request: "更新委托至 rev 2".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 90,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: None,
            sync_latest_brief: false,
            expected_brief_rev: None,
        },
    )
    .unwrap();
    let pdir = ws.join("projects").join("sf_guard");
    let delayed = persist_generated_batch_locked(
        &pdir,
        "sf_guard",
        &comm1,
        Some(&batch1.batch_id),
        ShortFilmPitchMode::SingleFast,
        vec![ShortFilmCandidate {
            candidate_id: "cand-1".into(),
            slot_label: "方案一".into(),
            working_title: None,
            idea_line: Some("迟到创意".into()),
            synopsis: "迟到梗概".into(),
            raw_text: "迟到梗概".into(),
            candidate_rev: 1,
            content_sha256: candidate_content_sha256(None, Some("迟到创意"), "迟到梗概"),
            edited_by_user: false,
            check_findings: vec![],
            revisions: vec![],
        }],
        vec![],
        ShortFilmCallTelemetry {
            skill_manifest: None,
            step: "test".into(),
            slot: "reasoning".into(),
            model: "mock".into(),
            provider: "mock".into(),
            protocol: "mock".into(),
            requested_thinking: "high".into(),
            reported_reasoning_tokens: None,
            reasoning_tier_verified: false,
            elapsed_sec: 1.0,
            usage_present: false,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: None,
        },
    )
    .unwrap();
    assert!(delayed.last_branch_batch_id.is_some());
    assert_eq!(delayed.active_batch.as_ref().unwrap().batch_id, batch1.batch_id);

    // 切回旧批次仅允许查看，禁止推荐或采纳
    let switched = restore_short_film_version(
        &ws,
        RestoreShortFilmVersionInput {
            slug: "sf_guard".into(),
            target_kind: "batch".into(),
            batch_id: batch1.batch_id.clone(),
            candidate_id: None,
            target_candidate_rev: None,
            guard: None,
        },
    )
    .unwrap();
    assert!(switched.last_notice.as_deref().unwrap_or("").contains("仅供查看"));
    let latest_comm = read_latest_commission_strict(&pdir).unwrap().unwrap();
    let old_b = read_batch_strict(&pdir, &batch1.batch_id).unwrap().unwrap();
    assert!(ensure_batch_matches_latest_commission(&old_b, &latest_comm, "发起匿名推荐").is_err());
    assert!(select_short_film_source(
        &ws,
        SelectShortFilmSourceInput {
            slug: "sf_guard".into(),
            batch_id: batch1.batch_id,
            candidate_id: cand3.candidate_id.clone(),
            guard: guard3,
            note: None,
        },
    )
    .is_err());

    // 5. 故障注入：损坏 project.json 拒绝当空项目覆盖
    fs::write(pdir.join("project.json"), "{broken_json").unwrap();
    assert!(get_short_film_workspace(&ws, "sf_guard").is_err());
    clean_ws(&ws);
}

#[test]
fn ac005_existing_ip_story_open_and_delayed_recommendation_staleness() {
    use super::store_async::persist_recommendation_locked;
    use super::store_init::{open_short_film_project, OpenShortFilmProjectInput};
    use super::{RecommendationRecord, ShortFilmRecommendMode, ShortFilmVerdictKind};
    use crate::novel::storage::atomic_write_json;
    use serde_json::json;

    let ws = temp_ws("ac005");
    let pdir = ws.join("projects").join("existing_ip");
    fs::create_dir_all(pdir.join("chapters")).unwrap();
    atomic_write_json(
        &pdir.join("project.json"),
        &json!({"slug": "existing_ip", "project_mode": "ip_story", "workflow_state": "approved", "episode_idea": "旧灵感"}),
    )
    .unwrap();
    atomic_write_json(&pdir.join("story_bible.json"), &json!({"series_title": "旧作", "project_mode": "ip_story"})).unwrap();
    fs::write(pdir.join("chapters/ch_001.md"), "# 第1集\n原有章节正文").unwrap();
    let ch_before = fs::read(pdir.join("chapters/ch_001.md")).unwrap();
    let meta_before = fs::read(pdir.join("project.json")).unwrap();

    // 打开已有 ip_story：不写假 Brief、不改旧章节、不改 project.json
    let opened = open_short_film_project(
        &ws,
        OpenShortFilmProjectInput {
            slug: "existing_ip".into(),
            expected_brief_rev: None,
            auth_scope: Some(ShortFilmAuthScope::Limited),
            raw_request_override: None,
            materials: vec![],
            delivery_goal: None,
        },
    )
    .unwrap();
    assert!(opened.enabled);
    assert!(!pdir.join("state/brief").exists());
    assert_eq!(fs::read(pdir.join("chapters/ch_001.md")).unwrap(), ch_before);
    assert_eq!(fs::read(pdir.join("project.json")).unwrap(), meta_before);

    // 模拟推荐进行中候选被手改 → 延迟返回的推荐自动标 stale_after_edit=true 且绝不自动选稿
    let imp = import_source_draft(
        &ws,
        ImportShortFilmSourceInput {
            slug: "existing_ip".into(),
            expected_commission_rev: Some(1),
            working_title: Some("初稿".into()),
            idea_line: None,
            synopsis: "内容A".into(),
            source_note: None,
            select_immediately: false,
        },
    )
    .unwrap();
    let batch = imp.active_batch.unwrap();
    let old_sha = batch.candidates[0].content_sha256.clone();
    let _ = update_candidate_draft(
        &ws,
        UpdateShortFilmCandidateInput {
            slug: "existing_ip".into(),
            batch_id: batch.batch_id.clone(),
            candidate_id: "cand-1".into(),
            working_title: Some("改后稿".into()),
            idea_line: None,
            synopsis: "内容B".into(),
            guard: ShortFilmMatchGuard {
                expected_batch_id: batch.batch_id.clone(),
                expected_candidate_rev: 1,
                expected_content_sha256: old_sha.clone(),
            },
            edit_note: None,
        },
    )
    .unwrap();
    let rec = RecommendationRecord {
        recommendation_id: "sfrec-test1".into(),
        batch_id: batch.batch_id.clone(),
        commission_rev: 1,
        mode: ShortFilmRecommendMode::StandardSingle,
        created_at: "2026-01-01T00:00:00Z".into(),
        stale_after_edit: false,
        verdict: ShortFilmVerdictKind::Pick,
        top_pick_id: Some("cand-1".into()),
        acceptable_ids: vec!["cand-1".into()],
        excluded_ids: vec![],
        summary_reason: "测试推荐".into(),
        candidate_notes: Default::default(),
        rounds: vec![],
    };
    let comm_opened = opened.latest_commission.unwrap();
    let rec_err = persist_recommendation_locked(
        &pdir,
        "existing_ip",
        rec,
        &comm_opened.commission_hash,
        comm_opened.source_brief_ref.as_ref(),
        Some(&batch.batch_id),
        &[("cand-1".into(), 1, old_sha)],
    );
    assert!(rec_err.is_err(), "delayed recommendation after candidate edit must be explicitly rejected");
    let after_ws = get_short_film_workspace(&ws, "existing_ip").unwrap();
    assert!(after_ws.recommendations.is_empty());
    assert!(after_ws.current_selection.is_none());
    clean_ws(&ws);
}
