//! 短片制作工作区时效判定与全量视图组装（供只读查询、写命令回包及导出快照共用）。
//!
//! 关键不变量：
//! 1. 区分「源自选稿」与「直接导入剧本」两条路径的时效判定，导入剧本不强求先有选稿；
//! 2. 读取时实时用最新委托重算当前分镜的 0ms 红灯警示与三岗位技能披露。

use std::collections::BTreeMap;
use std::path::Path;

use super::access::{build_brief_sync_state, inspect_project_workspace};
use super::creative_context::evaluate_skills_for_commission;
use super::prod_lint::lint_storyboard_full;
use super::prod_store_read::{
    list_reviews, list_scripts_strict, list_storyboards_strict, read_prod_manifest_strict,
    read_script_rev_strict, read_storyboard_rev_strict,
};
use super::prod_types::{
    FilmProductionState, ProductionStaleness, ShortFilmScriptRevision, ShortFilmScriptSummary,
    ShortFilmSkillEvaluation, ShortFilmSkillRole, ShortFilmStoryboardRevision,
    ShortFilmStoryboardSummary,
};
use super::store::{
    read_current_selection_strict, read_latest_commission_strict, read_manifest_strict,
};
use super::{ShortFilmCommission, ShortFilmSelection};
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

/// 统一计算制作链路各环节的时效与过期态（供 UI、异步落盘与导出快照共用）。
pub(crate) fn compute_production_staleness(
    proj_dir: &Path,
    latest_comm: Option<&ShortFilmCommission>,
    selection: Option<&ShortFilmSelection>,
    active_script: Option<&ShortFilmScriptRevision>,
    active_storyboard: Option<&ShortFilmStoryboardRevision>,
) -> ProductionStaleness {
    let mut st = ProductionStaleness::default();
    let brief_sync = build_brief_sync_state(proj_dir, latest_comm);
    if brief_sync.outdated || (brief_sync.linked && !brief_sync.latest_brief_valid) {
        st.brief_outdated = true;
        st.reasons.push(
            brief_sync
                .message
                .unwrap_or_else(|| "关联活动 Brief 已更新或校验未通过，请先同步最新 Brief。".into()),
        );
    }

    let Some(comm) = latest_comm else {
        st.selection_missing_or_revoked = true;
        st.reasons.push("尚未保存短片委托。".into());
        return st;
    };

    let imported_script = active_script.is_some_and(|s| s.source_anchor.source_kind == "imported_script");
    if !imported_script {
        match selection {
            Some(sel) if !sel.revoked => {
                if sel.commission_rev != comm.revision || sel.commission_hash != comm.commission_hash {
                    st.selection_stale_for_commission = true;
                    st.reasons.push(format!(
                        "当前选稿基于旧版委托 rev {}（最新为 rev {}）。",
                        sel.commission_rev, comm.revision
                    ));
                }
                if let Some(sc) = active_script {
                    let mismatch = sc.source_anchor.selection_id.as_deref() != Some(sel.selection_id.as_str())
                        || sc.source_anchor.selection_content_sha256.as_deref() != Some(sel.content_sha256.as_str())
                        || sc.source_anchor.commission_rev != comm.revision
                        || sc.source_anchor.commission_hash != comm.commission_hash;
                    if mismatch {
                        st.script_stale_for_selection = true;
                        st.reasons.push("当前剧本所依据的选稿或委托已更新，请核对是否需要重新生成或调整剧本。".into());
                    }
                }
            }
            _ => {
                st.selection_missing_or_revoked = true;
                if active_script.is_some() {
                    st.script_stale_for_selection = true;
                    st.reasons.push("上游选稿已撤回或缺失，当前剧本已与有效选稿脱钩。".into());
                } else {
                    st.reasons.push("尚未选定短片方向，可先选稿，或直接导入已有剧本跳过选稿。".into());
                }
            }
        }
    } else if let Some(sc) = active_script {
        if sc.source_anchor.commission_rev != comm.revision
            || sc.source_anchor.commission_hash != comm.commission_hash
        {
            st.script_stale_for_selection = true;
            st.reasons.push(format!(
                "当前导入剧本绑定在委托 rev {}（最新为 rev {}）。",
                sc.source_anchor.commission_rev, comm.revision
            ));
        }
    }

    if let Some(sb) = active_storyboard {
        let sb_stale = match active_script {
            Some(sc) => {
                sb.source_anchor.script_rev != Some(sc.script_rev)
                    || sb.source_anchor.script_content_sha256.as_deref() != Some(sc.content_sha256.as_str())
                    || sb.source_anchor.commission_hash != comm.commission_hash
            }
            None => true,
        };
        if sb_stale {
            st.storyboard_stale_for_script = true;
            st.reasons.push("当前分镜对应的上游剧本或委托已变更，导出前请确认是否需要更新分镜。".into());
        }
    }

    st
}

fn evaluate_all_roles(
    workspace_root: &Path,
    comm: Option<&ShortFilmCommission>,
) -> BTreeMap<String, ShortFilmSkillEvaluation> {
    let mut map = BTreeMap::new();
    for (key, role, expect_json) in [
        ("idea", ShortFilmSkillRole::Idea, false),
        ("writer", ShortFilmSkillRole::Writer, false),
        ("director", ShortFilmSkillRole::Director, true),
    ] {
        let eval = match comm {
            Some(c) => evaluate_skills_for_commission(workspace_root, c, role, None, expect_json).1,
            None => ShortFilmSkillEvaluation {
                role,
                requested_ids: vec![],
                canonical_order_ids: vec![],
                injected_ids: vec![],
                truncated_ids: vec![],
                skipped: vec![],
                total_chars: 0,
                truncated: false,
            },
        };
        map.insert(key.into(), eval);
    }
    map
}

/// 纯只读读取短片制作工作区全量视图。
pub fn get_film_production_state(workspace_root: &Path, slug: &str) -> AppResult<FilmProductionState> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    assemble_production_state(workspace_root, &proj_dir, slug, None, None, None)
}

/// 从磁盘权威状态组装 `FilmProductionState`（供只读查询及全部写命令统一返回）。
pub(crate) fn assemble_production_state(
    workspace_root: &Path,
    proj_dir: &Path,
    slug: &str,
    last_notice: Option<String>,
    last_branch_kind: Option<String>,
    last_branch_rev: Option<u32>,
) -> AppResult<FilmProductionState> {
    let ws = inspect_project_workspace(proj_dir)?;
    let sf_manifest = read_manifest_strict(proj_dir)?;
    let enabled = ws.short_film_enabled && sf_manifest.as_ref().is_some_and(|m| m.enabled);
    if !enabled {
        return Ok(FilmProductionState {
            slug: slug.into(),
            enabled: false,
            staleness: ProductionStaleness::default(),
            active_script: None,
            script_revisions: vec![],
            active_storyboard: None,
            storyboard_revisions: vec![],
            reviews: vec![],
            skill_evaluations: evaluate_all_roles(workspace_root, None),
            last_notice,
            last_branch_kind,
            last_branch_rev,
        });
    }

    let latest_comm = read_latest_commission_strict(proj_dir)?;
    let selection = read_current_selection_strict(proj_dir)?;
    let p_manifest = read_prod_manifest_strict(proj_dir)?;
    let scripts = list_scripts_strict(proj_dir)?;
    let storyboards = list_storyboards_strict(proj_dir)?;

    let active_script_rev = p_manifest
        .as_ref()
        .and_then(|m| m.active_script_rev)
        .or_else(|| scripts.iter().find(|s| !s.stale_branch).map(|s| s.script_rev));
    let active_storyboard_rev = p_manifest
        .as_ref()
        .and_then(|m| m.active_storyboard_rev)
        .or_else(|| storyboards.iter().find(|s| !s.stale_branch).map(|s| s.storyboard_rev));

    let active_script = match active_script_rev {
        Some(rev) => read_script_rev_strict(proj_dir, rev)?,
        None => None,
    };
    let mut active_storyboard = match active_storyboard_rev {
        Some(rev) => read_storyboard_rev_strict(proj_dir, rev)?,
        None => None,
    };
    if let (Some(ref mut sb), Some(comm)) = (&mut active_storyboard, latest_comm.as_ref()) {
        sb.lint_warnings = lint_storyboard_full(&sb.shots, sb.core_assets.as_deref(), comm);
    }

    let staleness = compute_production_staleness(
        proj_dir,
        latest_comm.as_ref(),
        selection.as_ref(),
        active_script.as_ref(),
        active_storyboard.as_ref(),
    );
    let reviews = list_reviews(proj_dir, active_script.as_ref(), active_storyboard.as_ref());

    let script_revisions = scripts
        .iter()
        .map(|s| ShortFilmScriptSummary {
            script_rev: s.script_rev,
            title: s.title.clone(),
            origin: s.origin.clone(),
            edited_by_user: s.edited_by_user,
            created_at: s.created_at.clone(),
            stale_branch: s.stale_branch,
            is_active: active_script_rev == Some(s.script_rev),
            char_count: s.script_text.chars().count(),
        })
        .collect();
    let storyboard_revisions = storyboards
        .iter()
        .map(|sb| {
            let lints = latest_comm
                .as_ref()
                .map(|c| lint_storyboard_full(&sb.shots, sb.core_assets.as_deref(), c))
                .unwrap_or_else(|| sb.lint_warnings.clone());
            ShortFilmStoryboardSummary {
                storyboard_rev: sb.storyboard_rev,
                title: sb.title.clone(),
                origin: sb.origin.clone(),
                edited_by_user: sb.edited_by_user,
                shot_count: sb.shots.len(),
                total_duration_sec: sb.total_duration_sec,
                error_lint_count: lints.iter().filter(|w| w.severity == "error").count(),
                warning_lint_count: lints.iter().filter(|w| w.severity == "warning").count(),
                created_at: sb.created_at.clone(),
                stale_branch: sb.stale_branch,
                is_active: active_storyboard_rev == Some(sb.storyboard_rev),
            }
        })
        .collect();

    Ok(FilmProductionState {
        slug: slug.into(),
        enabled: true,
        staleness,
        active_script,
        script_revisions,
        active_storyboard,
        storyboard_revisions,
        reviews,
        skill_evaluations: evaluate_all_roles(workspace_root, latest_comm.as_ref()),
        last_notice,
        last_branch_kind,
        last_branch_rev,
    })
}
