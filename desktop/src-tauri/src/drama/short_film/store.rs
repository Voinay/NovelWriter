//! 短片工作区严格只读索引与状态组装。
//!
//! 关键不变量：
//! 1. 清单、委托、批次、选定均走严格读取与摘要校验，文件损坏或被外部篡改立刻报错，绝不误覆盖或错用；
//! 2. 委托升版保存位于 `store_commission.rs` 并在此重导出，保持既有调用路径不变。

use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

use super::access::{build_brief_sync_state, inspect_project_workspace};
pub use super::store_commission::{save_commission_revision, SaveShortFilmCommissionInput};
use super::{
    candidate_content_sha256, compute_commission_hash, PendingCheckItem, RecommendationRecord,
    ShortFilmBatch, ShortFilmBatchSummary, ShortFilmCommission, ShortFilmManifest,
    ShortFilmSelection, ShortFilmWorkspaceState,
};
use crate::novel::storage::read_json_opt;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

pub(crate) fn sf_root(proj_dir: &Path) -> PathBuf {
    proj_dir.join("state").join("short_film")
}

fn read_typed_strict<T: for<'de> Deserialize<'de>>(path: &Path, label: &str) -> AppResult<Option<T>> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(AppError::io(format!("读取 {label} 失败（已拒绝按空状态覆盖）：{e}"))),
    };
    // 此处读取的磁盘记录均为对象。禁止 Serde 将数组按字段位置解释成清单或版本记录。
    if !raw.trim_start().starts_with('{') {
        return Err(AppError::invalid(format!("{label} 已损坏或格式非法，须为 JSON 对象")));
    }
    let val: T = serde_json::from_str(&raw)
        .map_err(|e| AppError::invalid(format!("{label} 已损坏或格式非法（已拒绝覆盖或误用）：{e}")))?;
    Ok(Some(val))
}

/// 供工作区路由与短片读写共用的清单状态，确保字段类型错误一律判定为损坏只读。
pub(crate) enum ManifestStatus {
    Missing,
    Valid { enabled: bool, current_commission_rev: u32 },
    Corrupted,
}

// 只接受历史精简版的已知字段，半写入的新版清单不能降级为旧版。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompactManifest {
    enabled: bool,
    #[serde(default)]
    current_commission_rev: u32,
    active_batch_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredManifest {
    Current(ShortFilmManifest),
    Compact(CompactManifest),
}

/// 路由、打开和写前检查共用此解析器。旧清单仅在内存补齐，实际保存时再记录更新时间。
pub(crate) fn read_manifest_strict(proj_dir: &Path) -> AppResult<Option<ShortFilmManifest>> {
    let path = sf_root(proj_dir).join("manifest.json");
    let stored = read_typed_strict(&path, "state/short_film/manifest.json")?;
    Ok(stored.map(|m| match m {
        StoredManifest::Current(m) => m,
        StoredManifest::Compact(m) => ShortFilmManifest {
            schema_version: "short-film/1.0".into(),
            enabled: m.enabled,
            current_commission_rev: m.current_commission_rev,
            active_batch_id: m.active_batch_id,
            updated_at: String::new(),
        },
    }))
}

/// 非递归读取清单，读取或解码失败时由工作台启用只读保护。
pub(crate) fn inspect_manifest_status(proj_dir: &Path) -> ManifestStatus {
    match read_manifest_strict(proj_dir) {
        Ok(None) => ManifestStatus::Missing,
        Ok(Some(m)) => ManifestStatus::Valid {
            enabled: m.enabled,
            current_commission_rev: m.current_commission_rev,
        },
        Err(_) => ManifestStatus::Corrupted,
    }
}

pub(crate) fn list_commission_revisions(proj_dir: &Path) -> Vec<u32> {
    let mut revs: Vec<u32> = fs::read_dir(sf_root(proj_dir).join("commission"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            name.strip_prefix("rev_")?.strip_suffix(".json")?.parse::<u32>().ok()
        })
        .collect();
    revs.sort();
    revs
}

/// 严格读取并校验指定版本委托（JSON 损坏、版本号不符或内容哈希被外部篡改立即报错）。
pub(crate) fn read_commission_rev_strict(proj_dir: &Path, rev: u32) -> AppResult<Option<ShortFilmCommission>> {
    let rel = format!("state/short_film/commission/rev_{rev:04}.json");
    let Some(comm): Option<ShortFilmCommission> =
        read_typed_strict(&sf_root(proj_dir).join("commission").join(format!("rev_{rev:04}.json")), &rel)?
    else {
        return Ok(None);
    };
    if comm.revision != rev {
        return Err(AppError::invalid(format!("{rel} 内部版本号（{}）与文件名不符，已拒绝使用", comm.revision)));
    }
    let expected_hash = compute_commission_hash(&comm);
    if comm.commission_hash != expected_hash {
        return Err(AppError::invalid(format!("{rel} 内容摘要校验失败（疑似被外部修改或损坏），已拒绝覆盖或误用")));
    }
    Ok(Some(comm))
}

/// 严格读取最新委托（核对 `manifest.current_commission_rev` 与磁盘版本一致及哈希完整）。
pub(crate) fn read_latest_commission_strict(proj_dir: &Path) -> AppResult<Option<ShortFilmCommission>> {
    let revs = list_commission_revisions(proj_dir);
    let manifest = read_manifest_strict(proj_dir)?;
    let target_rev = match (manifest.as_ref().map(|m| m.current_commission_rev), revs.last().copied()) {
        (Some(mrev), Some(drev)) if mrev > 0 && mrev != drev => {
            return Err(AppError::invalid(format!(
                "短片清单指向委托 rev {mrev}，但磁盘最新委托为 rev {drev}，状态不一致，已拒绝误用"
            )));
        }
        (Some(mrev), None) if mrev > 0 => {
            return Err(AppError::invalid(format!("短片清单指向委托 rev {mrev}，但委托文件缺失，已拒绝覆盖")));
        }
        (_, Some(drev)) => drev,
        _ => return Ok(None),
    };
    read_commission_rev_strict(proj_dir, target_rev)
}

/// 严格读取指定批次并校验候选内容摘要未遭外部篡改。
pub(crate) fn read_batch_strict(proj_dir: &Path, batch_id: &str) -> AppResult<Option<ShortFilmBatch>> {
    let clean = batch_id.trim();
    if clean.is_empty() || clean.contains('/') || clean.contains('\\') || clean.contains("..") {
        return Err(AppError::invalid("非法的批次编号"));
    }
    let rel = format!("state/short_film/pitches/batches/{clean}.json");
    let Some(batch): Option<ShortFilmBatch> =
        read_typed_strict(&sf_root(proj_dir).join("pitches").join("batches").join(format!("{clean}.json")), &rel)?
    else {
        return Ok(None);
    };
    if batch.batch_id != clean {
        return Err(AppError::invalid("批次编号与文件名不符，请先恢复原批次"));
    }
    let mut ids = std::collections::HashSet::new();
    for c in &batch.candidates {
        if !ids.insert(&c.candidate_id) || c.candidate_id.is_empty() {
            return Err(AppError::invalid("候选编号缺失或重复，不能确定要采用的原稿"));
        }
        let actual = candidate_content_sha256(c.working_title.as_deref(), c.idea_line.as_deref(), &c.synopsis);
        if c.content_sha256 != actual {
            return Err(AppError::invalid(format!(
                "批次 {clean} 候选 {} 摘要校验失败（疑似文件被外部改动），已拒绝使用",
                c.candidate_id
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for v in &c.revisions {
            let hash = candidate_content_sha256(v.working_title.as_deref(), v.idea_line.as_deref(), &v.synopsis);
            if !seen.insert(v.candidate_rev) || v.candidate_rev > c.candidate_rev
                || v.content_sha256 != hash || (v.candidate_rev == c.candidate_rev && hash != actual)
            {
                return Err(AppError::invalid(format!("批次 {clean} 历史稿 v{} 与存档不一致，已阻止恢复", v.candidate_rev)));
            }
        }
    }
    Ok(Some(batch))
}

pub(crate) fn list_batches_strict(proj_dir: &Path) -> AppResult<Vec<ShortFilmBatch>> {
    let dir = sf_root(proj_dir).join("pitches").join("batches");
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut list = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| AppError::io(e.to_string()))? {
        let path = entry.map_err(|e| AppError::io(e.to_string()))?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let id = path.file_stem().and_then(|s| s.to_str()).ok_or_else(|| AppError::invalid("批次文件名损坏"))?;
        if let Some(b) = read_batch_strict(proj_dir, id)? {
            list.push(b);
        }
    }
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.batch_id.cmp(&a.batch_id)));
    Ok(list)
}

pub(crate) fn list_recommendations(proj_dir: &Path, batch_id: Option<&str>) -> Vec<RecommendationRecord> {
    let mut list: Vec<RecommendationRecord> = fs::read_dir(sf_root(proj_dir).join("pitches").join("recommendations"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let r: RecommendationRecord = serde_json::from_value(read_json_opt(&path)?).ok()?;
            (path.file_name()?.to_str()? == format!("{}.json", r.recommendation_id)).then_some(r)
        })
        .filter(|r: &RecommendationRecord| batch_id.is_none_or(|b| r.batch_id == b))
        .collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    list
}

pub(crate) fn read_current_selection_strict(proj_dir: &Path) -> AppResult<Option<ShortFilmSelection>> {
    let Some(sel): Option<ShortFilmSelection> = read_typed_strict(
        &sf_root(proj_dir).join("selections").join("current.json"),
        "state/short_film/selections/current.json",
    )? else { return Ok(None) };
    if sel.content_sha256 != candidate_content_sha256(sel.working_title.as_deref(), sel.idea_line.as_deref(), &sel.synopsis)
        || sel.selection_id.is_empty() || !sel.selection_id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(AppError::invalid("当前选稿内容摘要或编号异常，已保留原件"));
    }
    let path = sf_root(proj_dir).join("selections").join(format!("{}.json", sel.selection_id));
    let saved: ShortFilmSelection = read_typed_strict(&path, "选稿快照")?
        .ok_or_else(|| AppError::invalid("缺少已选稿的原始快照"))?;
    if saved.selection_id != sel.selection_id || saved.commission_rev != sel.commission_rev
        || saved.commission_hash != sel.commission_hash || saved.batch_id != sel.batch_id
        || saved.candidate_id != sel.candidate_id || saved.candidate_rev != sel.candidate_rev
        || saved.content_sha256 != sel.content_sha256 || saved.synopsis != sel.synopsis
        || saved.working_title != sel.working_title || saved.idea_line != sel.idea_line
    {
        return Err(AppError::invalid("选稿来源与当时采用的版本不符，请核对本地副本"));
    }
    Ok(Some(sel))
}

pub(crate) fn read_pending_checks(proj_dir: &Path) -> Vec<PendingCheckItem> {
    read_json_opt(&sf_root(proj_dir).join("ledger").join("pending_checks.json"))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// 纯只读汇总短片工作区完整视图（损坏委托/清单立即报错，绝不静默当空）。
pub fn get_short_film_workspace(workspace_root: &Path, slug: &str) -> AppResult<ShortFilmWorkspaceState> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    assemble_workspace_state(&proj_dir, slug, None, None)
}

pub(crate) fn assemble_workspace_state(
    proj_dir: &Path,
    slug: &str,
    last_notice: Option<String>,
    last_branch_batch_id: Option<String>,
) -> AppResult<ShortFilmWorkspaceState> {
    let ws = inspect_project_workspace(proj_dir)?;
    let manifest = read_manifest_strict(proj_dir)?;
    let enabled = ws.short_film_enabled && manifest.as_ref().is_some_and(|m| m.enabled);
    if !enabled {
        return Ok(ShortFilmWorkspaceState {
            slug: slug.to_string(),
            enabled: false,
            workspace: ws,
            latest_commission: None,
            commission_revisions: vec![],
            brief_sync: build_brief_sync_state(proj_dir, None),
            active_batch: None,
            batches: vec![],
            recommendations: vec![],
            current_selection: None,
            selection_outdated: false,
            pending_checks: vec![],
            last_notice,
            last_branch_batch_id,
        });
    }
    let commission_revisions = list_commission_revisions(proj_dir);
    let latest_commission = read_latest_commission_strict(proj_dir)?;
    let brief_sync = build_brief_sync_state(proj_dir, latest_commission.as_ref());
    let all_batches = list_batches_strict(proj_dir)?;
    let active_id = manifest
        .as_ref()
        .and_then(|m| m.active_batch_id.clone())
        .or_else(|| all_batches.iter().find(|b| !b.stale_branch).map(|b| b.batch_id.clone()));
    let active_batch = match active_id.as_deref() {
        Some(id) => read_batch_strict(proj_dir, id)?,
        None => None,
    };
    let batches = all_batches
        .iter()
        .map(|b| ShortFilmBatchSummary {
            batch_id: b.batch_id.clone(),
            commission_rev: b.commission_rev,
            origin: b.origin.clone(),
            pitch_mode: b.pitch_mode,
            candidate_count: b.candidates.len(),
            created_at: b.created_at.clone(),
            stale_branch: b.stale_branch,
            is_active: active_id.as_deref() == Some(b.batch_id.as_str()),
        })
        .collect();
    let recommendations = list_recommendations(proj_dir, active_id.as_deref());
    let current_selection = read_current_selection_strict(proj_dir)?;
    let selection_outdated = match (&current_selection, &latest_commission) {
        (Some(sel), Some(comm)) if !sel.revoked => {
            brief_sync.outdated || sel.commission_rev != comm.revision || sel.commission_hash != comm.commission_hash
                || !all_batches.iter().any(|b| b.batch_id == sel.batch_id && !b.stale_branch
                    && b.commission_rev == sel.commission_rev && b.commission_hash == sel.commission_hash
                    && b.candidates.iter().any(|c| c.candidate_id == sel.candidate_id
                        && c.candidate_rev == sel.candidate_rev && c.content_sha256 == sel.content_sha256))
        }
        _ => false,
    };
    let pending_checks = read_pending_checks(proj_dir);
    Ok(ShortFilmWorkspaceState {
        slug: slug.to_string(),
        enabled: true,
        workspace: ws,
        latest_commission,
        commission_revisions,
        brief_sync,
        active_batch,
        batches,
        recommendations,
        current_selection,
        selection_outdated,
        pending_checks,
        last_notice,
        last_branch_batch_id,
    })
}
