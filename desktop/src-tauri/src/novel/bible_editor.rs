//! 全局「设定与规则中枢（Story Bible & Ledger）」可视化保存服务。
//!
//! 允许用户在任何创作阶段（总纲、写小说、改剧本分镜、调声画资产）随时打开抽屉增删改：
//! - 故事简介、文风指令、题材与呈现导向（`CreationProfile`）；
//! - 角色设定表、只演不讲铁律、首章禁词与防提前剧透红线；
//! - 跨章防吃书连续性硬账本（`rolling_ledger`）。

use serde_json::{json, Value};
use std::path::Path;

use crate::novel::detail::{get_project_detail, read_latest_ledger, ProjectDetail};
use crate::novel::presets::CreationProfile;
use crate::novel::storage::{
    atomic_write_json, list_chapter_numbers, read_json_opt, rebuild_manuscripts, utc_now_iso,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{checked_projects_root, resolve_project_dir, validate_project_slug};

fn sync_drama_pack_titles(proj_dir: &Path, new_title: &str) {
    let drama_dir = proj_dir.join("drama");
    for name in [
        "styled_assets.json",
        "voice_casting.json",
        "drama_pack.json",
        "music_pack.json",
    ] {
        let p = drama_dir.join(name);
        if let Some(mut val) = read_json_opt(&p) {
            if let Some(obj) = val.as_object_mut() {
                if obj.contains_key("series_title") {
                    obj.insert("series_title".into(), json!(new_title));
                    let _ = atomic_write_json(&p, &val);
                }
            }
        }
    }
}

/// 原子保存用户在全局设定抽屉中修改的 `story_bible`、`creation_profile` 与可选 `ledger`。
pub fn save_story_bible_and_settings(
    workspace_root: &Path,
    slug: &str,
    story_bible: Value,
    creation_profile: Option<CreationProfile>,
    ledger_override: Option<Value>,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    atomic_write_json(&proj_dir.join("story_bible.json"), &story_bible)?;

    let meta_path = proj_dir.join("project.json");
    let mut meta = read_json_opt(&meta_path).unwrap_or_else(|| json!({ "slug": slug }));
    if let Some(title) = story_bible
        .get("series_title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        meta["series_title"] = json!(title);
        sync_drama_pack_titles(&proj_dir, title);
    }
    if let Some(profile) = creation_profile {
        meta["creation_profile"] = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
    }
    meta["bible_updated_at"] = json!(utc_now_iso());
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&meta_path, &meta)?;

    if let Some(ledger) = ledger_override {
        let last_ch = list_chapter_numbers(&proj_dir).last().copied().unwrap_or(1);
        let ledger_path = proj_dir
            .join("state")
            .join(format!("rolling_ledger_ch01_to_{last_ch:02}_edited.json"));
        atomic_write_json(&ledger_path, &ledger)?;
    } else if read_latest_ledger(&proj_dir).is_none() {
        let _ = std::fs::create_dir_all(proj_dir.join("state"));
    }

    if !list_chapter_numbers(&proj_dir).is_empty() {
        rebuild_manuscripts(&proj_dir)?;
    }

    get_project_detail(workspace_root, slug)
}

/// 轻量原地修改作品书名，同步更新 `story_bible.json`、`project.json`、`drama/*.json` 与连载合集标题。
pub fn rename_project_title(
    workspace_root: &Path,
    slug: &str,
    new_title: &str,
) -> AppResult<ProjectDetail> {
    let clean_title = new_title.trim();
    if clean_title.is_empty() {
        return Err(AppError::invalid("书名不能为空"));
    }
    if clean_title.chars().count() > 80 {
        return Err(AppError::invalid("书名长度不能超过 80 个字符"));
    }

    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible_path = proj_dir.join("story_bible.json");
    let mut bible = read_json_opt(&bible_path).unwrap_or_else(|| json!({}));
    if let Some(obj) = bible.as_object_mut() {
        obj.insert("series_title".into(), json!(clean_title));
    }
    atomic_write_json(&bible_path, &bible)?;

    let meta_path = proj_dir.join("project.json");
    let mut meta = read_json_opt(&meta_path).unwrap_or_else(|| json!({ "slug": slug }));
    meta["series_title"] = json!(clean_title);
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&meta_path, &meta)?;

    sync_drama_pack_titles(&proj_dir, clean_title);
    if !list_chapter_numbers(&proj_dir).is_empty() {
        rebuild_manuscripts(&proj_dir)?;
    }

    get_project_detail(workspace_root, slug)
}

/// 永久删除指定作品目录（仅允许删除位于 `projects/` 下的真实子目录，严防符号链接越界）。
pub fn delete_project(workspace_root: &Path, slug: &str) -> AppResult<String> {
    let clean = validate_project_slug(slug)?;
    let root = checked_projects_root(workspace_root)?;
    let proj_dir = resolve_project_dir(workspace_root, &clean, true)?;
    let meta = std::fs::symlink_metadata(&proj_dir).map_err(|e| AppError::io(e.to_string()))?;
    if !meta.is_dir() || meta.file_type().is_symlink() || proj_dir == root || !proj_dir.starts_with(&root) {
        return Err(AppError::invalid("拒绝删除非正常作品目录"));
    }
    std::fs::remove_dir_all(&proj_dir).map_err(|e| AppError::io(format!("删除作品失败: {e}")))?;
    Ok(clean)
}
