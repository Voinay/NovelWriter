//! 短片工作流阶段 0 隔离、零章节立项与商业活动挂载离线单测（AC-001 至 AC-003）。

use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::access::inspect_project_workspace;
use super::store::{
    get_short_film_workspace, save_commission_revision, SaveShortFilmCommissionInput,
};
use super::store_init::{
    init_short_film_project, open_short_film_project, InitShortFilmProjectInput,
    OpenShortFilmProjectInput,
};
use super::{ShortFilmAuthScope, ShortFilmMaterialInput};
use crate::drama::campaign::brief::save_brief_revision;
use crate::drama::campaign::{BriefIdentity, CampaignBrief, CommercialTerms, DurationBudget};
use crate::novel::storage::atomic_write_json;

pub(super) fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw-sf-{tag}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("projects")).unwrap();
    dir
}

pub(super) fn clean_ws(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

pub(crate) fn init_basic(ws: &Path, slug: &str, story_type: Option<&str>) -> super::ShortFilmWorkspaceState {
    init_short_film_project(
        ws,
        InitShortFilmProjectInput {
            slug: slug.into(),
            title: Some("测试短片".into()),
            story_type: story_type.map(String::from),
            raw_request: "想拍一个关于夜班修表匠的轻松短片".into(),
            materials: vec![ShortFilmMaterialInput {
                label: "素材1".into(),
                kind: Some("source_text".into()),
                content: "老式机械表每小时慢两分钟。".into(),
            }],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 120,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: Some("zh-CN".into()),
            ip_id: None,
            selected_member_ids: vec![],
            role_names: BTreeMap::new(),
            selected_scene_ids: vec![],
            selected_prop_ids: vec![],
            selected_product_ids: vec![],
            visual_style_mode: None,
            style_switch_trigger: None,
        },
    )
    .unwrap()
}

#[test]
fn ac001_rejects_serial_unknown_conflict_copy_only_and_missing_brief_commercial() {
    let ws = temp_ws("ac001");
    let projs = ws.join("projects");

    for (slug, meta, bible) in [
        ("legacy_novel", json!({"slug": "legacy_novel"}), json!({"series_title": "旧书"})),
        ("serial_book", json!({"slug": "serial_book", "project_mode": "serial_novel"}), json!({"project_mode": "serial_novel"})),
        ("unknown_proj", json!({"slug": "unknown_proj", "project_mode": "mystery_v9"}), json!({})),
        ("conflict_proj", json!({"slug": "conflict_proj", "project_mode": "ip_story"}), json!({"project_mode": "commercial_campaign"})),
        ("copy_proj", json!({"slug": "copy_proj", "project_mode": "ip_story", "delivery_kind": "copy_only", "story_type": "copy_only"}), json!({})),
        ("comm_no_brief", json!({"slug": "comm_no_brief", "project_mode": "commercial_campaign"}), json!({"project_mode": "commercial_campaign"})),
    ] {
        let d = projs.join(slug);
        fs::create_dir_all(&d).unwrap();
        atomic_write_json(&d.join("project.json"), &meta).unwrap();
        atomic_write_json(&d.join("story_bible.json"), &bible).unwrap();
        let desc = inspect_project_workspace(&d).unwrap();
        assert!(!desc.short_film_enabled, "{slug} should not enable short_film");
        assert!(!desc.allowed_actions.iter().any(|a| a.starts_with("short_film_")), "{slug} leaked short_film action");
        assert!(desc.blocked_reasons.contains_key("short_film"), "{slug} missing short_film blocked reason");
        assert!(open_short_film_project(
            &ws,
            OpenShortFilmProjectInput {
                slug: slug.into(),
                expected_brief_rev: None,
                auth_scope: Some(ShortFilmAuthScope::Open),
                raw_request_override: None,
                materials: vec![],
                delivery_goal: None,
            },
        )
        .is_err());
        assert!(!d.join("state").join("short_film").exists(), "{slug} must not create state/short_film");
    }
    clean_ws(&ws);
}

#[test]
fn ac002_zero_chapter_init_never_writes_chapter_or_fake_brief() {
    let ws = temp_ws("ac002");
    assert!(init_short_film_project(
        &ws,
        InitShortFilmProjectInput {
            slug: "bad_copy".into(),
            title: None,
            story_type: Some("copy_only".into()),
            raw_request: "测试".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 0,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: None,
            ip_id: None,
            selected_member_ids: vec![],
            role_names: BTreeMap::new(),
            selected_scene_ids: vec![],
            selected_prop_ids: vec![],
            selected_product_ids: vec![],
            visual_style_mode: None,
            style_switch_trigger: None,
        }
    )
    .is_err());

    let st = init_basic(&ws, "sf_zero", Some("merch_soul"));
    let pdir = ws.join("projects").join("sf_zero");
    assert!(st.enabled);
    assert_eq!(st.latest_commission.as_ref().unwrap().story_type.as_deref(), Some("merch_soul"));
    assert!(!pdir.join("chapters").join("ch_001.md").exists());
    assert!(!pdir.join("state").join("brief").exists());
    assert!(!pdir.join("state").join("pitches").exists());
    assert!(!st.workspace.is_legacy_compat);
    assert!(!st.workspace.has_readable_script);
    assert!(st.workspace.short_film_enabled);
    for forbidden in ["audiobook", "compile_drama", "deliver", "export"] {
        assert!(!st.workspace.allowed_actions.iter().any(|a| a == forbidden));
    }
    assert!(init_short_film_project(
        &ws,
        InitShortFilmProjectInput {
            slug: "sf_zero".into(),
            title: None,
            story_type: None,
            raw_request: "覆盖尝试".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 0,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: None,
            ip_id: None,
            selected_member_ids: vec![],
            role_names: BTreeMap::new(),
            selected_scene_ids: vec![],
            selected_prop_ids: vec![],
            selected_product_ids: vec![],
            visual_style_mode: None,
            style_switch_trigger: None,
        }
    )
    .is_err());
    clean_ws(&ws);
}

#[test]
fn ac003_commercial_open_binds_brief_rev_without_mutating_campaign_files() {
    let ws = temp_ws("ac003");
    let brief = CampaignBrief {
        identity: BriefIdentity {
            title: "海燕巡航艇活动".into(),
            project_mode: "commercial_campaign".into(),
            story_type: "brand_creative".into(),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "用真实出海体验拍一条短片，不许夸大自动驾驶".into(),
        commercial: Some(CommercialTerms {
            campaign_name: "春季出海".into(),
            forbidden_claims: vec!["完全自动驾驶".into()],
            ..Default::default()
        }),
        duration_budget: DurationBudget {
            delivery_kind: "short_story_and_copy".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let b1 = save_brief_revision(&ws, "comm_sf", brief.clone(), None).unwrap();
    let pdir = ws.join("projects").join("comm_sf");
    let brief_bytes_before = fs::read(pdir.join("state/brief/rev_0001.json")).unwrap();
    let meta_before = fs::read(pdir.join("project.json")).unwrap();

    assert!(open_short_film_project(
        &ws,
        OpenShortFilmProjectInput {
            slug: "comm_sf".into(),
            expected_brief_rev: Some(99),
            auth_scope: Some(ShortFilmAuthScope::Open),
            raw_request_override: None,
            materials: vec![],
            delivery_goal: None,
        }
    )
    .is_err());

    let st = open_short_film_project(
        &ws,
        OpenShortFilmProjectInput {
            slug: "comm_sf".into(),
            expected_brief_rev: Some(b1.revision),
            auth_scope: Some(ShortFilmAuthScope::Open),
            raw_request_override: None,
            materials: vec![],
            delivery_goal: None,
        },
    )
    .unwrap();
    assert!(st.enabled && st.brief_sync.linked && !st.brief_sync.outdated);
    assert_eq!(fs::read(pdir.join("state/brief/rev_0001.json")).unwrap(), brief_bytes_before);
    assert_eq!(fs::read(pdir.join("project.json")).unwrap(), meta_before);
    assert!(!pdir.join("chapters/ch_001.md").exists());

    let mut brief2 = brief;
    brief2.summary_prompt = "更新需求：突出静音与码头快充".into();
    let _ = save_brief_revision(&ws, "comm_sf", brief2, Some(1)).unwrap();
    let stale_view = get_short_film_workspace(&ws, "comm_sf").unwrap();
    assert!(stale_view.brief_sync.outdated);
    assert_eq!(stale_view.brief_sync.latest_brief_rev, Some(2));
    assert!(save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "comm_sf".into(),
            expected_rev: 1,
            title: None,
            raw_request: "同步测试".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 0,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: None,
            sync_latest_brief: true,
            expected_brief_rev: Some(1),
        }
    )
    .is_err());
    let synced = save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "comm_sf".into(),
            expected_rev: 1,
            title: None,
            raw_request: "同步至 Brief rev 2".into(),
            materials: vec![],
            auth_scope: ShortFilmAuthScope::Open,
            delivery_goal: None,
            target_duration_sec: 0,
            duration_mode: None,
            sound: None,
            constraints: None,
            enabled_skill_ids: vec![],
            content_language: None,
            sync_latest_brief: true,
            expected_brief_rev: Some(2),
        }
    )
    .unwrap();
    assert!(!synced.brief_sync.outdated);
    assert_eq!(synced.brief_sync.linked_brief_rev, Some(2));
    clean_ws(&ws);
}
