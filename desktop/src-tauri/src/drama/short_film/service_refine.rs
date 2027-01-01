//! 阶段 1 收口服务：0ms 技能预览、单稿按意见定向微调与换方向重出一稿。
//!
//! 关键不变量：
//! 1. 绝不修改原批次历史，每次微调或换向均落盘为新的不可变批次，并完整保留 `skillManifest` 遥测；
//! 2. 换方向严格只传前案一句话摘要，绝不喂整篇旧梗概；`Fidelity` 授权显式拒绝换方向；
//! 3. 零自动重试、零自动换模；异步返回时若上游委托/Brief/活动批次已变化，安全落入 `staleBranch` 分支。

use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::creative_context::{apply_skills_for_role, evaluate_skills_for_commission};
use super::parser::parse_pitch_reply;
use super::prompts::{
    build_commission_payload, build_refine_payload, build_refine_system_prompt,
    build_switch_direction_payload, build_switch_direction_system_prompt,
};
use super::service::to_telemetry;
use super::store::{read_batch_strict, read_latest_commission_strict, read_manifest_strict};
use super::store_async::persist_generated_batch_with_note_locked;
use super::store_mutations::{ensure_batch_matches_latest_commission, verify_candidate_guard};
use super::{
    PreviewShortFilmSkillsInput, ShortFilmAuthScope, ShortFilmMatchGuard, ShortFilmPitchMode,
    ShortFilmSkillEvaluation, ShortFilmSkillRole, ShortFilmWorkspaceState,
};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 单稿按意见定向微调入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefineShortFilmCandidateInput {
    pub slug: String,
    pub batch_id: String,
    pub candidate_id: String,
    pub guard: ShortFilmMatchGuard,
    pub instruction: String,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
}

/// 换方向重出一稿入参（仅传前案一句话方向，不传整篇旧梗概）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchShortFilmDirectionInput {
    pub slug: String,
    #[serde(default)]
    pub previous_idea_summaries: Vec<String>,
    #[serde(default)]
    pub avoid_note: Option<String>,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
}

/// 纯本地 0ms 预览当前委托在指定岗位下实际生效与被冲突护栏跳过的技能清单。
pub fn preview_short_film_skills(
    workspace_root: &Path,
    input: PreviewShortFilmSkillsInput,
) -> AppResult<ShortFilmSkillEvaluation> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let _ = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    let expect_json = input.role == ShortFilmSkillRole::Director;
    let (_used, eval, _manifest) = evaluate_skills_for_commission(
        workspace_root,
        &comm,
        input.role,
        input.override_skill_ids.as_deref(),
        expect_json,
    );
    Ok(eval)
}

/// 显式按用户意见对单稿做定向微调（保留原批次不变，新稿落新不可变批次）。
pub async fn refine_short_film_candidate(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: RefineShortFilmCandidateInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<ShortFilmWorkspaceState> {
    let instruction = input.instruction.trim();
    if instruction.is_empty() {
        return Err(AppError::invalid("请填写希望微调的具体意见"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    if let Some(exp) = input.expected_commission_rev {
        if comm.revision != exp {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {exp}），请刷新核对后再微调",
                comm.revision
            )));
        }
    }
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let snapshot_active_batch_id = read_manifest_strict(&proj_dir)?.and_then(|m| m.active_batch_id);
    let batch = read_batch_strict(&proj_dir, &input.batch_id)?
        .ok_or_else(|| AppError::not_found("找不到指定的候选批次"))?;
    ensure_batch_matches_latest_commission(&batch, &comm, "按意见微调")?;
    let cand = batch
        .candidates
        .iter()
        .find(|c| c.candidate_id == input.candidate_id)
        .ok_or_else(|| AppError::not_found("找不到指定的候选稿件"))?;
    verify_candidate_guard(&batch, cand, &input.guard)?;

    let sys = build_refine_system_prompt(&comm)?;
    let base_payload = build_commission_payload(workspace_root, &comm, latest_brief.as_ref(), None);
    let raw_payload = build_refine_payload(
        &base_payload,
        cand.working_title.as_deref(),
        cand.idea_line.as_deref(),
        &cand.synopsis,
        instruction,
    );
    let (user, manifest) =
        apply_skills_for_role(workspace_root, &comm, ShortFilmSkillRole::Idea, raw_payload, false);
    let mode = if comm.auth_scope == ShortFilmAuthScope::Fidelity {
        ShortFilmPitchMode::FidelityOnly
    } else {
        ShortFilmPitchMode::SingleFast
    };
    let step = format!("short_film_refine_r{}", comm.revision);
    emit_progress(app, &input.slug, "short_film_pitch", "正在按你的意见定向微调短片方向...", 35);

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_pitch",
        55,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &user, false, Some(16384))
        .await?;
    check_root()?;

    let (candidates, parse_warnings) = parse_pitch_reply(&out.text, mode);
    if candidates.is_empty() {
        return Err(AppError::llm("模型未返回有效修订正文，未自动重试"));
    }
    let mut telemetry = to_telemetry(&step, "reasoning", &out);
    telemetry.skill_manifest = Some(manifest);
    let note = format!("按意见微调：{}", instruction.chars().take(60).collect::<String>());
    let state = persist_generated_batch_with_note_locked(
        &proj_dir,
        &input.slug,
        &comm,
        snapshot_active_batch_id.as_deref(),
        mode,
        Some(note),
        candidates,
        parse_warnings,
        telemetry,
    )?;
    emit_progress(app, &input.slug, "idle", "定向微调已完成，原批次已完整保留。", 100);
    Ok(state)
}

/// 显式换方向重出一稿（只带前案一句话方向避雷同，绝不传整篇旧梗概）。
pub async fn switch_short_film_direction(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: SwitchShortFilmDirectionInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    if let Some(exp) = input.expected_commission_rev {
        if comm.revision != exp {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {exp}），请刷新核对后再换方向",
                comm.revision
            )));
        }
    }
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let sys = build_switch_direction_system_prompt(&comm)?;
    let snapshot_active_batch_id = read_manifest_strict(&proj_dir)?.and_then(|m| m.active_batch_id);

    // 若调用方未显式传入前案一句话，则自动仅提取当前活动批次每案的 idea_line 或首句（不传全文）。
    let mut prev_lines = input.previous_idea_summaries;
    if prev_lines.is_empty() {
        if let Some(active_id) = snapshot_active_batch_id.as_deref() {
            if let Some(batch) = read_batch_strict(&proj_dir, active_id)? {
                for c in &batch.candidates {
                    let summary = c
                        .idea_line
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| {
                            c.synopsis
                                .lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("")
                                .chars()
                                .take(80)
                                .collect()
                        });
                    if !summary.is_empty() {
                        prev_lines.push(summary);
                    }
                }
            }
        }
    }

    let base_payload = build_commission_payload(workspace_root, &comm, latest_brief.as_ref(), None);
    let raw_payload = build_switch_direction_payload(
        &base_payload,
        &prev_lines,
        input.avoid_note.as_deref(),
    );
    let (user, manifest) =
        apply_skills_for_role(workspace_root, &comm, ShortFilmSkillRole::Idea, raw_payload, false);
    let step = format!("short_film_switch_r{}", comm.revision);
    emit_progress(app, &input.slug, "short_film_pitch", "正在换个全新方向重出一稿...", 35);

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_pitch",
        55,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &user, false, Some(16384))
        .await?;
    check_root()?;

    let (candidates, parse_warnings) = parse_pitch_reply(&out.text, ShortFilmPitchMode::SingleFast);
    if candidates.is_empty() {
        return Err(AppError::llm("模型未返回有效新方向正文，未自动重试"));
    }
    let mut telemetry = to_telemetry(&step, "reasoning", &out);
    telemetry.skill_manifest = Some(manifest);
    let note = match input.avoid_note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => format!("换方向新稿：{}", n.chars().take(60).collect::<String>()),
        None => "换方向新稿（已回避前案方向）".into(),
    };
    let state = persist_generated_batch_with_note_locked(
        &proj_dir,
        &input.slug,
        &comm,
        snapshot_active_batch_id.as_deref(),
        ShortFilmPitchMode::SingleFast,
        Some(note),
        candidates,
        parse_warnings,
        telemetry,
    )?;
    emit_progress(app, &input.slug, "idle", "新方向短片稿已就绪。", 100);
    Ok(state)
}
