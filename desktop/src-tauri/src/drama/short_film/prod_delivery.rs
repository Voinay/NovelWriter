//! 短片交付与导出桥接接口（供 Codex 负责的 `files/**` 与 `film_delivery_cmds` 同步调用）。
//!
//! 关键不变量：
//! 1. 同时提供持锁版本 `load_verified_delivery_snapshot_locked` 与自动加锁版本 `load_verified_delivery_snapshot`，避免重入死锁；
//! 2. 严格校验访问权限、委托、选稿（若非直接导入剧本）、剧本与分镜的 SHA-256 完整性及版本号；
//! 3. 默认拒绝过期或版本漂移的稿件导出（`allow_stale: false`），并在快照中同步附带 0ms 确定性体检警示。

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::prod_lint::lint_storyboard_full;
use super::prod_store_read::{
    read_prod_manifest_strict, read_script_rev_strict, read_storyboard_rev_strict,
};
use super::prod_store_state::compute_production_staleness;
use super::prod_types::{
    FilmStoryboardLintWarning, ProductionStaleness, ShortFilmScriptRevision,
    ShortFilmStoryboardRevision,
};
use super::store::{
    read_current_selection_strict, read_latest_commission_strict, read_pending_checks,
};
use super::{PendingCheckItem, ShortFilmCommission, ShortFilmSelection};
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::workspace_descriptor::WorkspaceDescriptor;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

fn default_true() -> bool {
    true
}

/// 导出前版本与时效校验入参（均为可选；传入即强校验）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmDeliveryVerifyInput {
    pub expected_commission_rev: Option<u32>,
    pub expected_selection_id: Option<String>,
    pub expected_script_rev: Option<u32>,
    pub expected_storyboard_rev: Option<u32>,
    /// 默认 true：导出分镜/AI-Canvas 包时要求存在且校验当前活跃分镜；纯剧本导出可置 false。
    #[serde(default = "default_true")]
    pub require_storyboard: bool,
    /// 默认 false：若 Brief/选稿/剧本存在过期或版本漂移则拒绝导出；用户显式确认按当前快照导出可置 true。
    pub allow_stale: bool,
}

impl Default for FilmDeliveryVerifyInput {
    fn default() -> Self {
        Self {
            expected_commission_rev: None,
            expected_selection_id: None,
            expected_script_rev: None,
            expected_storyboard_rev: None,
            require_storyboard: true,
            allow_stale: false,
        }
    }
}

/// 经项目锁与 SHA-256 严格核验后的短片制作权威快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedFilmDeliverySnapshot {
    pub slug: String,
    pub project_title: String,
    pub workspace: WorkspaceDescriptor,
    pub commission: ShortFilmCommission,
    pub selection: Option<ShortFilmSelection>,
    pub script: ShortFilmScriptRevision,
    pub storyboard: Option<ShortFilmStoryboardRevision>,
    pub staleness: ProductionStaleness,
    pub lint_warnings: Vec<FilmStoryboardLintWarning>,
    pub pending_checks: Vec<PendingCheckItem>,
}

/// 已持有项目锁时调用：同步校验访问权限、Brief、委托、选稿、剧本与分镜完整性并返回权威快照。
pub(crate) fn load_verified_delivery_snapshot_locked(
    proj_dir: &Path,
    slug: &str,
    verify: &FilmDeliveryVerifyInput,
) -> AppResult<VerifiedFilmDeliverySnapshot> {
    let (ws, latest_brief) = verify_short_film_access(proj_dir, true, None)?;
    let comm = read_latest_commission_strict(proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未保存短片委托，无法读取交付快照"))?;
    if let Some(exp) = verify.expected_commission_rev {
        if comm.revision != exp {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {exp}），已中止导出，请刷新核对",
                comm.revision
            )));
        }
    }
    if !verify.allow_stale {
        ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;
    }

    let selection = read_current_selection_strict(proj_dir)?;
    if let Some(exp_sel) = verify.expected_selection_id.as_deref() {
        let actual_id = selection.as_ref().filter(|s| !s.revoked).map(|s| s.selection_id.as_str());
        if actual_id != Some(exp_sel.trim()) {
            return Err(AppError::invalid("当前选稿已变更或已撤回，与导出预期不符"));
        }
    }

    let p_manifest = read_prod_manifest_strict(proj_dir)?
        .ok_or_else(|| AppError::not_found("尚未生成或导入短片剧本，无法导出"))?;
    let script_rev = p_manifest
        .active_script_rev
        .ok_or_else(|| AppError::not_found("当前无活跃短片剧本，无法导出"))?;
    if let Some(exp_sc) = verify.expected_script_rev {
        if script_rev != exp_sc {
            return Err(AppError::invalid(format!(
                "当前活跃剧本已更新至 rev {script_rev}（预期 rev {exp_sc}），已中止导出"
            )));
        }
    }
    let script = read_script_rev_strict(proj_dir, script_rev)?
        .ok_or_else(|| AppError::not_found("找不到当前活跃剧本文件"))?;

    // 仅交付剧本时，旧分镜不参与该次快照，也不影响新版剧本的交付。
    let include_board = verify.require_storyboard || verify.expected_storyboard_rev.is_some();
    let mut storyboard = match p_manifest.active_storyboard_rev.filter(|_| include_board) {
        Some(sb_rev) => {
            if let Some(exp_sb) = verify.expected_storyboard_rev {
                if sb_rev != exp_sb {
                    return Err(AppError::invalid(format!(
                        "当前活跃分镜已更新至 rev {sb_rev}（预期 rev {exp_sb}），已中止导出"
                    )));
                }
            }
            read_storyboard_rev_strict(proj_dir, sb_rev)?
        }
        None => {
            if verify.expected_storyboard_rev.is_some() {
                return Err(AppError::not_found("预期存在导演分镜，但当前尚未生成分镜"));
            }
            None
        }
    };
    if verify.require_storyboard && storyboard.is_none() {
        return Err(AppError::invalid("尚未生成导演分镜，请先生成分镜后再导出分镜/AI-Canvas 交付包"));
    }

    let lint_warnings = if let Some(ref mut sb) = storyboard {
        let lints = lint_storyboard_full(&sb.shots, sb.core_assets.as_deref(), &comm);
        sb.lint_warnings = lints.clone();
        lints
    } else {
        vec![]
    };

    let staleness = compute_production_staleness(
        proj_dir,
        Some(&comm),
        selection.as_ref(),
        Some(&script),
        storyboard.as_ref(),
    );
    if !verify.allow_stale && staleness.has_any() {
        return Err(AppError::invalid(format!(
            "上游委托、选稿或剧本存在未同步更新，已阻止按过期版本导出：{}",
            staleness.reasons.join("；")
        )));
    }

    let project_title = storyboard
        .as_ref()
        .map(|s| s.title.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if !script.title.trim().is_empty() {
                script.title.as_str()
            } else {
                comm.title.as_str()
            }
        })
        .to_string();

    Ok(VerifiedFilmDeliverySnapshot {
        slug: slug.into(),
        project_title,
        workspace: ws,
        commission: comm,
        selection: selection.filter(|s| !s.revoked),
        script,
        storyboard,
        staleness,
        lint_warnings,
        pending_checks: read_pending_checks(proj_dir),
    })
}

/// 自动加项目写锁并同步读取校验后的短片权威交付快照。
#[allow(dead_code)]
pub(crate) fn load_verified_delivery_snapshot(
    workspace_root: &Path,
    slug: &str,
    verify: &FilmDeliveryVerifyInput,
) -> AppResult<VerifiedFilmDeliverySnapshot> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || load_verified_delivery_snapshot_locked(&proj_dir, slug, verify))
}
