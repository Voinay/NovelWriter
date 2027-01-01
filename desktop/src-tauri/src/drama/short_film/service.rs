//! 短片阶段 1 异步模型编排服务（显式用户触发、单次主端点直发、零自动重试与零自动换模）。
//!
//! 关键不变量：
//! 1. 调用模型前先校验准入、最新有效 Brief、委托完整性与旧批次禁令，并记录 `root_revision` 与当前批次快照；
//! 2. 模型调用期间不持项目写锁、不占磁盘通道；返回后复核 `root_revision`、Brief、委托、活动批次与稿件版本；
//! 3. 绝不静默重试、绝不自动切换备用模型；盲选坏回包至多沿原路由补问一次。

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use tauri::AppHandle;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::parser::parse_pitch_reply;
use super::prompts::{
    build_commission_payload, build_pitch_system_prompt, build_recommend_system_prompt,
};
use super::selection::{
    aggregate_recommendation, build_blind_ballot_packet, parse_blind_round_json, plan_blind_rounds,
};
use super::store::{read_batch_strict, read_latest_commission_strict, read_manifest_strict};
use super::store_async::{persist_generated_batch_locked, persist_recommendation_locked};
use super::store_mutations::ensure_batch_matches_latest_commission;
use super::{
    ShortFilmCallTelemetry, ShortFilmPitchMode, ShortFilmRecommendMode, ShortFilmWorkspaceState,
};
use crate::novel::llm::{emit_progress, LLMClient, SingleShotOutput};
use crate::novel::story_room::public_notes;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 显式生成短片创意候选批次入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateShortFilmPitchesInput {
    pub slug: String,
    pub mode: ShortFilmPitchMode,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
    #[serde(default)]
    pub user_note: Option<String>,
}

/// 显式触发独立匿名推荐 / 换序对照入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendShortFilmPitchesInput {
    pub slug: String,
    pub batch_id: String,
    pub mode: ShortFilmRecommendMode,
}

pub(crate) fn to_telemetry(step: &str, slot: &str, out: &SingleShotOutput) -> ShortFilmCallTelemetry {
    ShortFilmCallTelemetry {
        skill_manifest: None,
        step: step.to_string(),
        slot: slot.to_string(),
        model: out.model.clone(),
        provider: out.provider.clone(),
        protocol: out.protocol.clone(),
        requested_thinking: out.requested_thinking.clone(),
        reported_reasoning_tokens: None,
        reasoning_tier_verified: false,
        elapsed_sec: out.elapsed_sec,
        usage_present: false,
        prompt_tokens: None,
        completion_tokens: None,
        total_tokens: None,
    }
}

/// 显式触发短片创意生成（1 案 / 2 案 / 3 案 / 保真整理），发送前拒绝旧 Brief，零自动重试与零自动换模。
pub async fn generate_short_film_pitches(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: GenerateShortFilmPitchesInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    if let Some(exp) = input.expected_commission_rev {
        if comm.revision != exp {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {exp}），请刷新核对后再生成创意",
                comm.revision
            )));
        }
    }
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let snapshot_active_batch_id = read_manifest_strict(&proj_dir)?
        .and_then(|m| m.active_batch_id);

    let sys = build_pitch_system_prompt(&comm, input.mode)?;
    let payload = build_commission_payload(workspace_root, &comm, latest_brief.as_ref(), input.user_note.as_deref());
    let (user, manifest) = super::creative_context::apply_skills(workspace_root, &comm, payload);
    let step = format!("short_film_pitch_r{}", comm.revision);
    emit_progress(app, &input.slug, "short_film_pitch", "正在按当前委托生成短片方向...", 30);

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_pitch",
        50,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &user, false, Some(16384))
        .await?;
    check_root()?;

    let (candidates, parse_warnings) = parse_pitch_reply(&out.text, input.mode);
    if candidates.is_empty() {
        return Err(AppError::llm("模型未返回有效短片梗概正文，未自动重试"));
    }
    let mut telemetry = to_telemetry(&step, "reasoning", &out);
    telemetry.skill_manifest = Some(manifest);
    let state = persist_generated_batch_locked(
        &proj_dir,
        &input.slug,
        &comm,
        snapshot_active_batch_id.as_deref(),
        input.mode,
        candidates,
        parse_warnings,
        telemetry,
    )?;
    emit_progress(app, &input.slug, "idle", "短片方向已就绪，请审阅并决定是否选定。", 100);
    Ok(state)
}

/// 显式触发独立匿名盲选（单次随机乱序或换序多轮），发送前拒绝旧 Brief 与旧批次，返回时严查版本变化。
pub async fn recommend_short_film_pitches(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: RecommendShortFilmPitchesInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let manifest = read_manifest_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("缺少短片清单"))?;
    if manifest.active_batch_id.as_deref() != Some(input.batch_id.as_str()) {
        return Err(AppError::invalid("只能对当前活动批次发起匿名推荐，请先确认当前批次"));
    }
    let batch = read_batch_strict(&proj_dir, &input.batch_id)?
        .ok_or_else(|| AppError::not_found("找不到指定候选批次"))?;
    ensure_batch_matches_latest_commission(&batch, &comm, "发起匿名推荐")?;

    let cids: Vec<String> = batch.candidates.iter().map(|c| c.candidate_id.clone()).collect();
    let planned_rounds = plan_blind_rounds(&cids, input.mode, None)?;
    let comm_payload = build_commission_payload(workspace_root, &comm, latest_brief.as_ref(), None);
    let snapshot_cands: Vec<(String, u32, String)> = batch
        .candidates
        .iter()
        .map(|c| (c.candidate_id.clone(), c.candidate_rev, c.content_sha256.clone()))
        .collect();

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_recommend",
        40,
    );

    let mut completed_rounds = Vec::with_capacity(planned_rounds.len());
    for (idx, blind_map) in planned_rounds.into_iter().enumerate() {
        let round_no = (idx + 1) as u32;
        let labels: Vec<&str> = blind_map.keys().map(String::as_str).collect();
        let sys = build_recommend_system_prompt(&labels)?;
        let packet = build_blind_ballot_packet(&comm_payload, &batch.candidates, &blind_map);
        let step = format!("short_film_recommend_r{}_p{}", comm.revision, round_no);
        emit_progress(
            app,
            &input.slug,
            "short_film_recommend",
            &format!("正在进行第 {round_no} 轮独立匿名读稿..."),
            35 + (idx as u8) * 20,
        );

        let out = client
            .single_shot_text("reasoning", &step, &sys, &packet, true, Some(8192))
            .await?;
        check_root()?;
        let telem = to_telemetry(&step, "reasoning", &out);

        let parsed = match parse_blind_round_json(&out.text, round_no, &blind_map, Some(telem.clone())) {
            Ok(round) => round,
            Err(first_err) => {
                let prior_val = crate::novel::story_room::read_ballot(&out.text);
                let ask = json!({
                    "原任务": packet,
                    "上次公开意见": public_notes(&prior_val),
                    "需要补正": format!("上次返回缺少明确的单一裁决或存在自相矛盾（{first_err}）。请只返回一个合法 JSON 对象，verdict 只能为 pick/tie/reject，严禁与 excluded 冲突。"),
                });
                let repair_raw = client
                    .single_shot_same_route(
                        &out.route,
                        "reasoning",
                        &format!("{step}_clarify"),
                        &sys,
                        &ask.to_string(),
                        true,
                        Some(8192),
                    )
                    .await?;
                check_root()?;
                parse_blind_round_json(&repair_raw, round_no, &blind_map, Some(telem))
                    .map_err(|e| AppError::llm(format!("第 {round_no} 轮补正后仍无可解析选票（已保留全部候选供手选）：{e}")))?
            }
        };
        completed_rounds.push(parsed);
    }

    let record = aggregate_recommendation(&batch.batch_id, comm.revision, input.mode, completed_rounds)?;
    let state = persist_recommendation_locked(
        &proj_dir,
        &input.slug,
        record,
        &comm.commission_hash,
        comm.source_brief_ref.as_ref(),
        manifest.active_batch_id.as_deref(),
        &snapshot_cands,
    )?;
    emit_progress(app, &input.slug, "idle", "独立匿名推荐已完成（仅作参考，未自动选稿）。", 100);
    Ok(state)
}
