//! 短片异步模型返回后的项目锁落盘（全面核对 Brief、委托、当前批次与候选版本变化）。
//!
//! 关键不变量：
//! 1. 异步生成返回时若 Brief、委托或活动批次已变化：仅保存为只读 `stale_branch`，绝不覆盖主指针；
//! 2. 异步推荐返回时若 Brief、委托、活动批次或候选修订/摘要已变化：明确拒绝写入，绝不错推给新稿。

use std::path::Path;

use super::access::{
    check_candidate_deterministic, ensure_commission_brief_current, verify_short_film_access,
};
use super::store::{
    assemble_workspace_state, read_batch_strict, read_latest_commission_strict,
    read_manifest_strict, read_pending_checks, sf_root,
};
use super::store_mutations::ensure_batch_matches_latest_commission;
use super::{
    PendingCheckItem, RecommendationRecord, ShortFilmBatch, ShortFilmCallTelemetry,
    ShortFilmCandidate, ShortFilmCommission, ShortFilmPitchMode, ShortFilmWorkspaceState,
    SourceBriefRef,
};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};

/// 异步生成模型返回后落盘（核对 Brief、委托与活动批次；任一变化仅入只读分支，绝不覆盖主指针）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn persist_generated_batch_locked(
    proj_dir: &Path,
    slug: &str,
    snapshot_comm: &ShortFilmCommission,
    snapshot_active_batch_id: Option<&str>,
    mode: ShortFilmPitchMode,
    candidates: Vec<ShortFilmCandidate>,
    parse_warnings: Vec<String>,
    telemetry: ShortFilmCallTelemetry,
) -> AppResult<ShortFilmWorkspaceState> {
    persist_generated_batch_with_note_locked(
        proj_dir,
        slug,
        snapshot_comm,
        snapshot_active_batch_id,
        mode,
        None,
        candidates,
        parse_warnings,
        telemetry,
    )
}

/// 异步生成模型返回后落盘（带可选 `source_note`，供定向微调/换方向记录来源说明）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn persist_generated_batch_with_note_locked(
    proj_dir: &Path,
    slug: &str,
    snapshot_comm: &ShortFilmCommission,
    snapshot_active_batch_id: Option<&str>,
    mode: ShortFilmPitchMode,
    source_note: Option<String>,
    mut candidates: Vec<ShortFilmCandidate>,
    parse_warnings: Vec<String>,
    telemetry: ShortFilmCallTelemetry,
) -> AppResult<ShortFilmWorkspaceState> {
    with_project_lock(proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(proj_dir, true, None)?;
        let latest_comm = read_latest_commission_strict(proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let manifest = read_manifest_strict(proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少短片清单"))?;

        let comm_changed = latest_comm.revision != snapshot_comm.revision
            || latest_comm.commission_hash != snapshot_comm.commission_hash;
        let brief_changed = ensure_commission_brief_current(&ws, snapshot_comm, latest_brief.as_ref()).is_err();
        let active_changed = manifest.active_batch_id.as_deref() != snapshot_active_batch_id;
        let stale_branch = comm_changed || brief_changed || active_changed;

        let stale_reason = stale_branch.then(|| {
            let mut reasons = Vec::new();
            if brief_changed {
                reasons.push("关联活动 Brief 已变更".to_string());
            }
            if comm_changed {
                reasons.push(format!("委托已由 rev {} 更新为 rev {}", snapshot_comm.revision, latest_comm.revision));
            }
            if active_changed {
                reasons.push("当前活动批次已切换或产生新稿".to_string());
            }
            format!("模型生成期间{}，本次结果已安全保存为分支，未覆盖当前工作区", reasons.join("、"))
        });

        for c in &mut candidates {
            c.check_findings = check_candidate_deterministic(
                c.working_title.as_deref(),
                c.idea_line.as_deref(),
                &c.synopsis,
                snapshot_comm,
                latest_brief.as_ref(),
            );
        }
        let now = utc_now_iso();
        let batch_id = format!("sfbatch-r{:04}-{}", snapshot_comm.revision, &uuid::Uuid::new_v4().to_string()[..8]);
        let batch = ShortFilmBatch {
            batch_id: batch_id.clone(),
            commission_rev: snapshot_comm.revision,
            commission_hash: snapshot_comm.commission_hash.clone(),
            origin: "llm_generate".into(),
            pitch_mode: Some(mode),
            source_note,
            created_at: now.clone(),
            updated_at: now.clone(),
            stale_branch,
            stale_reason: stale_reason.clone(),
            parse_warnings: parse_warnings.clone(),
            candidates,
            telemetry: Some(telemetry),
        };

        let mut journal = CommitJournal::new();
        journal.write_json(
            &sf_root(proj_dir).join("pitches").join("batches").join(format!("{batch_id}.json")),
            &serde_json::to_value(&batch).unwrap(),
        )?;
        if !parse_warnings.is_empty() {
            let mut checks = read_pending_checks(proj_dir);
            for w in &parse_warnings {
                checks.push(PendingCheckItem {
                    check_id: format!("chk-{}", &uuid::Uuid::new_v4().to_string()[..8]),
                    kind: "parse_warning".into(),
                    status: "open".into(),
                    source_stage: "pitch".into(),
                    summary: w.clone(),
                    evidence: Some(format!("批次 {batch_id}")),
                    related_candidate_id: None,
                    created_at: now.clone(),
                    updated_at: now.clone(),
                });
            }
            journal.write_json(&sf_root(proj_dir).join("ledger").join("pending_checks.json"), &serde_json::to_value(&checks).unwrap())?;
        }
        if !stale_branch {
            let mut next_manifest = manifest;
            next_manifest.active_batch_id = Some(batch_id.clone());
            next_manifest.updated_at = now;
            journal.write_json(&sf_root(proj_dir).join("manifest.json"), &serde_json::to_value(&next_manifest).unwrap())?;
        }
        let view = assemble_workspace_state(
            proj_dir,
            slug,
            stale_reason,
            stale_branch.then_some(batch_id),
        )?;
        journal.commit();
        Ok(view)
    })
}

/// 异步推荐返回后落盘（全面核对 Brief、委托、当前批次及候选 rev/摘要；任一变化明确拒绝，绝不错推）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn persist_recommendation_locked(
    proj_dir: &Path,
    slug: &str,
    rec: RecommendationRecord,
    snapshot_comm_hash: &str,
    snapshot_brief_ref: Option<&SourceBriefRef>,
    snapshot_active_batch_id: Option<&str>,
    snapshot_cands: &[(String, u32, String)],
) -> AppResult<ShortFilmWorkspaceState> {
    with_project_lock(proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(proj_dir, true, None)?;
        let latest_comm = read_latest_commission_strict(proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let manifest = read_manifest_strict(proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少短片清单"))?;
        let batch = read_batch_strict(proj_dir, &rec.batch_id)?
            .ok_or_else(|| AppError::not_found("找不到原候选批次"))?;

        ensure_commission_brief_current(&ws, &latest_comm, latest_brief.as_ref())?;
        if let Some(snap_b) = snapshot_brief_ref {
            let latest_ok = latest_brief
                .as_ref()
                .is_some_and(|lb| lb.revision == snap_b.brief_rev && lb.brief_hash == snap_b.brief_hash);
            if !latest_ok {
                return Err(AppError::invalid("推荐期间关联活动 Brief 已变更，已拒绝写入该迟到推荐，请同步后重评"));
            }
        }
        if latest_comm.revision != rec.commission_rev || latest_comm.commission_hash != snapshot_comm_hash {
            return Err(AppError::invalid("推荐期间短片委托已更新，已拒绝写入该迟到推荐，请基于新委托重评"));
        }
        ensure_batch_matches_latest_commission(&batch, &latest_comm, "写入匿名推荐")?;
        if manifest.active_batch_id.as_deref() != snapshot_active_batch_id
            || manifest.active_batch_id.as_deref() != Some(rec.batch_id.as_str())
        {
            return Err(AppError::invalid("推荐期间当前活动批次已切换，已拒绝写入该迟到推荐，避免错推"));
        }
        let cands_changed = batch.candidates.len() != snapshot_cands.len()
            || snapshot_cands.iter().any(|(cid, rev, sha)| {
                batch
                    .candidates
                    .iter()
                    .find(|c| c.candidate_id == *cid)
                    .is_none_or(|c| c.candidate_rev != *rev || c.content_sha256 != *sha)
            });
        if cands_changed {
            return Err(AppError::invalid("推荐期间批次内候选已被手改或恢复版本，已拒绝写入该迟到推荐，请基于最新稿件重评"));
        }

        let mut journal = CommitJournal::new();
        journal.write_json(
            &sf_root(proj_dir).join("pitches").join("recommendations").join(format!("{}.json", rec.recommendation_id)),
            &serde_json::to_value(&rec).unwrap(),
        )?;
        let view = assemble_workspace_state(proj_dir, slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}
