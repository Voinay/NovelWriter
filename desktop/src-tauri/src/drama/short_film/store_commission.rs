//! 短片不可变委托升版保存（独立保留原始字节、同步最新 Brief 且绝不破坏宿主项目技能配置）。

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::access::{
    merge_synced_commission_fields, normalize_materials, verify_short_film_access,
};
use super::store::{
    assemble_workspace_state, read_latest_commission_strict, read_manifest_strict, sf_root,
};
use super::{
    compute_commission_hash, ShortFilmAuthScope, ShortFilmCommission, ShortFilmConstraints,
    ShortFilmMaterialInput, ShortFilmWorkspaceState,
};
use crate::drama::campaign::commit::CommitJournal;
use crate::drama::campaign::locks::with_project_lock;
use crate::drama::campaign::SoundConstraint;
use crate::novel::adaptation_goal::AdaptationGoal;
use crate::novel::cut_length::DurationMode;
use crate::novel::storage::utc_now_iso;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 保存新一版不可变委托入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveShortFilmCommissionInput {
    pub slug: String,
    pub expected_rev: u32,
    #[serde(default)]
    pub title: Option<String>,
    pub raw_request: String,
    #[serde(default)]
    pub materials: Vec<ShortFilmMaterialInput>,
    pub auth_scope: ShortFilmAuthScope,
    #[serde(default)]
    pub delivery_goal: Option<AdaptationGoal>,
    #[serde(default)]
    pub target_duration_sec: u32,
    #[serde(default)]
    pub duration_mode: Option<DurationMode>,
    #[serde(default)]
    pub sound: Option<SoundConstraint>,
    #[serde(default)]
    pub constraints: Option<ShortFilmConstraints>,
    #[serde(default)]
    pub enabled_skill_ids: Vec<String>,
    #[serde(default)]
    pub content_language: Option<String>,
    #[serde(default)]
    pub sync_latest_brief: bool,
    #[serde(default)]
    pub expected_brief_rev: Option<u32>,
}

/// 不可变保存新一版短片委托（保留原话与素材原始字节、真正同步最新 Brief、绝不破坏原项目技能配置）。
pub fn save_commission_revision(
    workspace_root: &Path,
    input: SaveShortFilmCommissionInput,
) -> AppResult<ShortFilmWorkspaceState> {
    if !input.sync_latest_brief
        && input.raw_request.trim().is_empty()
        && input.materials.iter().all(|m| m.content.trim().is_empty())
    {
        return Err(AppError::invalid("委托原话与资料不可同时为空"));
    }
    let proj_dir = resolve_project_dir(workspace_root, &input.slug, true)?;
    with_project_lock(&proj_dir, || {
        let brief_exp = input.sync_latest_brief.then_some(input.expected_brief_rev).flatten();
        let (ws, latest_brief) = verify_short_film_access(&proj_dir, true, brief_exp)?;
        let prev = read_latest_commission_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("找不到当前短片委托版本"))?;
        if prev.revision != input.expected_rev {
            return Err(AppError::invalid(format!(
                "短片委托已更新至 rev {}（预期 rev {}），请刷新核对后再保存",
                prev.revision, input.expected_rev
            )));
        }
        let now = utc_now_iso();
        let mut comm = if input.sync_latest_brief {
            let rec = latest_brief
                .as_ref()
                .ok_or_else(|| AppError::invalid("当前项目没有可同步的活动 Brief"))?;
            merge_synced_commission_fields(&proj_dir, &prev, &input, &ws.project_mode, rec)
        } else {
            ShortFilmCommission {
                revision: prev.revision + 1,
                commission_hash: String::new(),
                saved_at: String::new(),
                title: input
                    .title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| prev.title.clone()),
                story_type: prev.story_type.clone(),
                raw_request: input.raw_request.clone(),
                materials: normalize_materials(&input.materials),
                auth_scope: input.auth_scope,
                delivery_goal: input.delivery_goal,
                target_duration_sec: input.target_duration_sec,
                duration_mode: input.duration_mode,
                sound: input.sound.clone(),
                enabled_skill_ids: input.enabled_skill_ids.clone(),
                content_language: input
                    .content_language
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| prev.content_language.clone()),
                constraints: input.constraints.clone().unwrap_or(prev.constraints),
                ip_binding: prev.ip_binding,
                source_brief_ref: prev.source_brief_ref,
            }
        };
        comm.saved_at = now.clone();
        comm.commission_hash = compute_commission_hash(&comm);

        let mut manifest = read_manifest_strict(&proj_dir)?
            .ok_or_else(|| AppError::not_found("缺少短片清单文件"))?;
        manifest.current_commission_rev = comm.revision;
        manifest.updated_at = now;

        let mut journal = CommitJournal::new();
        journal.write_json(
            &sf_root(&proj_dir).join("commission").join(format!("rev_{:04}.json", comm.revision)),
            &serde_json::to_value(&comm).unwrap(),
        )?;
        journal.write_json(&sf_root(&proj_dir).join("manifest.json"), &serde_json::to_value(&manifest).unwrap())?;
        let view = assemble_workspace_state(&proj_dir, &input.slug, None, None)?;
        journal.commit();
        Ok(view)
    })
}
