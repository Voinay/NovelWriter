//! 短片导演分镜手改保存与剧本/分镜历史版本恢复（原子落盘、乐观锁与无阻断红灯重算）。
//!
//! 关键不变量：
//! 1. 人工编辑分镜时自动规范化镜号并重算总时长、资产表与 0ms 红灯警示，但绝不因警示阻断保存；
//! 2. 历史恢复一律另存为新的不可变活跃版本，永不删除或覆写历史手稿。

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::access::verify_short_film_access;
use super::prod_lint::lint_storyboard_full;
use super::prod_parser::normalize_shots;
use super::prod_refs::FilmCoreAsset;
use super::prod_store_read::{
    next_script_rev, next_storyboard_rev, prod_root, read_prod_manifest_strict,
    read_script_rev_strict, read_storyboard_rev_strict,
};
use super::prod_store_state::assemble_production_state;
use super::prod_store_write::load_or_default_manifest;
use super::prod_types::{
    compute_asset_roster, compute_total_duration_sec, storyboard_content_sha256_with_assets,
    FilmProductionState, FilmStoryboardShot, ProductionRevisionGuard, ShortFilmScriptRevision,
    ShortFilmStoryboardRevision,
};
use super::store::read_latest_commission_strict;
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 人工编辑保存新一版导演分镜入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFilmStoryboardInput {
    pub slug: String,
    pub title: String,
    pub director_plan: String,
    #[serde(default)]
    pub core_assets: Option<Vec<FilmCoreAsset>>,
    pub shots: Vec<FilmStoryboardShot>,
    pub guard: ProductionRevisionGuard,
    #[serde(default)]
    pub note: Option<String>,
}

/// 恢复历史剧本或分镜版本入参（另存为新活跃版本，不删历史）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreFilmProductionInput {
    pub slug: String,
    pub target_kind: String,
    pub target_rev: u32,
    #[serde(default)]
    pub note: Option<String>,
}

/// 人工编辑保存新一版分镜（带乐观锁保护；自动重算总时长、资产表与 0ms 红灯警示，不阻断保存）。
pub fn save_film_storyboard(
    workspace_root: &Path,
    mut input: SaveFilmStoryboardInput,
) -> AppResult<FilmProductionState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let _ = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
        let manifest = read_prod_manifest_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("尚未创建任何导演分镜"))?;
        let active_rev = manifest
            .active_storyboard_rev
            .ok_or_else(|| AppError::not_found("当前无活跃分镜版本"))?;
        if active_rev != input.guard.expected_rev {
            return Err(AppError::invalid(format!(
                "当前活跃分镜已更新至 rev {active_rev}（预期 rev {}），已拦截覆盖，请刷新核对",
                input.guard.expected_rev
            )));
        }
        let current = read_storyboard_rev_strict(&proj_dir, active_rev)?
            .ok_or_else(|| AppError::not_found("找不到当前活跃分镜文件"))?;
        if current.content_sha256 != input.guard.expected_content_sha256.trim() {
            return Err(AppError::invalid("当前分镜内容摘要已变化，已拦截覆盖，请刷新核对"));
        }

        normalize_shots(&mut input.shots);
        let title = if input.title.trim().is_empty() {
            current.title.clone()
        } else {
            input.title.trim().to_string()
        };
        let core_assets = input.core_assets.or_else(|| current.core_assets.clone());
        let total_duration_sec = compute_total_duration_sec(&input.shots);
        let asset_roster = compute_asset_roster(&input.shots);
        let lint_warnings = lint_storyboard_full(&input.shots, core_assets.as_deref(), &comm);
        let sha = storyboard_content_sha256_with_assets(
            &title,
            &input.director_plan,
            &input.shots,
            core_assets.as_deref(),
        );
        let raw_text = serde_json::to_string_pretty(&serde_json::json!({
            "title": title,
            "directorPlan": input.director_plan,
            "coreAssets": core_assets,
            "shots": input.shots,
        }))
        .unwrap_or_default();

        let now = utc_now_iso();
        let next_rev = next_storyboard_rev(&proj_dir);
        let doc = ShortFilmStoryboardRevision {
            storyboard_rev: next_rev,
            title,
            director_plan: input.director_plan,
            total_duration_sec,
            core_assets,
            shots: input.shots,
            asset_roster,
            raw_text,
            parse_warnings: vec![],
            lint_warnings,
            content_sha256: sha,
            origin: "user_edit".into(),
            edited_by_user: true,
            source_anchor: current.source_anchor.clone(),
            parent_storyboard_rev: Some(active_rev),
            note: input.note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            created_at: now.clone(),
            stale_branch: false,
            stale_reason: None,
            telemetry: None,
        };
        let mut next_manifest = manifest;
        next_manifest.active_storyboard_rev = Some(next_rev);
        next_manifest.updated_at = now;

        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("storyboards").join(format!("rev_{next_rev:04}.json")),
            &serde_json::to_value(&doc).unwrap(),
        )?;
        journal.write_json(
            &prod_root(&proj_dir).join("manifest.json"),
            &serde_json::to_value(&next_manifest).unwrap(),
        )?;
        let view = assemble_production_state(
            workspace_root,
            &proj_dir,
            &input.slug,
            Some(format!("已保存手改分镜 rev {next_rev}（旧版 rev {active_rev} 已保留）。")),
            None,
            None,
        )?;
        journal.commit();
        Ok(view)
    })
}

/// 将历史版本剧本或分镜恢复为新活跃版本（追加版本号，绝不删历史或覆盖手稿）。
pub fn restore_film_production(
    workspace_root: &Path,
    input: RestoreFilmProductionInput,
) -> AppResult<FilmProductionState> {
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let _ = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
        let now = utc_now_iso();
        let mut manifest = load_or_default_manifest(&proj_dir, &now)?;
        let mut journal = CommitJournal::new();
        let note = input
            .note
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("从历史版本 rev {} 恢复", input.target_rev));

        let notice = match input.target_kind.as_str() {
            "script" => {
                let src = read_script_rev_strict(&proj_dir, input.target_rev)?
                    .ok_or_else(|| AppError::not_found("找不到指定的历史剧本版本"))?;
                let new_rev = next_script_rev(&proj_dir);
                let restored = ShortFilmScriptRevision {
                    script_rev: new_rev,
                    origin: "restore".into(),
                    parent_script_rev: Some(src.script_rev),
                    note: Some(note),
                    created_at: now.clone(),
                    stale_branch: false,
                    stale_reason: None,
                    telemetry: None,
                    ..src
                };
                manifest.active_script_rev = Some(new_rev);
                manifest.updated_at = now;
                journal.write_json(
                    &prod_root(&proj_dir).join("scripts").join(format!("rev_{new_rev:04}.json")),
                    &serde_json::to_value(&restored).unwrap(),
                )?;
                format!("已将历史剧本 rev {} 恢复为新活跃版本 rev {new_rev}。", input.target_rev)
            }
            "storyboard" => {
                let src = read_storyboard_rev_strict(&proj_dir, input.target_rev)?
                    .ok_or_else(|| AppError::not_found("找不到指定的历史分镜版本"))?;
                let new_rev = next_storyboard_rev(&proj_dir);
                let lint_warnings = lint_storyboard_full(&src.shots, src.core_assets.as_deref(), &comm);
                let restored = ShortFilmStoryboardRevision {
                    storyboard_rev: new_rev,
                    origin: "restore".into(),
                    parent_storyboard_rev: Some(src.storyboard_rev),
                    lint_warnings,
                    note: Some(note),
                    created_at: now.clone(),
                    stale_branch: false,
                    stale_reason: None,
                    telemetry: None,
                    ..src
                };
                manifest.active_storyboard_rev = Some(new_rev);
                manifest.updated_at = now;
                journal.write_json(
                    &prod_root(&proj_dir).join("storyboards").join(format!("rev_{new_rev:04}.json")),
                    &serde_json::to_value(&restored).unwrap(),
                )?;
                format!("已将历史分镜 rev {} 恢复为新活跃版本 rev {new_rev}。", input.target_rev)
            }
            other => return Err(AppError::invalid(format!("不支持的恢复目标类型：{other}"))),
        };

        journal.write_json(
            &prod_root(&proj_dir).join("manifest.json"),
            &serde_json::to_value(&manifest).unwrap(),
        )?;
        let view = assemble_production_state(workspace_root, &proj_dir, &input.slug, Some(notice), None, None)?;
        journal.commit();
        Ok(view)
    })
}
