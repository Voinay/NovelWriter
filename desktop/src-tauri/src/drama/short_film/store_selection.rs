//! 短片工作来源显式选定、防错撤与历史批次/修订回看恢复。

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

use super::access::{
    check_candidate_deterministic, ensure_commission_brief_current, verify_short_film_access,
};
use super::store::{
    assemble_workspace_state, read_batch_strict, read_current_selection_strict,
    read_latest_commission_strict, read_manifest_strict, sf_root,
};
use super::store_mutations::{
    ensure_batch_matches_latest_commission, mark_recommendations_stale_in_journal,
    verify_candidate_guard,
};
use super::{
    CandidateRevisionSnapshot, ShortFilmMatchGuard, ShortFilmSelection, ShortFilmWorkspaceState,
};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 制片人显式选定某候选为当前工作来源入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectShortFilmSourceInput {
    pub slug: String,
    pub batch_id: String,
    pub candidate_id: String,
    pub guard: ShortFilmMatchGuard,
    #[serde(default)]
    pub note: Option<String>,
}

/// 历史回看与恢复入参（切换历史批次查看，或恢复候选历史修订）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreShortFilmVersionInput {
    pub slug: String,
    /// `"batch"` | `"candidate_rev"`
    pub target_kind: String,
    pub batch_id: String,
    #[serde(default)]
    pub candidate_id: Option<String>,
    #[serde(default)]
    pub target_candidate_rev: Option<u32>,
    #[serde(default)]
    pub guard: Option<ShortFilmMatchGuard>,
}

/// 制片人显式选定某份候选为当前工作来源（所见即所选，拒绝旧委托批次与过期 Brief，绝不写 `ch_001.md`）。
pub fn select_short_film_source(
    workspace_root: &Path,
    input: SelectShortFilmSourceInput,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
        let batch = read_batch_strict(&proj_dir, &input.batch_id)?
            .ok_or_else(|| AppError::not_found("找不到指定候选批次"))?;
        ensure_batch_matches_latest_commission(&batch, &comm, "采纳为当前委托来源")?;
        let cand = batch
            .candidates
            .iter()
            .find(|c| c.candidate_id == input.candidate_id)
            .ok_or_else(|| AppError::not_found("找不到指定候选"))?;
        verify_candidate_guard(&batch, cand, &input.guard)?;

        let prev = read_current_selection_strict(&proj_dir)?;
        let now = utc_now_iso();
        let sel_id = format!("sfsel-r{:04}-{}", comm.revision, &uuid::Uuid::new_v4().to_string()[..8]);
        let sel = ShortFilmSelection {
            selection_id: sel_id.clone(),
            commission_rev: comm.revision,
            commission_hash: comm.commission_hash.clone(),
            batch_id: batch.batch_id.clone(),
            candidate_id: cand.candidate_id.clone(),
            candidate_rev: cand.candidate_rev,
            content_sha256: cand.content_sha256.clone(),
            working_title: cand.working_title.clone(),
            idea_line: cand.idea_line.clone(),
            synopsis: cand.synopsis.clone(),
            selected_at: now.clone(),
            note: input.note.as_deref().unwrap_or("").to_string(),
            revoked: false,
            revoked_reason: None,
            revoked_at: None,
        };
        let sel_val = serde_json::to_value(&sel).unwrap();
        let sel_dir = sf_root(&proj_dir).join("selections");
        let mut journal = CommitJournal::new();
        journal.write_json(&sel_dir.join(format!("{sel_id}.json")), &sel_val)?;
        journal.write_json(&sel_dir.join("current.json"), &sel_val)?;
        journal.append_jsonl_line(
            &sel_dir.join("selection_events.jsonl"),
            &json!({
                "event": if prev.is_some() { "reselected" } else { "selected" },
                "selectionId": sel_id,
                "previousSelectionId": prev.as_ref().map(|p| p.selection_id.as_str()),
                "batchId": batch.batch_id,
                "candidateId": cand.candidate_id,
                "candidateRev": cand.candidate_rev,
                "occurredAt": now,
            }),
        )?;
        let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}

/// 撤回当前选定工作来源（校验可选 `expectedSelectionId` 防迟到误撤新选稿）。
pub fn revoke_short_film_selection(
    workspace_root: &Path,
    slug: &str,
    reason: &str,
    expected_selection_id: Option<&str>,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        let _ = verify_short_film_access(&proj_dir, true, None)?;
        let _ = read_latest_commission_strict(&proj_dir)?;
        let mut sel = read_current_selection_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("当前无已选定的短片工作来源"))?;
        if let Some(exp) = expected_selection_id.map(str::trim).filter(|s| !s.is_empty()) {
            if sel.selection_id != exp {
                return Err(AppError::invalid(format!(
                    "当前选定来源已变更为 {}（预期撤回 {exp}），已拦截错撤，请刷新后再操作",
                    sel.selection_id
                )));
            }
        }
        if sel.revoked {
            return Err(AppError::invalid("当前工作来源已处于撤销状态"));
        }
        let now = utc_now_iso();
        let why = if reason.trim().is_empty() { "制片人主动撤回选定".to_string() } else { reason.to_string() };
        sel.revoked = true;
        sel.revoked_reason = Some(why.clone());
        sel.revoked_at = Some(now.clone());

        let sel_dir = sf_root(&proj_dir).join("selections");
        let mut journal = CommitJournal::new();
        journal.write_json(&sel_dir.join("current.json"), &serde_json::to_value(&sel).unwrap())?;
        journal.append_jsonl_line(
            &sel_dir.join("selection_events.jsonl"),
            &json!({"event": "revoked", "selectionId": sel.selection_id, "reason": why, "occurredAt": now}),
        )?;
        let view = assemble_workspace_state(&proj_dir, slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}

/// 回看历史批次（仅切查看指针）或将候选历史修订恢复为新的递增版本（绝不丢手稿）。
pub fn restore_short_film_version(
    workspace_root: &Path,
    input: RestoreShortFilmVersionInput,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (_, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let mut batch = read_batch_strict(&proj_dir, &input.batch_id)?
            .ok_or_else(|| AppError::not_found("找不到指定历史批次"))?;
        let now = utc_now_iso();

        match input.target_kind.trim() {
            "batch" => {
                let mut manifest = read_manifest_strict(&proj_dir)?.ok_or_else(|| AppError::not_found("缺少短片清单"))?;
                manifest.active_batch_id = Some(batch.batch_id.clone());
                manifest.updated_at = now;
                let mut journal = CommitJournal::new();
                journal.write_json(&sf_root(&proj_dir).join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;
                let notice = if batch.commission_rev != comm.revision || batch.commission_hash != comm.commission_hash || batch.stale_branch {
                    Some(format!(
                        "已切换查看历史批次 {}（原属委托 rev {}）；旧批次仅供查看或显式另存到当前委托，不可直接推荐或采纳。",
                        batch.batch_id, batch.commission_rev
                    ))
                } else {
                    None
                };
                let view = assemble_workspace_state(&proj_dir, &input.slug, notice, None)?;
                journal.commit();
                Ok(view)
            }
            "candidate_rev" => {
                let cid = input.candidate_id.as_deref().ok_or_else(|| AppError::invalid("恢复候选修订须指定 candidateId"))?;
                let target_rev = input.target_candidate_rev.ok_or_else(|| AppError::invalid("恢复候选修订须指定 targetCandidateRev"))?;
                let guard = input.guard.as_ref().ok_or_else(|| AppError::invalid("恢复候选修订须提供当前可见版本 guard"))?;
                let idx = batch.candidates.iter().position(|c| c.candidate_id == cid).ok_or_else(|| AppError::not_found("找不到指定候选"))?;
                verify_candidate_guard(&batch, &batch.candidates[idx], guard)?;
                let snap = batch.candidates[idx]
                    .revisions
                    .iter()
                    .find(|r| r.candidate_rev == target_rev)
                    .cloned()
                    .ok_or_else(|| AppError::not_found(format!("找不到候选修订 rev {target_rev}")))?;

                let cand = &mut batch.candidates[idx];
                let next_rev = cand.candidate_rev.saturating_add(1);
                cand.working_title = snap.working_title.clone();
                cand.idea_line = snap.idea_line.clone();
                cand.synopsis = snap.synopsis.clone();
                cand.candidate_rev = next_rev;
                cand.content_sha256 = snap.content_sha256.clone();
                cand.edited_by_user = true;
                cand.check_findings = check_candidate_deterministic(
                    cand.working_title.as_deref(),
                    cand.idea_line.as_deref(),
                    &cand.synopsis,
                    &comm,
                    latest_brief.as_ref(),
                );
                cand.revisions.push(CandidateRevisionSnapshot {
                    candidate_rev: next_rev,
                    working_title: snap.working_title,
                    idea_line: snap.idea_line,
                    synopsis: snap.synopsis,
                    content_sha256: snap.content_sha256,
                    edited_by_user: true,
                    saved_at: now.clone(),
                    note: Some(format!("从 rev {target_rev} 恢复")),
                });
                batch.updated_at = now;

                let mut journal = CommitJournal::new();
                journal.write_json(
                    &sf_root(&proj_dir).join("pitches").join("batches").join(format!("{}.json", batch.batch_id)),
                    &serde_json::to_value(&batch).unwrap(),
                )?;
                mark_recommendations_stale_in_journal(&proj_dir, &batch.batch_id, &mut journal)?;
                let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
                journal.commit();
                Ok(view)
            }
            other => Err(AppError::invalid(format!("不支持的恢复目标类型：{other}"))),
        }
    })
}
