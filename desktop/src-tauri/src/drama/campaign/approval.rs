//! 活动提案独立批准、纯内存预检、多文件事务回滚提交与撤销审计日志。
//!
//! 关键不变量：
//! 1. 先在内存中完成全部规则校验、旧章摘要确认与角色交接预演，确认无冲突后再通过 `CommitJournal` 原子提交；
//! 2. 任意步骤校验失败或写入中断时自动回滚所有已写文件，绝不产生孤立快照、残缺章节或半截批准记录；
//! 3. 撤销批准不删除历史记录，仅更新指针并追加 `approval_events.jsonl` 审计事件。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use super::brief::{read_latest_brief, validate_brief};
use super::cast_handoff::prepare_cast_handoff;
use super::checks::{check_pitch_against_brief, check_pitch_non_empty};
use super::commit::CommitJournal;
use super::locks::{read_json_object_strict, with_project_lock};
use super::pitches::{read_pitch_pack, verify_pitch_match_strict};
use super::prompt::{build_structured_creative_intent, pitch_content_sha256};
use super::{PitchApproval, PitchCandidate, PitchMatchGuard};
use crate::novel::rewriter::backup_chapter_snapshot;
use crate::novel::storage::{list_chapter_numbers, read_json_opt, utc_now_iso};
use crate::novel::workspace_descriptor::describe_workspace;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 读取当前批准指针记录。
pub fn read_current_approval(proj_dir: &Path) -> Option<PitchApproval> {
    read_json_opt(&proj_dir.join("state").join("pitches").join("approval_current.json"))
        .and_then(|v| serde_json::from_value(v).ok())
}

fn derive_story_summary(pitch: &PitchCandidate) -> String {
    if let Some(explicit) = pitch.story_summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return explicit.chars().take(120).collect();
    }
    let first_line = pitch
        .story_draft
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .unwrap_or("");
    if first_line.is_empty() {
        return String::new();
    }
    let clipped: String = first_line.chars().take(80).collect();
    if first_line.chars().count() > 80 { format!("{clipped}…") } else { clipped }
}

fn upsert_first_chapter_outline(bible: &mut Value, title: &str, summary: &str) {
    let entry = json!({"chapter_num": 1, "title": title, "summary": summary});
    let mut list = bible
        .get("chapter_outline")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(pos) = list.iter().position(|x| x.get("chapter_num").and_then(Value::as_u64) == Some(1)) {
        list[pos] = entry;
    } else {
        list.insert(0, entry);
    }
    if let Some(obj) = bible.as_object_mut() {
        obj.insert("chapter_outline".into(), Value::Array(list));
    }
}

/// 显式批准某版 Brief 下的唯一提案：全量纯内存预检 + `CommitJournal` 原子提交（失败精确回滚）。
#[allow(clippy::too_many_arguments)]
pub fn approve_pitch(
    workspace_root: &Path,
    slug: &str,
    brief_rev: u32,
    pitch_id: &str,
    approver_note: &str,
    confirm_replace_sha256: Option<&str>,
    guard: &PitchMatchGuard,
) -> AppResult<PitchApproval> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        // 阶段 1：全部只读校验与内存文档构建（此阶段零磁盘写入）
        let existing_meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?.unwrap_or_else(|| json!({"slug": slug}));
        let existing_bible = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?.unwrap_or_else(|| json!({}));
        let ws = describe_workspace(&proj_dir, &existing_meta, &existing_bible, list_chapter_numbers(&proj_dir).len());
        if ws.metadata_conflict || ws.project_mode == "unknown_readonly" || ws.project_mode == "serial_novel" {
            return Err(AppError::invalid("当前项目为长篇连载、只读或元数据冲突状态，禁止批准活动提案覆盖章节"));
        }
        let latest = read_latest_brief(&proj_dir).ok_or_else(|| AppError::not_found("尚未保存活动 Brief"))?;
        if latest.revision != brief_rev {
            return Err(AppError::invalid(format!(
                "该提案基于旧版 Brief (rev {brief_rev})，当前最新为 rev {}，请重新生成或复核后再批准",
                latest.revision
            )));
        }
        let _ = validate_brief(&latest.brief)?;
        let pack = read_pitch_pack(&proj_dir, brief_rev).ok_or_else(|| AppError::not_found("找不到该版 Brief 的提案包"))?;
        if pack.brief_hash != latest.brief_hash {
            return Err(AppError::invalid("提案摘要与最新 Brief 不一致，禁止批准"));
        }
        let pitch = pack
            .candidates
            .iter()
            .find(|c| c.pitch_id == pitch_id)
            .ok_or_else(|| AppError::not_found("找不到指定的候选提案"))?;
        verify_pitch_match_strict(&pack, pitch, guard)?;
        let delivery_kind = latest.brief.duration_budget.delivery_kind.clone();
        if let Some(empty_err) = check_pitch_non_empty(pitch, &delivery_kind) {
            return Err(AppError::invalid(empty_err));
        }
        let (hard, _) = check_pitch_against_brief(pitch, &latest.brief);
        if !hard.is_empty() {
            return Err(AppError::invalid(format!("存在未解决的硬性阻断项：{}", hard.join("；"))));
        }

        let story_md = (!pitch.story_draft.trim().is_empty())
            .then(|| format!("# {}\n\n{}\n", pitch.working_title.trim(), pitch.story_draft.trim()));
        let copy_md = (!pitch.promo_copy.trim().is_empty())
            .then(|| format!("# {}\n\n{}\n", pitch.working_title.trim(), pitch.promo_copy.trim()));
        let story_sha256 = story_md.as_ref().map(|t| format!("{:x}", Sha256::digest(t.as_bytes())));
        let promo_copy_sha256 = copy_md.as_ref().map(|t| format!("{:x}", Sha256::digest(t.as_bytes())));

        let ch_path = proj_dir.join("chapters").join("ch_001.md");
        let mut needs_chapter_backup = false;
        let prepared_cast = if delivery_kind != "copy_only" {
            let new_sha = story_sha256.as_deref().ok_or_else(|| AppError::invalid("故事正文为空"))?;
            if ch_path.is_file() {
                let existing_bytes = fs::read(&ch_path).map_err(|e| AppError::io(e.to_string()))?;
                let existing_sha = format!("{:x}", Sha256::digest(&existing_bytes));
                if existing_sha != new_sha {
                    if confirm_replace_sha256.map(str::trim) != Some(existing_sha.as_str()) {
                        return Err(AppError::invalid(format!(
                            "检测到已有正文 chapters/ch_001.md（sha256: {existing_sha}），为防止误覆盖旧作品，请显式确认替换摘要后再批准"
                        )));
                    }
                    needs_chapter_backup = true;
                }
            }
            prepare_cast_handoff(workspace_root, &proj_dir, &latest.brief, &existing_bible)?
        } else {
            None
        };

        let now = utc_now_iso();
        let approval_id = format!("appr-r{:04}-{}", brief_rev, &uuid::Uuid::new_v4().to_string()[..8]);
        let delivery_id = format!("deliv-r{:04}-{}", brief_rev, &uuid::Uuid::new_v4().to_string()[..8]);
        let story_snapshot_rel = story_md.as_ref().map(|_| format!("state/pitches/approvals/{approval_id}_story.md"));
        let promo_copy_snapshot_rel = copy_md.as_ref().map(|_| format!("state/pitches/approvals/{approval_id}_copy.md"));

        let (source_rel, source_sha) = if delivery_kind == "copy_only" {
            (
                promo_copy_snapshot_rel.clone().ok_or_else(|| AppError::invalid("纯文案快照为空"))?,
                promo_copy_sha256.clone().ok_or_else(|| AppError::invalid("纯文案摘要为空"))?,
            )
        } else {
            ("chapters/ch_001.md".to_string(), story_sha256.clone().unwrap_or_default())
        };

        let next_bible = if delivery_kind != "copy_only" {
            let mut bible = existing_bible;
            let creative_intent = build_structured_creative_intent(&latest.brief);
            if let Some(obj) = bible.as_object_mut() {
                obj.insert("series_title".into(), json!(pitch.working_title.trim()));
                obj.insert("project_mode".into(), json!(latest.brief.identity.project_mode));
                obj.insert("story_type".into(), json!(latest.brief.identity.story_type));
                obj.insert("creative_intent".into(), json!(creative_intent));
                obj.insert("sound_constraints".into(), json!(latest.brief.sound));
                obj.insert("approved_brief_rev".into(), json!(brief_rev));
                obj.insert("approved_brief_hash".into(), json!(latest.brief_hash));
                obj.insert("approved_pitch_id".into(), json!(pitch_id));
                obj.insert("approved_batch_id".into(), json!(pack.batch_id));
                obj.insert("target_duration_sec".into(), json!(latest.brief.duration_budget.delivery_target_sec));
                obj.insert("story_budget_sec".into(), json!(latest.brief.duration_budget.story_budget_sec));
                if let Some(ip_id) = &latest.brief.identity.primary_ip_id { obj.insert("ip_id".into(), json!(ip_id)); }
                if let Some(ip_name) = &latest.brief.identity.primary_ip_name { obj.insert("ip_name".into(), json!(ip_name)); }
                if let Some(ref cast_doc) = prepared_cast {
                    obj.insert("characters".into(), cast_doc.bible_characters.clone());
                }
            }
            let summary = derive_story_summary(pitch);
            upsert_first_chapter_outline(&mut bible, pitch.working_title.trim(), &summary);
            Some(bible)
        } else {
            None
        };

        let prev_approval = read_current_approval(&proj_dir);
        let approval = PitchApproval {
            approval_id: approval_id.clone(),
            batch_id: pack.batch_id.clone(),
            candidate_rev: pitch.candidate_rev.max(1),
            pitch_content_sha256: if pitch.content_sha256.is_empty() { pitch_content_sha256(pitch) } else { pitch.content_sha256.clone() },
            working_title: pitch.working_title.trim().to_string(),
            brief_rev,
            brief_hash: latest.brief_hash.clone(),
            pitch_id: pitch_id.to_string(),
            delivery_id: delivery_id.clone(),
            delivery_kind: delivery_kind.clone(),
            approved_at: now.clone(),
            approver_note: approver_note.trim().to_string(),
            source_note: pitch.source_note.clone(),
            revoked: false,
            revoked_reason: None,
            source_rel_path: source_rel,
            source_sha256: source_sha,
            story_snapshot_rel: story_snapshot_rel.clone(),
            story_sha256,
            promo_copy_snapshot_rel: promo_copy_snapshot_rel.clone(),
            promo_copy_sha256,
        };
        let ap_val = serde_json::to_value(&approval).unwrap();

        let mut next_meta = existing_meta;
        if delivery_kind != "copy_only" {
            if !next_meta["creation_profile"].is_null() && !next_meta["creation_profile"].is_object() {
                return Err(AppError::invalid("项目创作配置损坏，未写入改编设置"));
            }
            let budget = &latest.brief.duration_budget;
            if budget.duration_mode.is_some() {
                next_meta["creation_profile"]["episodeLength"] = json!(budget.script_length());
            }
            if let Some(goal) = crate::novel::adaptation_goal::AdaptationGoal::for_project(
                latest.brief.adaptation_goal, &latest.brief.identity.story_type,
            ) {
                next_meta["creation_profile"]["adaptationGoal"] = json!(goal);
            } else if let Some(cp) = next_meta.get_mut("creation_profile").and_then(Value::as_object_mut) {
                if prev_approval.is_some() { cp.remove("adaptationGoal"); }
            }
        }
        if let Some(obj) = next_meta.as_object_mut() {
            obj.insert("series_title".into(), json!(pitch.working_title.trim()));
            obj.insert("approved_brief_rev".into(), json!(brief_rev));
            obj.insert("approved_pitch_id".into(), json!(pitch_id));
            obj.insert("approved_delivery_id".into(), json!(delivery_id));
            obj.insert("approved_approval_id".into(), json!(approval.approval_id));
            obj.insert("delivery_kind".into(), json!(delivery_kind));
            obj.insert("workflow_state".into(), json!("approved"));
            obj.insert("updated_at".into(), json!(now));
        }

        // 阶段 2：全量通过后通过 CommitJournal 统一落盘，任意写入失败立即逆序回滚全部文件
        if needs_chapter_backup {
            let _ = backup_chapter_snapshot(&proj_dir, 1)?;
        }
        let mut journal = CommitJournal::new();
        if let (Some(rel), Some(text)) = (&story_snapshot_rel, &story_md) {
            journal.write_text(&proj_dir.join(rel), text)?;
        }
        if let (Some(rel), Some(text)) = (&promo_copy_snapshot_rel, &copy_md) {
            journal.write_text(&proj_dir.join(rel), text)?;
        }
        if let Some(ref bible) = next_bible {
            if let Some(ref text) = story_md {
                journal.write_text(&ch_path, text)?;
            }
            if let Some(ref cast_doc) = prepared_cast {
                let drama_dir = proj_dir.join("drama");
                journal.write_json(&drama_dir.join("styled_assets.json"), &cast_doc.styled_assets)?;
                journal.write_json(&drama_dir.join("casting.json"), &cast_doc.casting_json)?;
            }
            journal.write_json(&proj_dir.join("story_bible.json"), bible)?;
        }
        let pitch_dir = proj_dir.join("state").join("pitches");
        journal.write_json(&pitch_dir.join("approvals").join(format!("{approval_id}.json")), &ap_val)?;
        journal.write_json(&pitch_dir.join("approval_current.json"), &ap_val)?;
        journal.write_json(&proj_dir.join("project.json"), &next_meta)?;
        journal.append_jsonl_line(&pitch_dir.join("approval_events.jsonl"), &json!({
            "event": if prev_approval.is_some() { "replaced" } else { "approved" },
            "approvalId": approval_id,
            "previousApprovalId": prev_approval.as_ref().map(|p| p.approval_id.as_str()),
            "batchId": approval.batch_id,
            "briefRev": brief_rev,
            "pitchId": pitch_id,
            "occurredAt": now,
        }))?;
        journal.commit();
        Ok(approval)
    })
}

/// 撤销当前批准（先读取并校验全部文件再启动 `CommitJournal` 写入，任意失败自动回滚）。
pub fn revoke_approval(workspace_root: &Path, slug: &str, reason: &str) -> AppResult<PitchApproval> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        // 阶段 1：先读取并严格校验全部输入文件（此阶段零磁盘写入）
        let mut approval = read_current_approval(&proj_dir).ok_or_else(|| AppError::not_found("当前无有效批准记录"))?;
        let mut meta_opt = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?;
        let now = utc_now_iso();
        let why = if reason.trim().is_empty() { "作者主动撤销批准".to_string() } else { reason.trim().to_string() };
        approval.revoked = true;
        approval.revoked_reason = Some(why.clone());
        if let Some(ref mut meta) = meta_opt {
            meta["workflow_state"] = json!("pitches_ready");
            meta["updated_at"] = json!(now);
        }

        // 阶段 2：统一经 CommitJournal 提交，任一步骤失败或提前返回均自动逆序回滚
        let pitch_dir = proj_dir.join("state").join("pitches");
        let mut journal = CommitJournal::new();
        journal.write_json(&pitch_dir.join("approval_current.json"), &serde_json::to_value(&approval).unwrap())?;
        if let Some(ref meta) = meta_opt {
            journal.write_json(&proj_dir.join("project.json"), meta)?;
        }
        journal.append_jsonl_line(&pitch_dir.join("approval_events.jsonl"), &json!({
            "event": "revoked",
            "approvalId": approval.approval_id,
            "briefRev": approval.brief_rev,
            "pitchId": approval.pitch_id,
            "reason": why,
            "occurredAt": now,
        }))?;
        journal.commit();
        Ok(approval)
    })
}
