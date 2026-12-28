//! 可追溯交付包导出（严格读取冻结批准快照）与工作区全量状态汇总。
//!
//! 关键边界：
//! 1. 交付包严格从批准时冻结的字节快照生成，绝不回读后续可变提案草稿；
//! 2. 导出本地交付包仅进入 `exported`（或 `internal_review`），绝不写 `published` 或 IP 发布事记；
//! 3. 重复导出通过临时暂存目录原子替换，避免残留旧文件，并按渠道隔离独立清单。

use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use super::brief::{list_brief_revisions, read_latest_brief};
use super::checks::{evaluate_campaign_checks, evaluate_campaign_checks_at, today_utc_ymd};
use super::locks::{read_json_object_strict, with_project_lock};
use super::pitches::{read_current_approval, read_pitch_pack};
pub use super::publish::{confirm_campaign_publish, confirm_campaign_publish_at, list_ip_campaign_events};
use super::{CampaignWorkspaceState, DeliveryFileItem, DeliveryManifest};
use crate::novel::storage::{atomic_write_json, atomic_write_text, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

const EXCLUDED_CATEGORIES: &[&str] = &[
    "api_keys_and_credentials",
    "raw_actor_voice_references",
    "contracts_and_private_contacts",
    "absolute_local_paths",
    "rejected_or_unselected_pitches",
    "debug_and_runtime_logs",
    "other_client_materials",
];

fn normalize_export_mode(raw: &str) -> AppResult<&'static str> {
    match raw.trim() {
        "" | "release_export" => Ok("release_export"),
        "internal_review" => Ok("internal_review"),
        other => Err(AppError::invalid(format!("不支持的导出模式：{other}"))),
    }
}

fn channel_key_from(channel_note: &str) -> String {
    let trimmed = channel_note.trim();
    if trimmed.is_empty() {
        return "default".into();
    }
    let ascii: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(20)
        .collect();
    let hash = format!("{:x}", Sha256::digest(trimmed.as_bytes()));
    if ascii.is_empty() {
        format!("ch-{}", &hash[..8])
    } else {
        format!("{ascii}-{}", &hash[..6])
    }
}

fn verify_and_read_frozen(proj_dir: &Path, rel: &str, expected_sha: &str, label: &str) -> AppResult<String> {
    let bytes = fs::read(proj_dir.join(rel))
        .map_err(|_| AppError::invalid(format!("找不到已批准{label}冻结快照：{rel}")))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected_sha {
        return Err(AppError::invalid(format!("已批准{label}冻结快照摘要不一致，已拦截交付")));
    }
    String::from_utf8(bytes).map_err(|_| AppError::invalid(format!("已批准{label}快照非有效 UTF-8")))
}

/// 生成独立可追溯交付包（严格读取冻结批准字节；`internal_review` 仅作内部样稿，`release_export` 进入 `exported`）。
pub fn build_traceable_delivery(
    workspace_root: &Path,
    slug: &str,
    export_mode: &str,
    channel_note: &str,
) -> AppResult<DeliveryManifest> {
    build_traceable_delivery_at(workspace_root, slug, export_mode, channel_note, &today_utc_ymd())
}

/// 可注入测试日期的交付包构建入口。
pub fn build_traceable_delivery_at(
    workspace_root: &Path,
    slug: &str,
    export_mode: &str,
    channel_note: &str,
    today_ymd: &str,
) -> AppResult<DeliveryManifest> {
    let mode = normalize_export_mode(export_mode)?;
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        let latest = read_latest_brief(&proj_dir).ok_or_else(|| AppError::not_found("尚未保存活动 Brief"))?;
        let approval = read_current_approval(&proj_dir).ok_or_else(|| AppError::invalid("尚无有效批准记录，禁止交付"))?;
        let checks = evaluate_campaign_checks_at(&proj_dir, Some(&latest), None, Some(&approval), today_ymd);
        let permitted = if mode == "internal_review" {
            checks.can_internal_export
        } else {
            checks.can_release_export
        };
        if !permitted {
            return Err(AppError::invalid(format!(
                "交付前核查未通过，已拦截导出：{}",
                checks.hard_blockers.join("；")
            )));
        }

        let story_content = match (&approval.story_snapshot_rel, &approval.story_sha256) {
            (Some(rel), Some(sha)) if approval.delivery_kind != "copy_only" => {
                Some(verify_and_read_frozen(&proj_dir, rel, sha, "故事正文")?)
            }
            _ => None,
        };
        let copy_content = match (&approval.promo_copy_snapshot_rel, &approval.promo_copy_sha256) {
            (Some(rel), Some(sha)) => Some(verify_and_read_frozen(&proj_dir, rel, sha, "宣发文案")?),
            _ => None,
        };
        if approval.delivery_kind == "copy_only" && copy_content.as_deref().map(str::trim).unwrap_or("").is_empty() {
            return Err(AppError::invalid("纯文案冻结快照为空，禁止交付"));
        }
        if approval.delivery_kind != "copy_only" && story_content.as_deref().map(str::trim).unwrap_or("").is_empty() {
            return Err(AppError::invalid("故事正文冻结快照为空，禁止交付"));
        }

        let ch_key = channel_key_from(channel_note);
        let bundle_id = if mode == "release_export" && ch_key == "default" {
            approval.delivery_id.clone()
        } else {
            format!("{}-{}-{}", approval.delivery_id, mode, ch_key)
        };

        let deliveries_root = proj_dir.join("state").join("deliveries");
        fs::create_dir_all(&deliveries_root).map_err(|e| AppError::io(e.to_string()))?;
        let staging_dir = deliveries_root.join(format!(".staging-{}", &uuid::Uuid::new_v4().to_string()[..8]));
        fs::create_dir_all(&staging_dir).map_err(|e| AppError::io(e.to_string()))?;

        let mut files = Vec::new();
        let mut write_item = |role: &str, fname: &str, content: &str| -> AppResult<()> {
            atomic_write_text(&staging_dir.join(fname), content)?;
            let bytes = content.as_bytes();
            files.push(DeliveryFileItem {
                role: role.into(),
                rel_path: format!("state/deliveries/{bundle_id}/{fname}"),
                sha256: format!("{:x}", Sha256::digest(bytes)),
                bytes: bytes.len() as u64,
            });
            Ok(())
        };

        if let Some(ref story) = story_content {
            write_item("story", "story.md", story)?;
        }
        if let Some(ref copy) = copy_content {
            write_item("promo_copy", "promo_copy.md", copy)?;
        }
        let mode_banner = if mode == "internal_review" {
            "[INTERNAL_REVIEW_ONLY — 内部审阅样稿，未做正式对外放行，严禁直接外发]\n"
        } else {
            ""
        };
        let disclosure = format!(
            "{mode_banner}交付编号：{bundle_id}\n批准编号：{}\n批次编号：{}\n导出模式：{mode}\n适用渠道：{}\n广告可识别性标识要求：{}\n人工智能生成合成内容标识要求：{}\n说明：{}\n",
            approval.approval_id,
            approval.batch_id,
            if channel_note.trim().is_empty() { "按 Brief 既定渠道" } else { channel_note.trim() },
            if checks.ad_disclosure_required { "须按平台规范显著标注广告/商业合作" } else { "非商业广告（仍以实际发布主体为准）" },
            if checks.ai_label_required { "须按平台规范保留 AI 生成合成内容标识" } else { "未开启强制 AI 标识提示（请人工核实是否使用 AI 合成）" },
            checks.compliance_note
        );
        write_item("disclosure", "disclosure_note.txt", &disclosure)?;

        let mut req_ids: Vec<String> = latest.brief.acceptance_criteria.iter().map(|c| c.requirement_id.clone()).collect();
        if let Some(comm) = &latest.brief.commercial {
            for c in &comm.mandatory_claims {
                if !req_ids.contains(&c.requirement_id) {
                    req_ids.push(c.requirement_id.clone());
                }
            }
        }
        let meta_path = proj_dir.join("project.json");
        let mut meta = read_json_object_strict(&meta_path, "project.json")?.unwrap_or_else(|| json!({"slug": slug}));
        let project_id = meta["project_id"].as_str().unwrap_or(slug).to_string();
        let now = utc_now_iso();
        let release_status = if mode == "internal_review" { "internal_review" } else { "exported" };

        let manifest = DeliveryManifest {
            schema_version: "nw-delivery/2.0".into(),
            delivery_id: bundle_id.clone(),
            approval_id: approval.approval_id.clone(),
            batch_id: approval.batch_id.clone(),
            project_id,
            brief_rev: latest.revision,
            brief_hash: latest.brief_hash.clone(),
            pitch_id: approval.pitch_id.clone(),
            delivery_kind: approval.delivery_kind.clone(),
            export_mode: mode.into(),
            release_status: release_status.into(),
            channel_key: ch_key,
            created_at: now.clone(),
            published_at: None,
            channel_note: channel_note.trim().to_string(),
            ad_disclosure_required: checks.ad_disclosure_required,
            ai_label_required: checks.ai_label_required,
            requirement_ids: req_ids,
            files,
            excluded_categories: EXCLUDED_CATEGORIES.iter().map(|s| (*s).to_string()).collect(),
        };
        atomic_write_json(&staging_dir.join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;

        let final_dir = deliveries_root.join(&bundle_id);
        if final_dir.exists() {
            fs::remove_dir_all(&final_dir).map_err(|e| AppError::io(e.to_string()))?;
        }
        fs::rename(&staging_dir, &final_dir).map_err(|e| AppError::io(e.to_string()))?;

        if mode == "release_export" {
            if let Some(obj) = meta.as_object_mut() {
                if obj.get("workflow_state").and_then(|v| v.as_str()) != Some("published") {
                    obj.insert("workflow_state".into(), json!("exported"));
                }
                obj.insert("approved_delivery_id".into(), json!(bundle_id));
                obj.insert("updated_at".into(), json!(now));
            }
            atomic_write_json(&meta_path, &meta)?;
        }
        Ok(manifest)
    })
}

/// 列出该项目已生成的全部可追溯交付清单（倒序）。
pub fn list_project_deliveries(proj_dir: &Path) -> Vec<DeliveryManifest> {
    let mut list: Vec<DeliveryManifest> = fs::read_dir(proj_dir.join("state").join("deliveries"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_json_opt(&e.path().join("manifest.json")).and_then(|v| serde_json::from_value(v).ok()))
        .collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    list
}

/// 汇总单个项目的活动工作区全量状态（Brief / 三案 / 批准 / 核查 / 交付）。
pub fn get_campaign_workspace_state(workspace_root: &Path, slug: &str) -> AppResult<CampaignWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let brief_revisions = list_brief_revisions(&proj_dir);
    let latest_brief = read_latest_brief(&proj_dir);
    let latest_pitches = latest_brief.as_ref().and_then(|b| read_pitch_pack(&proj_dir, b.revision));
    let current_approval = read_current_approval(&proj_dir);
    let selected_pitch = match (&latest_pitches, &current_approval) {
        (Some(pack), Some(ap)) if ap.brief_rev == pack.brief_rev => pack.candidates.iter().find(|c| c.pitch_id == ap.pitch_id),
        (Some(pack), _) => pack.candidates.first(),
        _ => None,
    };
    let checks = evaluate_campaign_checks(&proj_dir, latest_brief.as_ref(), selected_pitch, current_approval.as_ref());
    let deliveries = list_project_deliveries(&proj_dir);
    Ok(CampaignWorkspaceState {
        latest_brief,
        brief_revisions,
        latest_pitches,
        current_approval,
        checks,
        deliveries,
    })
}
