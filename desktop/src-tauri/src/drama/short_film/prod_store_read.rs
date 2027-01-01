//! 短片制作工作区（`state/short_film/production/`）底层严格磁盘索引与 SHA-256 完整性读取。
//!
//! 关键不变量：
//! 1. 清单、剧本与分镜文件若损坏、版本号不符或摘要被外部篡改立即报错，绝不静默当空；
//! 2. 审读记录按当前活跃剧本/分镜版本动态标注 `stale_after_edit`，永不覆盖历史记录。

use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

use super::prod_types::{
    script_content_sha256, storyboard_content_sha256_with_assets, FilmReviewRecord,
    ProductionManifest, ShortFilmScriptRevision, ShortFilmStoryboardRevision,
};
use super::store::sf_root;
use crate::novel::storage::read_json_opt;
use crate::response::{AppError, AppResult};

pub(crate) fn prod_root(proj_dir: &Path) -> PathBuf {
    sf_root(proj_dir).join("production")
}

fn read_typed_strict<T: for<'de> Deserialize<'de>>(path: &Path, label: &str) -> AppResult<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| AppError::io(format!("读取 {label} 失败（已拒绝按空状态覆盖）：{e}")))?;
    let val: T = serde_json::from_str(&raw)
        .map_err(|e| AppError::invalid(format!("{label} 已损坏或格式非法（已拒绝误用）：{e}")))?;
    Ok(Some(val))
}

/// 严格读取 `state/short_film/production/manifest.json`。
pub(crate) fn read_prod_manifest_strict(proj_dir: &Path) -> AppResult<Option<ProductionManifest>> {
    read_typed_strict(
        &prod_root(proj_dir).join("manifest.json"),
        "state/short_film/production/manifest.json",
    )
}

fn list_rev_numbers(dir: &Path) -> Vec<u32> {
    let mut revs: Vec<u32> = fs::read_dir(dir)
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

/// 返回下一个单调递增的剧本版本号。
pub(crate) fn next_script_rev(proj_dir: &Path) -> u32 {
    list_rev_numbers(&prod_root(proj_dir).join("scripts")).last().copied().unwrap_or(0) + 1
}

/// 返回下一个单调递增的分镜版本号。
pub(crate) fn next_storyboard_rev(proj_dir: &Path) -> u32 {
    list_rev_numbers(&prod_root(proj_dir).join("storyboards")).last().copied().unwrap_or(0) + 1
}

/// 严格读取指定版本剧本并校验 SHA-256。
pub(crate) fn read_script_rev_strict(proj_dir: &Path, rev: u32) -> AppResult<Option<ShortFilmScriptRevision>> {
    let rel = format!("state/short_film/production/scripts/rev_{rev:04}.json");
    let Some(sc): Option<ShortFilmScriptRevision> =
        read_typed_strict(&prod_root(proj_dir).join("scripts").join(format!("rev_{rev:04}.json")), &rel)?
    else {
        return Ok(None);
    };
    if sc.script_rev != rev {
        return Err(AppError::invalid(format!("{rel} 版本号不符（文件 rev {rev}，内容 rev {}）", sc.script_rev)));
    }
    let actual = script_content_sha256(&sc.title, &sc.script_text);
    if sc.content_sha256 != actual {
        return Err(AppError::invalid(format!("{rel} 摘要校验失败（疑似被外部篡改），已拒绝使用")));
    }
    Ok(Some(sc))
}

/// 严格读取指定版本分镜并校验 SHA-256。
pub(crate) fn read_storyboard_rev_strict(
    proj_dir: &Path,
    rev: u32,
) -> AppResult<Option<ShortFilmStoryboardRevision>> {
    let rel = format!("state/short_film/production/storyboards/rev_{rev:04}.json");
    let Some(sb): Option<ShortFilmStoryboardRevision> = read_typed_strict(
        &prod_root(proj_dir).join("storyboards").join(format!("rev_{rev:04}.json")),
        &rel,
    )?
    else {
        return Ok(None);
    };
    if sb.storyboard_rev != rev {
        return Err(AppError::invalid(format!("{rel} 版本号不符（文件 rev {rev}，内容 rev {}）", sb.storyboard_rev)));
    }
    let actual = storyboard_content_sha256_with_assets(
        &sb.title,
        &sb.director_plan,
        &sb.shots,
        sb.core_assets.as_deref(),
    );
    if sb.content_sha256 != actual {
        return Err(AppError::invalid(format!("{rel} 摘要校验失败（疑似被外部篡改），已拒绝使用")));
    }
    Ok(Some(sb))
}

pub(crate) fn list_scripts_strict(proj_dir: &Path) -> AppResult<Vec<ShortFilmScriptRevision>> {
    let mut revs = list_rev_numbers(&prod_root(proj_dir).join("scripts"));
    revs.reverse();
    let mut out = Vec::with_capacity(revs.len());
    for rev in revs {
        if let Some(sc) = read_script_rev_strict(proj_dir, rev)? {
            out.push(sc);
        }
    }
    Ok(out)
}

pub(crate) fn list_storyboards_strict(proj_dir: &Path) -> AppResult<Vec<ShortFilmStoryboardRevision>> {
    let mut revs = list_rev_numbers(&prod_root(proj_dir).join("storyboards"));
    revs.reverse();
    let mut out = Vec::with_capacity(revs.len());
    for rev in revs {
        if let Some(sb) = read_storyboard_rev_strict(proj_dir, rev)? {
            out.push(sb);
        }
    }
    Ok(out)
}

pub(crate) fn list_reviews(
    proj_dir: &Path,
    active_script: Option<&ShortFilmScriptRevision>,
    active_storyboard: Option<&ShortFilmStoryboardRevision>,
) -> Vec<FilmReviewRecord> {
    let mut list: Vec<FilmReviewRecord> = fs::read_dir(prod_root(proj_dir).join("reviews"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let mut r: FilmReviewRecord = serde_json::from_value(read_json_opt(&e.path())?).ok()?;
            r.stale_after_edit = match r.target_kind.as_str() {
                "script" => active_script.is_none_or(|s| {
                    s.script_rev != r.target_rev || s.content_sha256 != r.target_content_sha256
                }),
                "storyboard" => active_storyboard.is_none_or(|sb| {
                    sb.storyboard_rev != r.target_rev || sb.content_sha256 != r.target_content_sha256
                }),
                _ => true,
            };
            Some(r)
        })
        .collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    list
}
