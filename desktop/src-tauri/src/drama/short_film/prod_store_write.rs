//! 短片剧本同步写入（零调用直接导入已有剧本、手改剧本保存与乐观锁保护）。
//!
//! 关键不变量：
//! 1. 全部在 `with_project_lock` + `CommitJournal` 下原子落盘，绝不写 `chapters/ch_001.md`；
//! 2. 剧本正文仅用 `trim` 判空、完整保留原始字节；每次保存均追加新不可变版本号，绝不覆盖旧版。

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::access::{ensure_commission_brief_current, verify_short_film_access};
use super::prod_store_read::{
    next_script_rev, prod_root, read_prod_manifest_strict, read_script_rev_strict,
};
use super::prod_store_state::assemble_production_state;
use super::prod_types::{
    script_content_sha256, FilmProductionState, ProductionManifest, ProductionRevisionGuard,
    ProductionSourceAnchor, ShortFilmScriptRevision,
};
use super::store::read_latest_commission_strict;
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 零模型调用直接导入用户已有剧本入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFilmScriptInput {
    pub slug: String,
    pub title: String,
    pub script_text: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub expected_commission_rev: Option<u32>,
    /// 仅当当前活跃剧本仍是用户确认替换的版本时导入。空值要求没有活跃剧本。
    #[serde(default)]
    pub expected_active_script_rev: Option<u32>,
}

/// 人工编辑保存新一版剧本入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFilmScriptInput {
    pub slug: String,
    pub title: String,
    pub script_text: String,
    pub guard: ProductionRevisionGuard,
    #[serde(default)]
    pub note: Option<String>,
}

pub(crate) fn load_or_default_manifest(proj_dir: &Path, now: &str) -> AppResult<ProductionManifest> {
    Ok(read_prod_manifest_strict(proj_dir)?.unwrap_or(ProductionManifest {
        schema_version: "nw-short-film-prod/1.0".into(),
        active_script_rev: None,
        active_storyboard_rev: None,
        updated_at: now.into(),
    }))
}

/// 零模型调用直接导入已有剧本（不要求先选稿，保留原始字节）。
pub fn import_film_script(
    workspace_root: &Path,
    input: ImportFilmScriptInput,
) -> AppResult<FilmProductionState> {
    if input.script_text.trim().is_empty() {
        return Err(AppError::invalid("导入的剧本正文不能为空"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, None)?;
        let comm = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("尚未保存短片委托"))?;
        if let Some(exp) = input.expected_commission_rev {
            if comm.revision != exp {
                return Err(AppError::invalid(format!(
                    "短片委托已更新至 rev {}（预期 rev {exp}），请刷新后再导入剧本",
                    comm.revision
                )));
            }
        }
        ensure_commission_brief_current(&ws, &comm, latest_brief.as_ref())?;

        let now = utc_now_iso();
        let mut manifest = load_or_default_manifest(&proj_dir, &now)?;
        if manifest.active_script_rev != input.expected_active_script_rev {
            return Err(AppError::invalid("当前剧本已更新，请刷新后再确认导入"));
        }
        let rev = next_script_rev(&proj_dir);
        let title = if input.title.trim().is_empty() {
            comm.title.clone()
        } else {
            input.title.trim().to_string()
        };
        let sha = script_content_sha256(&title, &input.script_text);
        let anchor = ProductionSourceAnchor {
            source_kind: "imported_script".into(),
            commission_rev: comm.revision,
            commission_hash: comm.commission_hash.clone(),
            selection_id: None,
            selection_content_sha256: None,
            brief_rev: comm.source_brief_ref.as_ref().map(|b| b.brief_rev),
            brief_hash: comm.source_brief_ref.as_ref().map(|b| b.brief_hash.clone()),
            script_rev: None,
            script_content_sha256: None,
        };
        let doc = ShortFilmScriptRevision {
            script_rev: rev,
            title,
            script_text: input.script_text,
            content_sha256: sha,
            origin: "user_import".into(),
            edited_by_user: true,
            source_anchor: anchor,
            parent_script_rev: manifest.active_script_rev,
            note: input.note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            created_at: now.clone(),
            stale_branch: false,
            stale_reason: None,
            telemetry: None,
        };
        manifest.active_script_rev = Some(rev);
        manifest.updated_at = now;

        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("scripts").join(format!("rev_{rev:04}.json")),
            &serde_json::to_value(&doc).unwrap(),
        )?;
        journal.write_json(
            &prod_root(&proj_dir).join("manifest.json"),
            &serde_json::to_value(&manifest).unwrap(),
        )?;
        let view = assemble_production_state(
            workspace_root,
            &proj_dir,
            &input.slug,
            Some(format!("已直接导入剧本 rev {rev}，可直接进入导演分镜。")),
            None,
            None,
        )?;
        journal.commit();
        Ok(view)
    })
}

/// 人工编辑保存新一版剧本（带乐观锁保护，保留原始字节）。
pub fn save_film_script(
    workspace_root: &Path,
    input: SaveFilmScriptInput,
) -> AppResult<FilmProductionState> {
    if input.script_text.trim().is_empty() {
        return Err(AppError::invalid("剧本正文不能为空"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let _ = verify_short_film_access(&proj_dir, true, None)?;
        let manifest = read_prod_manifest_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("尚未创建任何短片剧本"))?;
        let active_rev = manifest
            .active_script_rev
            .ok_or_else(|| AppError::not_found("当前无活跃剧本版本"))?;
        if active_rev != input.guard.expected_rev {
            return Err(AppError::invalid(format!(
                "当前活跃剧本已更新至 rev {active_rev}（预期 rev {}），已拦截覆盖，请刷新核对",
                input.guard.expected_rev
            )));
        }
        let current = read_script_rev_strict(&proj_dir, active_rev)?
            .ok_or_else(|| AppError::not_found("找不到当前活跃剧本文件"))?;
        if current.content_sha256 != input.guard.expected_content_sha256.trim() {
            return Err(AppError::invalid("当前剧本内容摘要已变化，已拦截覆盖，请刷新核对"));
        }

        let now = utc_now_iso();
        let next_rev = next_script_rev(&proj_dir);
        let title = if input.title.trim().is_empty() {
            current.title.clone()
        } else {
            input.title.trim().to_string()
        };
        let sha = script_content_sha256(&title, &input.script_text);
        let doc = ShortFilmScriptRevision {
            script_rev: next_rev,
            title,
            script_text: input.script_text,
            content_sha256: sha,
            origin: "user_edit".into(),
            edited_by_user: true,
            source_anchor: current.source_anchor.clone(),
            parent_script_rev: Some(active_rev),
            note: input.note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            created_at: now.clone(),
            stale_branch: false,
            stale_reason: None,
            telemetry: None,
        };
        let mut next_manifest = manifest;
        next_manifest.active_script_rev = Some(next_rev);
        next_manifest.updated_at = now;

        let mut journal = CommitJournal::new();
        journal.write_json(
            &prod_root(&proj_dir).join("scripts").join(format!("rev_{next_rev:04}.json")),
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
            Some(format!("已保存手改剧本 rev {next_rev}（旧版 rev {active_rev} 已完整保留）。")),
            None,
            None,
        )?;
        journal.commit();
        Ok(view)
    })
}
