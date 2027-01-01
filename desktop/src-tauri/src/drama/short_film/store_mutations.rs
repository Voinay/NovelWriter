//! 短片候选批次导入、手改留痕与乐观锁/旧委托批次守卫。
//!
//! 关键不变量：
//! 1. 导入原稿与手改正文仅用 `trim` 判空，完整保留原始字节（含前后空白与换行）；
//! 2. 所有写操作在项目写锁下走严格读取与摘要校验，绝不覆盖损坏委托或陈旧稿件；
//! 3. 旧委托批次即使切回查看，也禁止直接推荐或采纳。

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

use super::access::{
    check_candidate_deterministic, ensure_commission_brief_current, verify_short_film_access,
};
use super::store::{
    assemble_workspace_state, list_recommendations, read_batch_strict,
    read_latest_commission_strict, read_manifest_strict, sf_root,
};
use super::{
    candidate_content_sha256, CandidateRevisionSnapshot, ShortFilmBatch, ShortFilmCandidate,
    ShortFilmCommission, ShortFilmMatchGuard, ShortFilmSelection, ShortFilmWorkspaceState,
};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 零模型调用：直接导入用户已有梗概/原稿入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportShortFilmSourceInput {
    pub slug: String,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
    #[serde(default)]
    pub working_title: Option<String>,
    #[serde(default)]
    pub idea_line: Option<String>,
    pub synopsis: String,
    #[serde(default)]
    pub source_note: Option<String>,
    #[serde(default)]
    pub select_immediately: bool,
}

/// 手改某份候选梗概入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateShortFilmCandidateInput {
    pub slug: String,
    pub batch_id: String,
    pub candidate_id: String,
    #[serde(default)]
    pub working_title: Option<String>,
    #[serde(default)]
    pub idea_line: Option<String>,
    pub synopsis: String,
    pub guard: ShortFilmMatchGuard,
    #[serde(default)]
    pub edit_note: Option<String>,
}

/// 校验可见批次、修订号与原始字节摘要（所见即所改 / 所见即所选）。
pub(crate) fn verify_candidate_guard(
    batch: &ShortFilmBatch,
    cand: &ShortFilmCandidate,
    guard: &ShortFilmMatchGuard,
) -> AppResult<()> {
    if batch.batch_id != guard.expected_batch_id.trim() {
        return Err(AppError::invalid(format!(
            "候选批次已变更（预期 {}，实际 {}），请刷新后核对再操作",
            guard.expected_batch_id, batch.batch_id
        )));
    }
    if cand.candidate_rev != guard.expected_candidate_rev {
        return Err(AppError::invalid(format!(
            "该候选已更新至 rev {}（你看到的是 rev {}），已拦截覆盖，请先刷新核对差异",
            cand.candidate_rev, guard.expected_candidate_rev
        )));
    }
    let actual_sha = candidate_content_sha256(
        cand.working_title.as_deref(),
        cand.idea_line.as_deref(),
        &cand.synopsis,
    );
    if actual_sha != guard.expected_content_sha256.trim() {
        return Err(AppError::invalid("候选内容摘要与磁盘最新稿不一致，已拦截操作，请先刷新"));
    }
    Ok(())
}

/// 强校验批次必须匹配当前最新委托版本（旧委托批次即使切回查看也不可推荐或采纳）。
pub(crate) fn ensure_batch_matches_latest_commission(
    batch: &ShortFilmBatch,
    latest: &ShortFilmCommission,
    action_label: &str,
) -> AppResult<()> {
    if batch.stale_branch
        || batch.commission_rev != latest.revision
        || batch.commission_hash != latest.commission_hash
    {
        return Err(AppError::invalid(format!(
            "该批次属于旧委托版本（rev {}），当前最新委托为 rev {}；旧批次仅支持查看或显式另存到当前委托，禁止直接{action_label}",
            batch.commission_rev, latest.revision
        )));
    }
    Ok(())
}

pub(crate) fn mark_recommendations_stale_in_journal(
    proj_dir: &Path,
    batch_id: &str,
    journal: &mut CommitJournal,
) -> AppResult<()> {
    for mut rec in list_recommendations(proj_dir, Some(batch_id)) {
        if !rec.stale_after_edit {
            rec.stale_after_edit = true;
            let p = sf_root(proj_dir)
                .join("pitches")
                .join("recommendations")
                .join(format!("{}.json", rec.recommendation_id));
            journal.write_json(&p, &serde_json::to_value(&rec).unwrap())?;
        }
    }
    Ok(())
}

/// 零调用直接导入用户原稿/已有梗概（保留原始字节、校验 `expectedCommissionRev` 与 Brief 未过期）。
pub fn import_source_draft(
    workspace_root: &Path,
    input: ImportShortFilmSourceInput,
) -> AppResult<ShortFilmWorkspaceState> {
    if input.synopsis.trim().is_empty() {
        return Err(AppError::invalid("请提供要导入的完整梗概或原稿正文"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        if let Some(exp) = input.expected_commission_rev {
            if comm.revision != exp {
                return Err(AppError::invalid(format!(
                    "委托已更新至 rev {}（预期 rev {exp}），请刷新核对后再导入原稿",
                    comm.revision
                )));
            }
        }
        ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
        let now = utc_now_iso();
        let title = input.working_title.as_deref().filter(|s| !s.trim().is_empty()).map(String::from);
        let idea = input.idea_line.as_deref().filter(|s| !s.trim().is_empty()).map(String::from);
        let syn = input.synopsis;
        let sha = candidate_content_sha256(title.as_deref(), idea.as_deref(), &syn);
        let findings = check_candidate_deterministic(title.as_deref(), idea.as_deref(), &syn, &comm, latest_brief.as_ref());
        let batch_id = format!("sfbatch-r{:04}-{}", comm.revision, &uuid::Uuid::new_v4().to_string()[..8]);
        let snap = CandidateRevisionSnapshot {
            candidate_rev: 1,
            working_title: title.clone(),
            idea_line: idea.clone(),
            synopsis: syn.clone(),
            content_sha256: sha.clone(),
            edited_by_user: true,
            saved_at: now.clone(),
            note: Some("用户直接导入原稿（0 模型调用）".into()),
        };
        let cand = ShortFilmCandidate {
            candidate_id: "cand-1".into(),
            slot_label: "导入原稿".into(),
            working_title: title.clone(),
            idea_line: idea.clone(),
            synopsis: syn.clone(),
            raw_text: syn.clone(),
            candidate_rev: 1,
            content_sha256: sha.clone(),
            edited_by_user: true,
            check_findings: findings,
            revisions: vec![snap],
        };
        let batch = ShortFilmBatch {
            batch_id: batch_id.clone(),
            commission_rev: comm.revision,
            commission_hash: comm.commission_hash.clone(),
            origin: "user_import".into(),
            pitch_mode: None,
            source_note: input.source_note.as_deref().filter(|s| !s.trim().is_empty()).map(String::from),
            created_at: now.clone(),
            updated_at: now.clone(),
            stale_branch: false,
            stale_reason: None,
            parse_warnings: vec![],
            candidates: vec![cand],
            telemetry: None,
        };
        let mut manifest = read_manifest_strict(&proj_dir)?.ok_or_else(|| AppError::not_found("缺少短片清单"))?;
        manifest.active_batch_id = Some(batch_id.clone());
        manifest.updated_at = now.clone();

        let mut journal = CommitJournal::new();
        journal.write_json(
            &sf_root(&proj_dir).join("pitches").join("batches").join(format!("{batch_id}.json")),
            &serde_json::to_value(&batch).unwrap(),
        )?;
        if input.select_immediately {
            let sel_id = format!("sfsel-r{:04}-{}", comm.revision, &uuid::Uuid::new_v4().to_string()[..8]);
            let sel = ShortFilmSelection {
                selection_id: sel_id.clone(),
                commission_rev: comm.revision,
                commission_hash: comm.commission_hash.clone(),
                batch_id: batch_id.clone(),
                candidate_id: "cand-1".into(),
                candidate_rev: 1,
                content_sha256: sha,
                working_title: title,
                idea_line: idea,
                synopsis: syn,
                selected_at: now.clone(),
                note: "导入原稿并设为当前工作来源".into(),
                revoked: false,
                revoked_reason: None,
                revoked_at: None,
            };
            let sel_val = serde_json::to_value(&sel).unwrap();
            let sel_dir = sf_root(&proj_dir).join("selections");
            journal.write_json(&sel_dir.join(format!("{sel_id}.json")), &sel_val)?;
            journal.write_json(&sel_dir.join("current.json"), &sel_val)?;
            journal.append_jsonl_line(
                &sel_dir.join("selection_events.jsonl"),
                &json!({"event": "selected_from_import", "selectionId": sel_id, "batchId": batch_id, "occurredAt": now}),
            )?;
        }
        journal.write_json(&sf_root(&proj_dir).join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;
        let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}

/// 手改某份候选梗概（保留原始字节、校验乐观锁、追加修订历史、标脏该批旧推荐）。
pub fn update_candidate_draft(
    workspace_root: &Path,
    input: UpdateShortFilmCandidateInput,
) -> AppResult<ShortFilmWorkspaceState> {
    if input.synopsis.trim().is_empty() {
        return Err(AppError::invalid("候选梗概正文不能为空"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (_, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let mut batch = read_batch_strict(&proj_dir, &input.batch_id)?
            .ok_or_else(|| AppError::not_found("找不到指定候选批次"))?;
        let idx = batch
            .candidates
            .iter()
            .position(|c| c.candidate_id == input.candidate_id)
            .ok_or_else(|| AppError::not_found("找不到指定候选"))?;
        verify_candidate_guard(&batch, &batch.candidates[idx], &input.guard)?;

        let now = utc_now_iso();
        let title = input.working_title.as_deref().filter(|s| !s.trim().is_empty()).map(String::from);
        let idea = input.idea_line.as_deref().filter(|s| !s.trim().is_empty()).map(String::from);
        let syn = input.synopsis;
        let sha = candidate_content_sha256(title.as_deref(), idea.as_deref(), &syn);
        let cand = &mut batch.candidates[idx];
        let next_rev = cand.candidate_rev.saturating_add(1);
        cand.working_title = title.clone();
        cand.idea_line = idea.clone();
        cand.synopsis = syn.clone();
        cand.candidate_rev = next_rev;
        cand.content_sha256 = sha.clone();
        cand.edited_by_user = true;
        cand.check_findings = check_candidate_deterministic(
            title.as_deref(),
            idea.as_deref(),
            &syn,
            &comm,
            latest_brief.as_ref(),
        );
        cand.revisions.push(CandidateRevisionSnapshot {
            candidate_rev: next_rev,
            working_title: title,
            idea_line: idea,
            synopsis: syn,
            content_sha256: sha,
            edited_by_user: true,
            saved_at: now.clone(),
            note: input.edit_note.as_deref().filter(|s| !s.trim().is_empty()).map(String::from),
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
    })
}
