//! IP 独立故事草稿槽位校验、失败恢复落盘与输入一致性校验辅助模块。
//!
//! 关键边界：
//! 1. 调用任何收费模型前先写入最小草稿身份与恢复日志；
//! 2. 同名重试必须核验 `original_input_hash` 一致，且阻断处于计费未决状态的自动重发；
//! 3. 失败后完整保留 `original_input_hash`、`original_request_id` 与已完成阶段，绝不清空目录。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::drama::campaign::locks::read_json_object_strict;
use crate::drama::ip_story::LaunchIpStoryInput;
use crate::drama::ip_story_assets::validate_ip_selection;
use crate::drama::ip_vault::{list_ip_profiles, IpProfile};
use crate::novel::presets::CreationProfile;
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{checked_projects_root, resolve_project_dir};

/// 准备完成的 IP 故事草稿句柄（携带用于失败落盘与重试匹配的稳定指纹）。
pub(crate) struct PreparedIpDraft {
    pub proj_dir: PathBuf,
    pub ip: IpProfile,
    pub missing_media: Vec<String>,
    pub story_type: &'static str,
    pub original_request_id: String,
    pub attempt_request_id: String,
    pub input_hash: String,
    pub completed_phases: Vec<String>,
}

/// 规范化并严格校验 IP 故事类型，拒绝未知非法值静默降级。
pub(crate) fn normalize_story_type(raw: &str) -> AppResult<&'static str> {
    match raw.trim() {
        "" | "unit_story" => Ok("unit_story"),
        "merch_soul" => Ok("merch_soul"),
        "brand_creative" => Ok("brand_creative"),
        "holiday_promo" => Ok("holiday_promo"),
        "copy_only" => Ok("copy_only"),
        other => Err(AppError::invalid(format!("不支持的 IP 故事类型：{other}"))),
    }
}

/// 计算输入指纹（稳定锚定 IP、故事类型、灵感与资产选择，用于同名重试一致性核验）。
pub(crate) fn input_fingerprint(input: &LaunchIpStoryInput) -> String {
    let raw = serde_json::to_vec(input).unwrap_or_default();
    format!("{:x}", Sha256::digest(raw))
}

/// 校验目录是否允许创建或恢复失败的 IP 草稿（绝不清空目录或覆盖已成稿作品或不同输入的草稿）。
pub(crate) fn ensure_draft_slot(proj_dir: &Path, input_hash: &str) -> AppResult<(Option<Value>, Option<Value>)> {
    if proj_dir.is_symlink() {
        return Err(AppError::invalid("非法项目目录"));
    }
    if !proj_dir.exists() {
        return Ok((None, None));
    }
    let has_entries = fs::read_dir(proj_dir).map_err(|e| AppError::io(e.to_string()))?.next().is_some();
    if !has_entries {
        return Ok((None, None));
    }
    let has_chapters = fs::read_dir(proj_dir.join("chapters"))
        .ok()
        .is_some_and(|mut it| {
            it.any(|e| {
                e.ok()
                    .and_then(|x| x.file_name().to_str().map(|s| s.ends_with(".md")))
                    .unwrap_or(false)
            })
        });
    if has_chapters {
        return Err(AppError::invalid("该目录已有正文作品，请使用新的项目编号"));
    }
    let meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?;
    let is_recoverable_draft = meta
        .as_ref()
        .is_some_and(|m| m["workflow_state"].as_str() == Some("draft") && m["project_mode"].as_str() == Some("ip_story"));
    if !is_recoverable_draft {
        return Err(AppError::invalid("该目录已有其他作品或非可恢复草稿，请使用新的项目编号"));
    }
    let prev_run = read_json_object_strict(&proj_dir.join("state").join("ip_run.json"), "state/ip_run.json")?;
    if let Some(ref run) = prev_run {
        let billing_ambiguous = run["billing_ambiguous"].as_bool().unwrap_or(false)
            || run["phase"].as_str() == Some("pending_reconciliation");
        if billing_ambiguous {
            return Err(AppError::invalid(
                "上次请求存在计费未决状态（pending_reconciliation），已阻断自动重试，请核对请求账单后再新建编号或人工恢复",
            ));
        }
        let prev_hash = run["original_input_hash"]
            .as_str()
            .or_else(|| run["input_hash"].as_str())
            .unwrap_or("");
        if !prev_hash.is_empty() && prev_hash != input_hash {
            return Err(AppError::invalid(
                "该草稿目录属于不同的 IP 或灵感输入，禁止同名覆盖重试，请使用新的项目编号",
            ));
        }
    }
    Ok((meta, prev_run))
}

/// 保留原始输入指纹、原始请求号与已完成阶段地更新 `state/ip_run.json`。
pub(crate) fn write_ip_run_state(
    proj_dir: &Path,
    original_request_id: &str,
    attempt_request_id: &str,
    input_hash: &str,
    phase: &str,
    completed_phases: &[String],
    error: Option<&str>,
    billing_ambiguous: bool,
) -> AppResult<()> {
    let prev = read_json_opt(&proj_dir.join("state").join("ip_run.json"));
    let missing_media = prev
        .as_ref()
        .and_then(|v| v.get("missing_media_warnings").cloned())
        .unwrap_or_else(|| json!([]));
    atomic_write_json(
        &proj_dir.join("state").join("ip_run.json"),
        &json!({
            "original_request_id": original_request_id,
            "request_id": attempt_request_id,
            "original_input_hash": input_hash,
            "input_hash": input_hash,
            "phase": if billing_ambiguous { "pending_reconciliation" } else { phase },
            "failed_phase": if billing_ambiguous { Some(phase) } else { None },
            "completed_phases": completed_phases,
            "billing_ambiguous": billing_ambiguous,
            "error": error,
            "missing_media_warnings": missing_media,
            "updated_at": utc_now_iso(),
        }),
    )
}

/// 在调用模型前先落盘最小草稿身份、已核验资产与恢复记录，同名重试严格核对输入一致性。
pub(crate) fn prepare_ip_story_draft(
    workspace_root: &Path,
    input: &LaunchIpStoryInput,
) -> AppResult<PreparedIpDraft> {
    if input.episode_idea.trim().is_empty() {
        return Err(AppError::invalid("请输入本条故事/短片的灵感或活动主题"));
    }
    let story_type = normalize_story_type(&input.story_type)?;
    if story_type=="copy_only" {return Err(AppError::invalid("纯文案请从活动草稿创建，不生成正文章节"));}
    let projects_root = checked_projects_root(workspace_root)?;
    let mut ip = if input.creative_mode.is_some() && input.ip_id.is_empty() {
        IpProfile { name: "独立短篇".into(), ..Default::default() }
    } else {
        let ips = list_ip_profiles(workspace_root)?;
        super::actor_launch::collection::for_story(ips, &input.ip_id)?
    };
    let missing_media = validate_ip_selection(
        &projects_root,
        &ip,
        &input.selected_member_ids,
        &input.selected_scene_ids,
        &input.selected_prop_ids,
        &input.selected_product_ids,
    )?;
    if input.role_names.keys().any(|id| !ip.members.iter().any(|m| m.id == *id))
        || (!input.selected_member_ids.is_empty()
            && input.role_names.keys().any(|id| !input.selected_member_ids.contains(id)))
    {
        return Err(AppError::invalid("所选班底已变化，请重新选择"));
    }
    let keep_world = !input.selected_scene_ids.is_empty() || !input.selected_prop_ids.is_empty();
    super::casting::project_cast_for_selection(&mut ip, &input.selected_member_ids, &input.role_names, keep_world)?;
    let names = ip
        .members
        .iter()
        .filter(|m| input.selected_member_ids.is_empty() || input.selected_member_ids.contains(&m.id))
        .map(|m| m.name.trim())
        .collect::<Vec<_>>();
    if names.iter().any(|n| n.is_empty()) || names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err(AppError::invalid("请为演员填写不同的本剧角色名"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, false)?;
    let hash = input_fingerprint(input);
    let (existing_meta, prev_run) = ensure_draft_slot(&proj_dir, &hash)?;
    fs::create_dir_all(proj_dir.join("chapters")).map_err(|e| AppError::io(e.to_string()))?;
    fs::create_dir_all(proj_dir.join("drama")).map_err(|e| AppError::io(e.to_string()))?;
    fs::create_dir_all(proj_dir.join("state")).map_err(|e| AppError::io(e.to_string()))?;

    let now = utc_now_iso();
    let project_id = existing_meta
        .as_ref()
        .and_then(|m| m["project_id"].as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("proj-{}", uuid::Uuid::new_v4()));
    let attempt_request_id = format!("req-{}", uuid::Uuid::new_v4());
    let original_request_id = prev_run
        .as_ref()
        .and_then(|r| r["original_request_id"].as_str().or_else(|| r["request_id"].as_str()))
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| attempt_request_id.clone());
    let mut completed_phases: Vec<String> = prev_run
        .as_ref()
        .and_then(|r| r["completed_phases"].as_array())
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    if !completed_phases.iter().any(|p| p == "draft_prepared") {
        completed_phases.push("draft_prepared".into());
    }

    let lang = if input.content_language.trim().is_empty() { "zh-CN" } else { input.content_language.trim() };
    let profile = CreationProfile {
        adaptation_goal: if input.creative_mode.is_some() {
            Some(crate::novel::adaptation_goal::AdaptationGoal::for_short(input.adaptation_goal, story_type))
        } else { input.adaptation_goal },
        episode_length: (input.target_duration_sec > 0).then_some(crate::novel::cut_length::CutLength {
            seconds: input.target_duration_sec, mode: input.duration_mode.unwrap_or_default(),
        }),
        orientation: "ai_visual".into(),
        target_chapter_words: input.target_story_chars.clamp(450, 2000),
        content_language: lang.into(),
        ..Default::default()
    };
    atomic_write_json(&proj_dir.join("project.json"), &json!({
        "schema_version": "2.1",
        "project_id": project_id,
        "slug": input.slug,
        "series_title": ip.name,
        "project_mode": "ip_story",
        "story_type": story_type,
        "workflow_state": "draft",
        "ip_id": ip.id,
        "ip_name": ip.name,
        "episode_idea": input.episode_idea.trim(),
        "target_duration_sec": input.target_duration_sec,
        "missing_media_warnings": missing_media,
        "latest_chapter": 0,
        "creation_profile": profile,
        "created_at": existing_meta.as_ref().and_then(|m| m["created_at"].as_str()).unwrap_or(&now),
        "updated_at": now,
    }))?;
    atomic_write_json(&proj_dir.join("state").join("ip_run.json"), &json!({
        "original_request_id": original_request_id,
        "request_id": attempt_request_id,
        "original_input_hash": hash,
        "input_hash": hash,
        "phase": "draft_prepared",
        "completed_phases": completed_phases,
        "billing_ambiguous": false,
        "missing_media_warnings": missing_media,
        "updated_at": now,
    }))?;
    Ok(PreparedIpDraft {
        proj_dir,
        ip,
        missing_media,
        story_type,
        original_request_id,
        attempt_request_id,
        input_hash: hash,
        completed_phases,
    })
}
