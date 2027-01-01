//! 阶段 0/1 版本回归单测：Brief 真正同步/防复活、异步漂移拒绝、原始字节保留、委托防篡改与技能隔离。

use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::access::ensure_commission_brief_current;
use super::store::{
    get_short_film_workspace, read_latest_commission_strict, save_commission_revision,
    SaveShortFilmCommissionInput,
};
use super::store_async::{persist_generated_batch_locked, persist_recommendation_locked};
use super::store_init::{
    init_short_film_project, open_short_film_project, InitShortFilmProjectInput,
    OpenShortFilmProjectInput,
};
use super::store_mutations::{
    import_source_draft, update_candidate_draft, ImportShortFilmSourceInput,
    UpdateShortFilmCandidateInput,
};
use super::store_selection::{select_short_film_source, SelectShortFilmSourceInput};
use super::tests::{clean_ws, init_basic, temp_ws};
use super::{
    candidate_content_sha256, RecommendationRecord, ShortFilmAuthScope, ShortFilmCallTelemetry,
    ShortFilmCandidate, ShortFilmConstraints, ShortFilmMatchGuard, ShortFilmMaterialInput,
    ShortFilmPitchMode, ShortFilmRecommendMode, ShortFilmVerdictKind,
};
use crate::drama::campaign::brief::{read_latest_brief, save_brief_revision};
use crate::drama::campaign::{
    BriefIdentity, CampaignBrief, CommercialTerms, DurationBudget, SoundConstraint,
};
use crate::novel::adaptation_goal::AdaptationGoal;
use crate::novel::cut_length::DurationMode;
use crate::novel::skills_store::{
    load_project_enabled_ids, save_user_skill, set_project_enabled_skills, SaveSkillInput,
};

fn dummy_telemetry() -> ShortFilmCallTelemetry {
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
    }
}

fn open_input(slug: &str, expected_brief_rev: Option<u32>) -> OpenShortFilmProjectInput {
    OpenShortFilmProjectInput {
        slug: slug.into(),
        expected_brief_rev,
        auth_scope: Some(ShortFilmAuthScope::Limited),
        raw_request_override: None,
        materials: vec![],
        delivery_goal: None,
    }
}

fn make_skill(ws: &Path, id: &str, name: &str, scope: &str) -> String {
    let input = SaveSkillInput {
        id: Some(id.into()),
        name: name.into(),
        category: Some("craft".into()),
        description: "回归测试技能".into(),
        scopes: vec![scope.into()],
        body: "保持具体行动驱动叙事，不空泛说教。".into(),
        source: Some("imported".into()),
        source_project: None,
    };
    save_user_skill(ws, &input, None).unwrap().summary.id
}

fn sample_brief() -> CampaignBrief {
    CampaignBrief {
        adaptation_goal: Some(AdaptationGoal::Ad),
        identity: BriefIdentity {
            title: "旧活动标题".into(),
            project_mode: "commercial_campaign".into(),
            story_type: "brand_creative".into(),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "旧Brief原话".into(),
        locked_story_facts: vec!["旧事实A".into(), "被撤销事实B".into()],
        lasting_requirements: vec!["旧要求X".into()],
        sound: SoundConstraint { no_dialogue: false, ..Default::default() },
        commercial: Some(CommercialTerms { campaign_name: "C1".into(), ..Default::default() }),
        duration_budget: DurationBudget {
            duration_mode: Some(DurationMode::Ceiling),
            delivery_target_sec: 60,
            delivery_kind: "short_story_and_copy".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn reg01_brief_sync_updates_fields_keeps_custom_and_never_resurrects_revoked() {
    let ws = temp_ws("reg01");
    let host_skill = make_skill(&ws, "host-story-method", "宿主项目方法", "writing");
    let sf_skill = make_skill(&ws, "sf-premise-method", "短片立意方法", "premise");

    let brief1 = sample_brief();
    let _ = save_brief_revision(&ws, "sync_proj", brief1.clone(), None).unwrap();
    set_project_enabled_skills(&ws, "sync_proj", std::slice::from_ref(&host_skill)).unwrap();
    let pdir = ws.join("projects/sync_proj");

    let _ = open_short_film_project(&ws, open_input("sync_proj", Some(1))).unwrap();

    // 用户手加独立约束并明确撤销「被撤销事实B」，同时为短片委托启用独立技能
    let st2 = save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "sync_proj".into(),
            expected_rev: 1,
            title: None,
            raw_request: "旧Brief原话".into(),
            materials: vec![ShortFilmMaterialInput {
                label: "附加资料".into(),
                kind: None,
                content: "保留资料内容".into(),
            }],
            auth_scope: ShortFilmAuthScope::Limited,
            delivery_goal: Some(AdaptationGoal::Ad),
            target_duration_sec: 60,
            duration_mode: Some(DurationMode::Ceiling),
            sound: Some(SoundConstraint::default()),
            constraints: Some(ShortFilmConstraints {
                hard_keep: vec!["旧事实A".into(), "用户独立手写保留".into()],
                accurate_if_cited: vec!["旧要求X".into(), "用户手写引用".into()],
                explicitly_revoked: vec!["被撤销事实B".into()],
                creative_freedom: vec!["结尾留白".into()],
            }),
            enabled_skill_ids: vec![sf_skill.clone()],
            content_language: None,
            sync_latest_brief: false,
            expected_brief_rev: None,
        },
    )
    .unwrap();
    // 宿主项目技能未被短片委托保存破坏
    assert_eq!(load_project_enabled_ids(&ws, Some(&pdir)), vec![host_skill.clone()]);

    let imp = import_source_draft(
        &ws,
        ImportShortFilmSourceInput {
            slug: "sync_proj".into(),
            expected_commission_rev: Some(st2.latest_commission.as_ref().unwrap().revision),
            working_title: Some("候选1".into()),
            idea_line: None,
            synopsis: "旧Brief时期导入稿".into(),
            source_note: None,
            select_immediately: false,
        },
    )
    .unwrap();
    let old_batch = imp.active_batch.unwrap();

    // 活动 Brief 升至 rev 2：改时长/声音/目标/原话/新事实（同时仍含“被撤销事实B”）
    let mut brief2 = brief1;
    brief2.adaptation_goal = Some(AdaptationGoal::Brand);
    brief2.identity.title = "新活动标题".into();
    brief2.summary_prompt = "新Brief原话".into();
    brief2.locked_story_facts = vec!["被撤销事实B".into(), "新事实C".into()];
    brief2.lasting_requirements = vec!["新要求Y".into()];
    brief2.sound.no_dialogue = true;
    brief2.duration_budget.delivery_target_sec = 150;
    brief2.duration_budget.duration_mode = Some(DurationMode::Exact);
    let _ = save_brief_revision(&ws, "sync_proj", brief2, Some(1)).unwrap();

    // 同步前：旧 Brief 禁止发送与采纳
    let latest_b = read_latest_brief(&pdir);
    let ws_desc = super::access::inspect_project_workspace(&pdir).unwrap();
    let stale_comm = read_latest_commission_strict(&pdir).unwrap().unwrap();
    assert!(ensure_commission_brief_current(&ws_desc, &stale_comm, latest_b.as_ref()).is_err());
    assert!(select_short_film_source(
        &ws,
        SelectShortFilmSourceInput {
            slug: "sync_proj".into(),
            batch_id: old_batch.batch_id.clone(),
            candidate_id: "cand-1".into(),
            guard: ShortFilmMatchGuard {
                expected_batch_id: old_batch.batch_id.clone(),
                expected_candidate_rev: 1,
                expected_content_sha256: old_batch.candidates[0].content_sha256.clone(),
            },
            note: None,
        },
    )
    .is_err());

    // 真正同步至 Brief rev 2
    let synced = save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "sync_proj".into(),
            expected_rev: 2,
            title: None,
            raw_request: "旧Brief原话".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Limited,
            delivery_goal: Some(AdaptationGoal::Ad),
            target_duration_sec: 60,
            duration_mode: Some(DurationMode::Ceiling),
            sound: Some(SoundConstraint::default()),
            constraints: None,
            enabled_skill_ids: vec![sf_skill],
            content_language: None,
            sync_latest_brief: true,
            expected_brief_rev: Some(2),
        },
    )
    .unwrap();
    let c3 = synced.latest_commission.unwrap();
    assert_eq!(c3.target_duration_sec, 150);
    assert_eq!(c3.duration_mode, Some(DurationMode::Exact));
    assert!(c3.sound.as_ref().unwrap().no_dialogue);
    assert_eq!(c3.delivery_goal, Some(AdaptationGoal::Brand));
    assert_eq!(c3.raw_request, "新Brief原话");
    assert_eq!(c3.materials.len(), 1);
    assert!(c3.constraints.hard_keep.contains(&"新事实C".to_string()));
    assert!(c3.constraints.hard_keep.contains(&"用户独立手写保留".to_string()));
    assert!(!c3.constraints.hard_keep.contains(&"旧事实A".to_string()));
    assert!(!c3.constraints.hard_keep.contains(&"被撤销事实B".to_string()));
    assert!(c3.constraints.accurate_if_cited.contains(&"新要求Y".to_string()));
    assert!(c3.constraints.accurate_if_cited.contains(&"用户手写引用".to_string()));
    assert!(!c3.constraints.accurate_if_cited.contains(&"旧要求X".to_string()));
    assert_eq!(load_project_enabled_ids(&ws, Some(&pdir)), vec![host_skill]);
    clean_ws(&ws);
}

#[test]
fn reg02_preserves_exact_original_bytes_and_blocks_tampered_commission_and_async_drift() {
    let ws = temp_ws("reg02");
    let (raw_req, raw_mat) = ("  保留前导缩进\n与结尾换行  \n", "\n\t原始资料首尾空白与缩进\n");
    let st = init_short_film_project(
        &ws,
        InitShortFilmProjectInput {
            slug: "bytes_proj".into(), title: Some("原始字节".into()), story_type: None,
            raw_request: raw_req.into(),
            materials: vec![ShortFilmMaterialInput { label: "资料".into(), kind: None, content: raw_mat.into() }],
            auth_scope: ShortFilmAuthScope::Fidelity, delivery_goal: None, target_duration_sec: 0,
            duration_mode: None, sound: None, constraints: None, enabled_skill_ids: vec![],
            content_language: None, ip_id: None, selected_member_ids: vec![], role_names: BTreeMap::new(),
            selected_scene_ids: vec![], selected_prop_ids: vec![], selected_product_ids: vec![],
            visual_style_mode: None, style_switch_trigger: None,
        },
    )
    .unwrap();
    let comm1 = st.latest_commission.unwrap();
    assert_eq!(comm1.raw_request, raw_req);
    assert_eq!(comm1.materials[0].content, raw_mat);

    let (raw_syn, raw_syn2) = ("  第一行缩进\n第二行保留尾空格  \n", "  第一行缩进\n第二行保留尾空格\n\n");
    let b1 = import_source_draft(
        &ws,
        ImportShortFilmSourceInput {
            slug: "bytes_proj".into(), expected_commission_rev: Some(1), working_title: None,
            idea_line: None, synopsis: raw_syn.into(), source_note: None, select_immediately: false,
        },
    )
    .unwrap()
    .active_batch
    .unwrap();
    assert_eq!(b1.candidates[0].synopsis, raw_syn);

    let upd = update_candidate_draft(
        &ws,
        UpdateShortFilmCandidateInput {
            slug: "bytes_proj".into(), batch_id: b1.batch_id.clone(), candidate_id: "cand-1".into(),
            working_title: None, idea_line: None, synopsis: raw_syn2.into(),
            guard: ShortFilmMatchGuard {
                expected_batch_id: b1.batch_id.clone(), expected_candidate_rev: 1,
                expected_content_sha256: b1.candidates[0].content_sha256.clone(),
            },
            edit_note: None,
        },
    )
    .unwrap();
    assert_eq!(upd.active_batch.as_ref().unwrap().candidates[0].synopsis, raw_syn2);
    assert_ne!(upd.active_batch.as_ref().unwrap().candidates[0].content_sha256, b1.candidates[0].content_sha256);

    // 异步生成期间活动批次被切换 → 仅入分支、不覆盖当前批次
    let pdir = ws.join("projects/bytes_proj");
    let late_sha = candidate_content_sha256(None, None, "迟到生成");
    let branch_st = persist_generated_batch_locked(
        &pdir, "bytes_proj", &comm1, None, ShortFilmPitchMode::SingleFast,
        vec![ShortFilmCandidate {
            candidate_id: "cand-1".into(), slot_label: "方案一".into(), working_title: None, idea_line: None,
            synopsis: "迟到生成".into(), raw_text: "迟到生成".into(), candidate_rev: 1,
            content_sha256: late_sha.clone(), edited_by_user: false, check_findings: vec![], revisions: vec![],
        }],
        vec![], dummy_telemetry(),
    )
    .unwrap();
    assert!(branch_st.last_branch_batch_id.is_some());
    assert_eq!(branch_st.active_batch.as_ref().unwrap().batch_id, b1.batch_id);

    // 异步推荐返回时批次不再是活动批次 → 明确拒绝
    let fake_rec = RecommendationRecord {
        recommendation_id: "sfrec-wrong-batch".into(),
        batch_id: branch_st.last_branch_batch_id.unwrap(),
        commission_rev: 1, mode: ShortFilmRecommendMode::StandardSingle,
        created_at: "2026-01-01T00:00:00Z".into(), stale_after_edit: false,
        verdict: ShortFilmVerdictKind::Pick, top_pick_id: Some("cand-1".into()),
        acceptable_ids: vec!["cand-1".into()], excluded_ids: vec![],
        summary_reason: "错批推荐".into(), candidate_notes: BTreeMap::new(), rounds: vec![],
    };
    assert!(persist_recommendation_locked(
        &pdir, "bytes_proj", fake_rec, &comm1.commission_hash, None, Some(&b1.batch_id),
        &[("cand-1".into(), 1, late_sha)],
    )
    .is_err());

    // 外部篡改委托文件内容 → 读取与重开均报错、绝不覆盖或错用
    let comm_path = pdir.join("state/short_film/commission/rev_0001.json");
    let mut doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(&comm_path).unwrap()).unwrap();
    doc["rawRequest"] = json!("被外部篡改的原话");
    fs::write(&comm_path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    assert!(get_short_film_workspace(&ws, "bytes_proj").is_err());
    assert!(open_short_film_project(&ws, open_input("bytes_proj", None)).is_err());

    // 损坏 manifest.json 也必须报错、绝不当作未启用覆盖
    let ws2 = temp_ws("reg02b");
    let _ = init_basic(&ws2, "bad_manifest", None);
    fs::write(ws2.join("projects/bad_manifest/state/short_film/manifest.json"), "{corrupt").unwrap();
    assert!(open_short_film_project(&ws2, open_input("bad_manifest", None)).is_err());
    clean_ws(&ws);
    clean_ws(&ws2);
}
