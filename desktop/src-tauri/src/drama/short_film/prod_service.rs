//! 短片制作链路异步编剧服务（由有效选稿生成完整可读短片剧本）。
//!
//! 关键不变量：
//! 1. 零自动重试、零自动换模；网络等待期间绝不持有项目写锁；
//! 2. 异步返回后在锁内复核 `root_revision`、Brief、委托、选稿与当前活跃剧本；中途变化安全落为 `staleBranch: true`；
//! 3. 绝不写 `chapters/ch_001.md`、绝不修改商业批准状态。

use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::AppHandle;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::creative_context::apply_skills_for_role;
use super::prod_parser::parse_script_reply;
use super::prod_prompts::{build_writer_payload, build_writer_system_prompt};
use super::prod_store_read::{next_script_rev, prod_root, read_prod_manifest_strict};
use super::prod_store_state::assemble_production_state;
use super::prod_store_write::load_or_default_manifest;
use super::prod_types::{
    script_content_sha256, FilmProductionState, ProductionSourceAnchor, ShortFilmScriptRevision,
    ShortFilmSkillRole,
};
use super::service::to_telemetry;
use super::store::{read_current_selection_strict, read_latest_commission_strict};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 从已选短片方向生成完整可读剧本入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateFilmScriptInput {
    pub slug: String,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
    #[serde(default)]
    pub expected_selection_id: Option<String>,
    #[serde(default)]
    pub user_note: Option<String>,
}

/// 显式生成短片剧本（依赖有效选稿，不写 `chapters/ch_001.md`）。
pub async fn generate_film_script(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: GenerateFilmScriptInput,
    check_root: impl Fn() -> AppResult<()>,
) -> AppResult<FilmProductionState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
    let comm = read_latest_commission_strict(&proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
    if let Some(exp) = input.expected_commission_rev {
        if comm.revision != exp {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {exp}），请刷新核对后再写剧本",
                comm.revision
            )));
        }
    }
    ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    let selection = read_current_selection_strict(&proj_dir)?
        .filter(|s| !s.revoked)
        .ok_or_else(|| AppError::invalid("尚未选定有效短片方向（请先选稿，或使用「直接导入剧本」）"))?;
    if let Some(exp_id) = input.expected_selection_id.as_deref() {
        if selection.selection_id != exp_id.trim() {
            return Err(AppError::invalid("当前选稿已切换，请刷新核对后再生成剧本"));
        }
    }
    if selection.commission_rev != comm.revision || selection.commission_hash != comm.commission_hash {
        return Err(AppError::invalid("当前选稿基于旧版委托，请基于最新委托重新确认选稿后再生成剧本"));
    }
    let snap_active_script_rev = read_prod_manifest_strict(&proj_dir)?.and_then(|m| m.active_script_rev);

    let sys = build_writer_system_prompt(&comm)?;
    let raw_payload = build_writer_payload(
        workspace_root,
        &comm,
        latest_brief.as_ref(),
        &selection,
        input.user_note.as_deref(),
    );
    let (user, manifest) =
        apply_skills_for_role(workspace_root, &comm, ShortFilmSkillRole::Writer, raw_payload, false);
    let step = format!("short_film_script_r{}", comm.revision);
    emit_progress(app, &input.slug, "short_film_script", "正在根据选定方向撰写短片剧本...", 35);

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        &input.slug,
        "short_film_script",
        55,
    );
    let out = client
        .single_shot_text("reasoning", &step, &sys, &user, false, Some(16384))
        .await?;
    check_root()?;
    if out.text.trim().is_empty() {
        return Err(AppError::llm("编剧模型未返回有效剧本正文，未自动重试"));
    }
    let fallback_title = selection.working_title.as_deref().unwrap_or(&comm.title);
    let (title, script_text) = parse_script_reply(&out.text, fallback_title);
    let mut telemetry = to_telemetry(&step, "reasoning", &out);
    telemetry.skill_manifest = Some(manifest);

    let state = with_project_lock(&proj_dir, || {
        let (ws2, brief2) = verify_short_film_access(&proj_dir, true, None)?;
        let comm2 = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少当前短片委托"))?;
        let sel2 = read_current_selection_strict(&proj_dir)?;
        let now = utc_now_iso();
        let mut p_manifest = load_or_default_manifest(&proj_dir, &now)?;

        let comm_changed = comm2.revision != comm.revision || comm2.commission_hash != comm.commission_hash;
        let brief_changed = ensure_commission_brief_current(&ws2, &comm, brief2.as_ref()).is_err();
        let sel_changed = sel2.as_ref().is_none_or(|s| {
            s.revoked || s.selection_id != selection.selection_id || s.content_sha256 != selection.content_sha256
        });
        let active_changed = p_manifest.active_script_rev != snap_active_script_rev;
        let stale_branch = comm_changed || brief_changed || sel_changed || active_changed;
        let stale_reason = stale_branch.then(|| {
            "剧本生成期间上游委托、选稿或活跃剧本已变更，新剧本已保存为历史分支，未覆盖当前工作稿。".into()
        });

        let rev = next_script_rev(&proj_dir);
        let sha = script_content_sha256(&title, &script_text);
        let doc = ShortFilmScriptRevision {
            script_rev: rev,
            title: title.clone(),
            script_text: script_text.clone(),
            content_sha256: sha,
            origin: "llm_writer".into(),
            edited_by_user: false,
            source_anchor: ProductionSourceAnchor {
                source_kind: "selection".into(),
                commission_rev: comm.revision,
                commission_hash: comm.commission_hash.clone(),
                selection_id: Some(selection.selection_id.clone()),
                selection_content_sha256: Some(selection.content_sha256.clone()),
                brief_rev: comm.source_brief_ref.as_ref().map(|b| b.brief_rev),
                brief_hash: comm.source_brief_ref.as_ref().map(|b| b.brief_hash.clone()),
                script_rev: None,
                script_content_sha256: None,
            },
            parent_script_rev: snap_active_script_rev,
            note: None,
            created_at: now.clone(),
            stale_branch,
            stale_reason: stale_reason.clone(),
            telemetry: Some(telemetry),
        };
        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("scripts").join(format!("rev_{rev:04}.json")),
            &serde_json::to_value(&doc).unwrap(),
        )?;
        if !stale_branch {
            p_manifest.active_script_rev = Some(rev);
            p_manifest.updated_at = now;
            journal.write_json(
                &prod_root(&proj_dir).join("manifest.json"),
                &serde_json::to_value(&p_manifest).unwrap(),
            )?;
        }
        let view = assemble_production_state(
            workspace_root,
            &proj_dir,
            &input.slug,
            stale_reason,
            stale_branch.then(|| "script".into()),
            stale_branch.then_some(rev),
        )?;
        journal.commit();
        Ok(view)
    })?;
    emit_progress(app, &input.slug, "idle", "短片剧本已就绪，可直接审阅编辑或进入导演分镜。", 100);
    Ok(state)
}
