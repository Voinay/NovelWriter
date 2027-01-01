//! 短片制作链路异步导演分镜与按需独立只读审读服务。
//!
//! 关键不变量：
//! 1. 零自动重试、零自动换模；网络等待期间绝不持有项目写锁，返回后复核上游版本变化并安全入分支；
//! 2. 导演分镜输出自动运行 0ms 确定性体检；独立只读审读绝不传作者技能或提示，绝不修改任何稿件。

use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::creative_context::apply_skills_for_role;
use super::prod_lint::lint_storyboard_full;
use super::prod_parser::{parse_review_reply, parse_storyboard_reply_full};
use super::prod_prompts::{
    build_director_payload, build_director_system_prompt, build_review_payload,
    build_review_system_prompt,
};
use super::prod_store_read::{
    next_storyboard_rev, prod_root, read_prod_manifest_strict, read_script_rev_strict,
    read_storyboard_rev_strict,
};
use super::prod_store_state::{assemble_production_state, compute_production_staleness};
use super::prod_store_write::load_or_default_manifest;
use super::prod_types::{
    compute_asset_roster, compute_total_duration_sec, storyboard_content_sha256_with_assets,
    FilmProductionState, FilmReviewRecord, ShortFilmSkillRole, ShortFilmStoryboardRevision,
};
use super::service::to_telemetry;
use super::store::{read_latest_commission_strict, read_current_selection_strict};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 基于当前活跃剧本生成结构化导演分镜入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateFilmStoryboardInput {
    pub slug: String,
    #[serde(default)]
    pub expected_script_rev: Option<u32>,
    #[serde(default)]
    pub expected_script_sha256: Option<String>,
    #[serde(default)]
    pub user_note: Option<String>,
}

/// 按需只读审读（剧本或分镜）入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFilmProductionInput {
    pub slug: String,
    pub target_kind: String,
    #[serde(default)]
    pub expected_rev: Option<u32>,
    #[serde(default)]
    pub expected_content_sha256: Option<String>,
}

/// 显式基于当前活跃剧本生成结构化导演分镜（含 0ms 确定性红灯体检）。
pub async fn generate_film_storyboard(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: GenerateFilmStoryboardInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<FilmProductionState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let p_manifest = read_prod_manifest_strict(&proj_dir)?
        .ok_or_else(|| AppError::invalid("尚未准备短片剧本，请先生成或直接导入剧本"))?;
    let active_script_rev = p_manifest
        .active_script_rev
        .ok_or_else(|| AppError::invalid("当前无活跃短片剧本"))?;
    if let Some(exp_rev) = input.expected_script_rev {
        if active_script_rev != exp_rev {
            return Err(AppError::invalid(format!(
                "当前活跃剧本已更新至 rev {active_script_rev}（预期 rev {exp_rev}），请刷新核对后再生成分镜"
            )));
        }
    }
    let script = read_script_rev_strict(&proj_dir, active_script_rev)?
        .ok_or_else(|| AppError::not_found("找不到当前活跃剧本文件"))?;
    if let Some(exp_sha) = input.expected_script_sha256.as_deref() {
        if script.content_sha256 != exp_sha.trim() {
            return Err(AppError::invalid("当前剧本内容摘要已变化，请刷新后再生成分镜"));
        }
    }
    let source_is_current = |commission: &super::ShortFilmCommission| -> AppResult<bool> {
        let selection = read_current_selection_strict(&proj_dir)?;
        Ok(!compute_production_staleness(
            &proj_dir, Some(commission), selection.as_ref(), Some(&script), None,
        ).has_any())
    };
    if !source_is_current(&comm)? {
        return Err(AppError::invalid("剧本依赖的委托或选稿已变化，请先核对原稿，未请求导演模型"));
    }
    let snap_active_sb_rev = p_manifest.active_storyboard_rev;

    let sys = build_director_system_prompt(&comm)?;
    let raw_payload = build_director_payload(
        workspace_root,
        &comm,
        latest_brief.as_ref(),
        &script,
        input.user_note.as_deref(),
    );
    let (user, manifest) =
        apply_skills_for_role(workspace_root, &comm, ShortFilmSkillRole::Director, raw_payload, true);
    let step = format!("short_film_storyboard_s{}", script.script_rev);
    emit_progress(app, &input.slug, "short_film_storyboard", "正在进行导演视听取舍并拆解逐镜分镜...", 35);

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_storyboard",
        55,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &user, true, Some(16384))
        .await?;
    check_root()?;

    let parsed = parse_storyboard_reply_full(&out.text, &script.title)?;
    let (title, director_plan, core_assets, shots, parse_warnings) = (
        parsed.title,
        parsed.director_plan,
        parsed.core_assets,
        parsed.shots,
        parsed.parse_warnings,
    );
    let total_duration_sec = compute_total_duration_sec(&shots);
    let asset_roster = compute_asset_roster(&shots);
    let lint_warnings = lint_storyboard_full(&shots, core_assets.as_deref(), &comm);
    let mut telemetry = to_telemetry(&step, "reasoning", &out);
    telemetry.skill_manifest = Some(manifest);

    let state = with_project_lock(&proj_dir, || {
        let (ws2, brief2) = verify_short_film_access(&proj_dir, true, None)?;
        let comm2 = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let now = utc_now_iso();
        let mut cur_manifest = load_or_default_manifest(&proj_dir, &now)?;
        let cur_script_ok = cur_manifest.active_script_rev == Some(script.script_rev)
            && read_script_rev_strict(&proj_dir, script.script_rev)?
                .is_some_and(|s| s.content_sha256 == script.content_sha256);

        let stale_branch = comm2.revision != comm.revision
            || comm2.commission_hash != comm.commission_hash
            || ensure_commission_brief_current(&ws2, &comm, brief2.as_ref()).is_err()
            || !cur_script_ok
            || !source_is_current(&comm2)?
            || cur_manifest.active_storyboard_rev != snap_active_sb_rev;
        let stale_reason = stale_branch.then(|| {
            "分镜生成期间上游剧本、选稿、委托或活跃分镜已变更，新分镜已安全存为分支，未覆盖当前工作稿。".into()
        });

        let rev = next_storyboard_rev(&proj_dir);
        let sha = storyboard_content_sha256_with_assets(
            &title,
            &director_plan,
            &shots,
            core_assets.as_deref(),
        );
        let mut anchor = script.source_anchor.clone();
        anchor.script_rev = Some(script.script_rev);
        anchor.script_content_sha256 = Some(script.content_sha256.clone());

        let doc = ShortFilmStoryboardRevision {
            storyboard_rev: rev,
            title: title.clone(),
            director_plan: director_plan.clone(),
            total_duration_sec,
            core_assets: core_assets.clone(),
            shots: shots.clone(),
            asset_roster: asset_roster.clone(),
            raw_text: out.text.clone(),
            parse_warnings: parse_warnings.clone(),
            lint_warnings: lint_warnings.clone(),
            content_sha256: sha,
            origin: "llm_director".into(),
            edited_by_user: false,
            source_anchor: anchor,
            parent_storyboard_rev: snap_active_sb_rev,
            note: None,
            created_at: now.clone(),
            stale_branch,
            stale_reason: stale_reason.clone(),
            telemetry: Some(telemetry),
        };
        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("storyboards").join(format!("rev_{rev:04}.json")),
            &serde_json::to_value(&doc).unwrap(),
        )?;
        if !stale_branch {
            cur_manifest.active_storyboard_rev = Some(rev);
            cur_manifest.updated_at = now;
            journal.write_json(
                &prod_root(&proj_dir).join("manifest.json"),
                &serde_json::to_value(&cur_manifest).unwrap(),
            )?;
        }
        let view = assemble_production_state(
            workspace_root,
            &proj_dir,
            &input.slug,
            stale_reason,
            stale_branch.then(|| "storyboard".into()),
            stale_branch.then_some(rev),
        )?;
        journal.commit();
        Ok(view)
    })?;
    emit_progress(app, &input.slug, "idle", "导演分镜与确定性体检已就绪。", 100);
    Ok(state)
}

/// 显式按需触发独立只读审读（仅提供建议，绝不注入作者技能，绝不自动改稿或阻断导出）。
pub async fn review_film_production(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: ReviewFilmProductionInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<FilmProductionState> {
    if !matches!(input.target_kind.as_str(), "script" | "storyboard") {
        return Err(AppError::invalid("审读目标只能为 script 或 storyboard"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let p_manifest = read_prod_manifest_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未创建剧本或分镜"))?;

    let (target_rev, target_sha, payload) = if input.target_kind == "storyboard" {
        let rev = input
            .expected_rev
            .or(p_manifest.active_storyboard_rev)
            .ok_or_else(|| AppError::not_found("当前无可供审读的导演分镜"))?;
        let sb = read_storyboard_rev_strict(&proj_dir, rev)?
            .ok_or_else(|| AppError::not_found("找不到指定导演分镜版本"))?;
        if let Some(exp) = input.expected_content_sha256.as_deref() {
            if sb.content_sha256 != exp.trim() {
                return Err(AppError::invalid("分镜版本已变更，请刷新后再发起审读"));
            }
        }
        (rev, sb.content_sha256.clone(), build_review_payload(workspace_root, &comm, latest_brief.as_ref(), None, Some(&sb)))
    } else {
        let rev = input
            .expected_rev
            .or(p_manifest.active_script_rev)
            .ok_or_else(|| AppError::not_found("当前无可供审读的短片剧本"))?;
        let sc = read_script_rev_strict(&proj_dir, rev)?
            .ok_or_else(|| AppError::not_found("找不到指定剧本版本"))?;
        if let Some(exp) = input.expected_content_sha256.as_deref() {
            if sc.content_sha256 != exp.trim() {
                return Err(AppError::invalid("剧本版本已变更，请刷新后再发起审读"));
            }
        }
        (rev, sc.content_sha256.clone(), build_review_payload(workspace_root, &comm, latest_brief.as_ref(), Some(&sc), None))
    };

    let sys = build_review_system_prompt(&input.target_kind)?;
    let step = format!("short_film_review_{}_r{}", input.target_kind, target_rev);
    emit_progress(app, &input.slug, "short_film_review", "正在以陌生观众视角独立只读审读...", 40);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_review",
        60,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &payload, true, Some(8192))
        .await?;
    check_root()?;

    let (overall_summary, strengths, findings) = parse_review_reply(&out.text);
    let telemetry = to_telemetry(&step, "reasoning", &out);
    let now = utc_now_iso();
    let review_id = format!("sfrev-{}-r{:04}-{}", input.target_kind, target_rev, &uuid::Uuid::new_v4().to_string()[..8]);
    let record = FilmReviewRecord {
        review_id: review_id.clone(),
        target_kind: input.target_kind.clone(),
        target_rev,
        target_content_sha256: target_sha,
        stale_after_edit: false,
        overall_summary,
        strengths,
        findings,
        raw_text: out.text,
        created_at: now,
        telemetry: Some(telemetry),
    };

    let state = with_project_lock(&proj_dir, || {
        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("reviews").join(format!("{review_id}.json")),
            &serde_json::to_value(&record).unwrap(),
        )?;
        let view = assemble_production_state(
            workspace_root,
            &proj_dir,
            &input.slug,
            Some("独立只读审读已完成（仅作参考建议，未自动改动任何稿件）。".into()),
            None,
            None,
        )?;
        journal.commit();
        Ok(view)
    })?;
    emit_progress(app, &input.slug, "idle", "独立只读审读已完成。", 100);
    Ok(state)
}
