//! 短片入口 A（零章立项建壳）与入口 B（从既有 `ip_story`/活动 Brief 打开）实现。
//!
//! 关键不变量：
//! 1. 入口 A 绝不建 `state/brief/`、绝不写 `chapters/ch_001.md`、绝不伪造 `approved`；
//! 2. 入口 B 强制核验 `expectedBriefRev` 与既有短片文件完整性，绝不覆盖损坏委托、绝不改动原 Brief/审批/正文/项目技能配置；
//! 3. 原话与素材仅用 `trim` 判空，完整保留原始字节。

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use super::access::{
    normalize_materials, normalize_short_film_story_type, verify_short_film_access,
};
use super::store::{
    assemble_workspace_state, read_latest_commission_strict, read_manifest_strict, sf_root,
};
use super::{
    compute_commission_hash, ShortFilmAuthScope, ShortFilmCommission, ShortFilmConstraints,
    ShortFilmIpBinding, ShortFilmManifest, ShortFilmMaterialInput, ShortFilmWorkspaceState,
    SourceBriefRef,
};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::{read_json_object_strict, with_project_lock};
use crate::drama::campaign::SoundConstraint;
use crate::drama::ip_story_assets::validate_ip_selection;
use crate::drama::ip_vault::list_ip_profiles;
use crate::novel::adaptation_goal::AdaptationGoal;
use crate::novel::cut_length::{CutLength, DurationMode};
use crate::novel::presets::CreationProfile;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{checked_projects_root, resolve_project_dir};

/// 入口 A：零章新建普通短片项目壳与首版委托入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitShortFilmProjectInput {
    pub slug: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub story_type: Option<String>,
    pub raw_request: String,
    #[serde(default)]
    pub materials: Vec<ShortFilmMaterialInput>,
    pub auth_scope: ShortFilmAuthScope,
    #[serde(default)]
    pub delivery_goal: Option<AdaptationGoal>,
    #[serde(default)]
    pub target_duration_sec: u32,
    #[serde(default)]
    pub duration_mode: Option<DurationMode>,
    #[serde(default)]
    pub sound: Option<SoundConstraint>,
    #[serde(default)]
    pub constraints: Option<ShortFilmConstraints>,
    #[serde(default)]
    pub enabled_skill_ids: Vec<String>,
    #[serde(default)]
    pub content_language: Option<String>,
    #[serde(default)]
    pub ip_id: Option<String>,
    #[serde(default)]
    pub selected_member_ids: Vec<String>,
    #[serde(default)]
    pub role_names: BTreeMap<String, String>,
    #[serde(default)]
    pub selected_scene_ids: Vec<String>,
    #[serde(default)]
    pub selected_prop_ids: Vec<String>,
    #[serde(default)]
    pub selected_product_ids: Vec<String>,
    #[serde(default)]
    pub visual_style_mode: Option<String>,
    #[serde(default)]
    pub style_switch_trigger: Option<String>,
}

/// 入口 B：从既有 `ip_story` 或有 Brief 的活动工作区打开短片入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenShortFilmProjectInput {
    pub slug: String,
    #[serde(default)]
    pub expected_brief_rev: Option<u32>,
    #[serde(default)]
    pub auth_scope: Option<ShortFilmAuthScope>,
    #[serde(default)]
    pub raw_request_override: Option<String>,
    #[serde(default)]
    pub materials: Vec<ShortFilmMaterialInput>,
    #[serde(default)]
    pub delivery_goal: Option<AdaptationGoal>,
}

fn build_optional_ip_binding(
    workspace_root: &Path,
    input: &InitShortFilmProjectInput,
) -> AppResult<Option<ShortFilmIpBinding>> {
    let ip_id = input.ip_id.as_deref().map(str::trim).unwrap_or("");
    if ip_id.is_empty() {
        return Ok(None);
    }
    let projects_root = checked_projects_root(workspace_root)?;
    let ips = list_ip_profiles(workspace_root)?;
    let ip = crate::drama::actor_launch::collection::for_story(ips, ip_id)?;
    let missing = validate_ip_selection(
        &projects_root, &ip, &input.selected_member_ids,
        &input.selected_scene_ids, &input.selected_prop_ids, &input.selected_product_ids,
    )?;
    if input.role_names.keys().any(|id| !ip.members.iter().any(|m| m.id == *id))
        || (!input.selected_member_ids.is_empty() && input.role_names.keys().any(|id| !input.selected_member_ids.contains(id)))
    {
        return Err(AppError::invalid("所选班底已变化，请重新选择"));
    }
    let names: Vec<&str> = ip.members.iter()
        .filter(|m| input.selected_member_ids.is_empty() || input.selected_member_ids.contains(&m.id))
        .map(|m| input.role_names.get(&m.id).map(String::as_str).unwrap_or(&m.name).trim())
        .collect();
    if names.iter().any(|n| n.is_empty()) || names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err(AppError::invalid("请为参演演员填写不重复的本剧角色名"));
    }
    let style_mode = match input.visual_style_mode.as_deref().map(str::trim) {
        Some("alt") if !ip.alt_visual_style.trim().is_empty() => "alt",
        Some("hybrid") if !ip.alt_visual_style.trim().is_empty() => "hybrid",
        _ => "primary",
    };
    Ok(Some(ShortFilmIpBinding {
        story_context: super::creative_context::ip_snapshot(&ip, input),
        ip_id: ip.id,
        ip_name: ip.name,
        selected_member_ids: input.selected_member_ids.clone(),
        role_names: input.role_names.clone(),
        selected_scene_ids: input.selected_scene_ids.clone(),
        selected_prop_ids: input.selected_prop_ids.clone(),
        selected_product_ids: input.selected_product_ids.clone(),
        visual_style_mode: style_mode.into(),
        style_switch_trigger: input.style_switch_trigger.clone().unwrap_or_default(),
        missing_media_warnings: missing,
    }))
}

/// 入口 A：零章新建普通短片项目壳与首版不可变委托（保留原始字节，绝不建 `state/brief/` 或 `chapters/ch_001.md`）。
pub fn init_short_film_project(
    workspace_root: &Path,
    input: InitShortFilmProjectInput,
) -> AppResult<ShortFilmWorkspaceState> {
    if input.raw_request.trim().is_empty() && input.materials.iter().all(|m| m.content.trim().is_empty()) {
        return Err(AppError::invalid("请至少填写创作想法或粘贴一段原始资料"));
    }
    let story_type = normalize_short_film_story_type(input.story_type.as_deref())?;
    let ip_binding = build_optional_ip_binding(workspace_root, &input)?;
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, false)?;
    if proj_dir.is_symlink() {
        return Err(AppError::invalid("非法项目目录"));
    }
    with_project_lock(&proj_dir, || {
        if proj_dir.exists() && fs::read_dir(&proj_dir).map_err(|e| AppError::io(e.to_string()))?.next().is_some() {
            return Err(AppError::invalid("该项目目录已存在内容，请使用新项目编号或从已有项目内显式打开短片方案"));
        }
        let now = utc_now_iso();
        let lang = input.content_language.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("zh-CN").to_string();
        let title = input.title.as_deref().filter(|s| !s.trim().is_empty()).map(String::from)
            .or_else(|| ip_binding.as_ref().map(|b| format!("{} · 短片方案", b.ip_name)))
            .unwrap_or_else(|| input.slug.clone());

        let mut comm = ShortFilmCommission {
            revision: 1,
            commission_hash: String::new(),
            saved_at: now.clone(),
            title: title.clone(),
            story_type: Some(story_type.to_string()),
            raw_request: input.raw_request.clone(),
            materials: normalize_materials(&input.materials),
            auth_scope: input.auth_scope,
            delivery_goal: input.delivery_goal,
            target_duration_sec: input.target_duration_sec,
            duration_mode: input.duration_mode,
            sound: input.sound.clone(),
            enabled_skill_ids: input.enabled_skill_ids.clone(),
            content_language: lang.clone(),
            constraints: input.constraints.clone().unwrap_or_default(),
            ip_binding: ip_binding.clone(),
            source_brief_ref: None,
        };
        comm.commission_hash = compute_commission_hash(&comm);

        let profile = CreationProfile {
            adaptation_goal: input.delivery_goal,
            episode_length: (input.target_duration_sec > 0).then_some(CutLength {
                seconds: input.target_duration_sec,
                mode: input.duration_mode.unwrap_or_default(),
            }),
            orientation: "ai_visual".into(),
            content_language: lang,
            ..Default::default()
        };
        let meta = json!({
            "schema_version": "2.1",
            "project_id": format!("proj-{}", uuid::Uuid::new_v4()),
            "slug": input.slug,
            "series_title": title,
            "project_mode": "ip_story",
            "story_type": story_type,
            "workflow_state": "draft",
            "short_film_enabled": true,
            "ip_id": ip_binding.as_ref().map(|b| b.ip_id.as_str()).unwrap_or(""),
            "ip_name": ip_binding.as_ref().map(|b| b.ip_name.as_str()).unwrap_or(""),
            "episode_idea": input.raw_request,
            "target_duration_sec": input.target_duration_sec,
            "missing_media_warnings": ip_binding.as_ref().map(|b| b.missing_media_warnings.clone()).unwrap_or_default(),
            "latest_chapter": 0,
            "creation_profile": profile,
            "created_at": now,
            "updated_at": now,
        });
        let manifest = ShortFilmManifest {
            schema_version: "short-film/1.0".into(),
            enabled: true,
            current_commission_rev: 1,
            active_batch_id: None,
            updated_at: now,
        };

        let mut journal = CommitJournal::new();
        journal.write_json(&proj_dir.join("project.json"), &meta)?;
        journal.write_json(&sf_root(&proj_dir).join("commission").join("rev_0001.json"), &serde_json::to_value(&comm).unwrap())?;
        journal.write_json(&sf_root(&proj_dir).join("ledger").join("pending_checks.json"), &json!([]))?;
        journal.write_json(&sf_root(&proj_dir).join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;
        let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}

/// 入口 B：从既有 `ip_story` 或有有效 Brief 的活动工作区显式打开短片方案（绝不覆盖损坏委托、绝不改旧文件）。
pub fn open_short_film_project(
    workspace_root: &Path,
    input: OpenShortFilmProjectInput,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(&proj_dir, false, input.expected_brief_rev)?;
        // 先严格校验已有清单与委托完整性，绝不将损坏或残缺文件当空覆盖
        let existing_manifest = read_manifest_strict(&proj_dir)?;
        let existing_comm = read_latest_commission_strict(&proj_dir)?;
        if existing_manifest.is_none() && existing_comm.is_some() {
            return Err(AppError::invalid("检测到已有短片委托但缺少 manifest.json，状态不完整，已拒绝覆盖"));
        }
        if existing_manifest.as_ref().is_some_and(|m| m.enabled) || existing_comm.is_some() {
            return assemble_workspace_state(&proj_dir, &input.slug, None, None);
        }
        let meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?.unwrap_or_else(|| json!({}));
        let bible = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?.unwrap_or_else(|| json!({}));
        let now = utc_now_iso();

        let mut comm = if let Some(ref rec) = latest_brief {
            let b = &rec.brief;
            let req = input.raw_request_override.as_deref().filter(|s| !s.trim().is_empty())
                .unwrap_or(&b.summary_prompt).to_string();
            ShortFilmCommission {
                revision: 1,
                commission_hash: String::new(),
                saved_at: now.clone(),
                title: if b.identity.title.trim().is_empty() { input.slug.clone() } else { b.identity.title.clone() },
                story_type: Some(b.identity.story_type.clone()),
                raw_request: req,
                materials: normalize_materials(&input.materials),
                auth_scope: input.auth_scope.unwrap_or(ShortFilmAuthScope::Limited),
                delivery_goal: input.delivery_goal.or(b.adaptation_goal),
                target_duration_sec: b.duration_budget.delivery_target_sec,
                duration_mode: b.duration_budget.duration_mode,
                sound: Some(b.sound.clone()),
                enabled_skill_ids: vec![],
                content_language: if b.identity.content_language.trim().is_empty() { "zh-CN".into() } else { b.identity.content_language.clone() },
                constraints: ShortFilmConstraints {
                    hard_keep: b.locked_story_facts.clone(),
                    accurate_if_cited: b.lasting_requirements.clone(),
                    explicitly_revoked: vec![],
                    creative_freedom: vec![],
                },
                ip_binding: None,
                source_brief_ref: Some(SourceBriefRef {
                    brief_rev: rec.revision, brief_hash: rec.brief_hash.clone(), project_mode: ws.project_mode.clone(),
                }),
            }
        } else {
            let req = input.raw_request_override.as_deref().filter(|s| !s.trim().is_empty())
                .or_else(|| meta["episode_idea"].as_str().filter(|s| !s.trim().is_empty()))
                .or_else(|| bible["creative_intent"].as_str().filter(|s| !s.trim().is_empty()))
                .unwrap_or("").to_string();
            let title = meta["series_title"].as_str().or_else(|| bible["series_title"].as_str())
                .filter(|s| !s.trim().is_empty()).unwrap_or(&input.slug).to_string();
            ShortFilmCommission {
                revision: 1,
                commission_hash: String::new(),
                saved_at: now.clone(),
                title,
                story_type: ws.story_type.clone(),
                raw_request: req,
                materials: normalize_materials(&input.materials),
                auth_scope: input.auth_scope.unwrap_or(ShortFilmAuthScope::Limited),
                delivery_goal: input.delivery_goal,
                target_duration_sec: meta["target_duration_sec"].as_u64().unwrap_or(0) as u32,
                duration_mode: None,
                sound: serde_json::from_value(bible["sound_constraints"].clone()).ok(),
                enabled_skill_ids: vec![],
                content_language: "zh-CN".into(),
                constraints: ShortFilmConstraints::default(),
                ip_binding: None,
                source_brief_ref: None,
            }
        };
        comm.commission_hash = compute_commission_hash(&comm);

        let manifest = ShortFilmManifest {
            schema_version: "short-film/1.0".into(),
            enabled: true,
            current_commission_rev: 1,
            active_batch_id: None,
            updated_at: now,
        };
        let mut journal = CommitJournal::new();
        journal.write_json(&sf_root(&proj_dir).join("commission").join("rev_0001.json"), &serde_json::to_value(&comm).unwrap())?;
        if !sf_root(&proj_dir).join("ledger").join("pending_checks.json").exists() {
            journal.write_json(&sf_root(&proj_dir).join("ledger").join("pending_checks.json"), &json!([]))?;
        }
        journal.write_json(&sf_root(&proj_dir).join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;
        let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}
