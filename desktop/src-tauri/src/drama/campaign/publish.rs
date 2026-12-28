//! 独立正式发布确认（`published`）与跨项目按 IP 归组的幂等发布事记检索。
//!
//! 关键边界：
//! 1. 仅允许已导出的 `release_export` 交付包确认为对外发布，严禁将 `internal_review` 标为已发布；
//! 2. 发布前重新执行实时授权检查与交付包文件摘要核验，按 `delivery_id` 幂等写入 IP 事记。

use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use super::brief::read_latest_brief;
use super::checks::{evaluate_campaign_checks_at, today_utc_ymd};
use super::locks::{read_json_object_strict, with_project_lock};
use super::pitches::read_current_approval;
use super::{DeliveryManifest, IpEventEntry};
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{checked_projects_root, resolve_project_dir};

fn append_ip_event_idempotent(proj_dir: &Path, entry: &IpEventEntry) -> AppResult<()> {
    let dir = proj_dir.join("state").join("ip_events");
    fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
    let path = dir.join("events.jsonl");
    if let (Some(ref target_deliv), Ok(existing)) = (&entry.delivery_id, fs::read_to_string(&path)) {
        for line in existing.lines() {
            if let Ok(ev) = serde_json::from_str::<IpEventEntry>(line) {
                if ev.event_type == entry.event_type && ev.delivery_id.as_deref() == Some(target_deliv.as_str()) {
                    return Ok(());
                }
            }
        }
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| AppError::io(e.to_string()))?;
    let line = serde_json::to_string(entry).map_err(|e| AppError::io(e.to_string()))?;
    writeln!(f, "{line}").map_err(|e| AppError::io(e.to_string()))
}

/// 显式确认某份已导出的对外交付包正式发布（重新执行实时授权与文件完整性校验，幂等记录 IP 发布事记）。
pub fn confirm_campaign_publish(
    workspace_root: &Path,
    slug: &str,
    delivery_id: &str,
    channel_note: Option<&str>,
) -> AppResult<DeliveryManifest> {
    confirm_campaign_publish_at(workspace_root, slug, delivery_id, channel_note, &today_utc_ymd())
}

/// 可注入测试日期的正式发布确认入口。
pub fn confirm_campaign_publish_at(
    workspace_root: &Path,
    slug: &str,
    delivery_id: &str,
    channel_note: Option<&str>,
    today_ymd: &str,
) -> AppResult<DeliveryManifest> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        let manifest_path = proj_dir.join("state").join("deliveries").join(delivery_id).join("manifest.json");
        let manifest_val = read_json_object_strict(&manifest_path, "manifest.json")?
            .ok_or_else(|| AppError::not_found(format!("找不到交付包清单：{delivery_id}")))?;
        let mut manifest: DeliveryManifest = serde_json::from_value(manifest_val)
            .map_err(|e| AppError::invalid(format!("交付包清单解析失败：{e}")))?;

        if manifest.export_mode == "internal_review" {
            return Err(AppError::invalid("内部审阅样稿（internal_review）禁止确认为对外发布，请先导出正式交付包"));
        }
        let latest = read_latest_brief(&proj_dir).ok_or_else(|| AppError::not_found("尚未保存活动 Brief"))?;
        let approval = read_current_approval(&proj_dir).ok_or_else(|| AppError::invalid("当前无有效批准记录"))?;
        if manifest.approval_id != approval.approval_id
            || manifest.brief_rev != latest.revision
            || manifest.brief_hash != latest.brief_hash
        {
            return Err(AppError::invalid("该交付包与当前最新 Brief 或批准记录不匹配，已拦截发布"));
        }
        let checks = evaluate_campaign_checks_at(&proj_dir, Some(&latest), None, Some(&approval), today_ymd);
        if !checks.can_publish {
            return Err(AppError::invalid(format!(
                "实时发布前核查未通过，已拦截发布：{}",
                checks.hard_blockers.join("；")
            )));
        }
        for item in &manifest.files {
            let bytes = fs::read(proj_dir.join(&item.rel_path))
                .map_err(|_| AppError::invalid(format!("交付包文件缺失：{}", item.rel_path)))?;
            let actual = format!("{:x}", Sha256::digest(&bytes));
            if actual != item.sha256 {
                return Err(AppError::invalid(format!("交付包文件已被改动：{}", item.rel_path)));
            }
        }
        if manifest.release_status == "published" {
            return Ok(manifest);
        }

        let now = utc_now_iso();
        manifest.release_status = "published".into();
        manifest.published_at = Some(now.clone());
        if let Some(note) = channel_note.map(str::trim).filter(|s| !s.is_empty()) {
            manifest.channel_note = note.to_string();
        }
        atomic_write_json(&manifest_path, &serde_json::to_value(&manifest).unwrap())?;

        let meta_path = proj_dir.join("project.json");
        let mut meta = read_json_object_strict(&meta_path, "project.json")?.unwrap_or_else(|| json!({"slug": slug}));
        let project_id = meta["project_id"].as_str().unwrap_or(slug).to_string();
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("workflow_state".into(), json!("published"));
            obj.insert("approved_delivery_id".into(), json!(manifest.delivery_id));
            obj.insert("updated_at".into(), json!(now.clone()));
        }
        atomic_write_json(&meta_path, &meta)?;

        if let Some(ip_id) = &latest.brief.identity.primary_ip_id {
            let tags: Vec<String> = latest.brief.locked_story_facts.iter().take(3).map(|s| s.chars().take(24).collect()).collect();
            let ev = IpEventEntry {
                event_id: format!("ev-{}", &uuid::Uuid::new_v4().to_string()[..8]),
                event_type: "published".into(),
                ip_id: ip_id.clone(),
                co_ip_ids: latest.brief.identity.co_ip_ids.clone(),
                project_id,
                slug: slug.to_string(),
                title: approval.working_title.clone(),
                story_type: latest.brief.identity.story_type.clone(),
                delivery_id: Some(manifest.delivery_id.clone()),
                brief_rev: latest.revision,
                occurred_at: now,
                summary_tags: tags,
            };
            append_ip_event_idempotent(&proj_dir, &ev)?;
        }
        Ok(manifest)
    })
}

/// 按主 IP 或联名 IP 汇总跨项目轻量发布事记（绝不泄露客户 Brief 原文或私有素材）。
pub fn list_ip_campaign_events(workspace_root: &Path, ip_id: &str) -> AppResult<Vec<IpEventEntry>> {
    let root = checked_projects_root(workspace_root)?;
    let mut events = Vec::new();
    for entry in fs::read_dir(&root).ok().into_iter().flatten().flatten() {
        let p = entry.path().join("state").join("ip_events").join("events.jsonl");
        let Ok(raw) = fs::read_to_string(&p) else { continue };
        for line in raw.lines() {
            if let Ok(ev) = serde_json::from_str::<IpEventEntry>(line) {
                if ev.ip_id == ip_id || ev.co_ip_ids.iter().any(|c| c == ip_id) {
                    events.push(ev);
                }
            }
        }
    }
    events.sort_by(|a, b| b.occurred_at.cmp(&a.occurred_at));
    Ok(events)
}
