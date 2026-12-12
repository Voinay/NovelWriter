//! 小说项目文件存储与平行宇宙分支 —— 100% 兼容 `projects/<slug>/` 磁盘契约。
//!
//! 所有文本与 JSON 落盘均经由同目录 `.tmp` 原子替换，防止中途崩溃产生半截损坏文件。

use chrono::Utc;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::novel::detail::{build_overview, ProjectOverview};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{resolve_project_dir, validate_project_slug};

#[path = "text_publication.rs"]
mod text_publication;
#[path = "manuscript.rs"]
mod manuscript;
pub(crate) use manuscript::manuscript_for_export;

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;

/// 生成 UTC ISO-8601 时间戳字符串。
pub fn utc_now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// 原子写入 UTF-8 文本文件。
pub fn atomic_write_text(path: &Path, content: &str) -> AppResult<()> {
    text_publication::StagedText::prepare(path, content)?.publish()
}

fn json_text(value: &Value) -> AppResult<String> {
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::io(format!("JSON 序列化失败: {e}")))?;
    text.push('\n');
    Ok(text)
}

/// 原子写入格式化 JSON 文件（末尾保留换行符）。
pub fn atomic_write_json(path: &Path, value: &Value) -> AppResult<()> {
    atomic_write_text(path, &json_text(value)?)
}

/// 安全读取可选 JSON 文件；不存在或解析失败时返回 `None`。
pub fn read_json_opt(path: &Path) -> Option<Value> {
    if !path.is_file() {
        return None;
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
}

/// 初始化新项目目录树及基础 `project.json` 元数据。
pub fn init_project_dir(workspace_root: &Path, slug: &str) -> AppResult<PathBuf> {
    let proj_dir = resolve_project_dir(workspace_root, slug, false)?;
    for sub in ["chapters", "manuscripts", "state", "logs", "drama", "exports"] {
        fs::create_dir_all(proj_dir.join(sub))
            .map_err(|e| AppError::io(format!("创建项目子目录失败: {e}")))?;
    }
    let meta_path = proj_dir.join("project.json");
    if !meta_path.is_file() {
        let now = utc_now_iso();
        atomic_write_json(
            &meta_path,
            &json!({
                "slug": validate_project_slug(slug)?,
                "created_at": now,
                "updated_at": now,
                "schema_version": "2.0"
            }),
        )?;
    }
    Ok(proj_dir)
}

/// 清洗章节标题中重复的“第X章”前缀。
pub fn clean_chapter_title(raw: &str) -> String {
    let re = Regex::new(r"^第[一二三四五六七八九十百0-9]+[章集][：:\s·—-]*").unwrap();
    re.replace(raw.trim(), "").trim().to_string()
}

/// 按序枚举 `chapters/ch_XXX.md` 已落盘章节号。
pub fn list_chapter_numbers(proj_dir: &Path) -> Vec<u32> {
    let ch_dir = proj_dir.join("chapters");
    if !ch_dir.is_dir() {
        return Vec::new();
    }
    let re = Regex::new(r"^ch_(\d+)\.md$").unwrap();
    let mut nums = Vec::new();
    if let Ok(entries) = fs::read_dir(ch_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if let Some(caps) = re.captures(name) {
                    if let Ok(n) = caps[1].parse::<u32>() {
                        nums.push(n);
                    }
                }
            }
        }
    }
    nums.sort_unstable();
    nums
}

/// 汇总 `story_bible.json` 与历次 `batch_plan_*.json` 中的章节标题映射。
pub fn collect_chapter_titles(proj_dir: &Path) -> BTreeMap<u32, String> {
    let mut titles = BTreeMap::new();
    let extract_from = |val: &Value, map: &mut BTreeMap<u32, String>| {
        if let Some(arr) = val.get("chapters_plan").and_then(Value::as_array) {
            for item in arr {
                if let Some(n) = item.get("chapter_num").and_then(Value::as_u64) {
                    if n > 0 {
                        let cleaned = clean_chapter_title(
                            item.get("title").and_then(Value::as_str).unwrap_or(""),
                        );
                        if !cleaned.is_empty() {
                            map.insert(n as u32, cleaned);
                        }
                    }
                }
            }
        }
    };
    if let Some(bible) = read_json_opt(&proj_dir.join("story_bible.json")) {
        extract_from(&bible, &mut titles);
    }
    if let Ok(entries) = fs::read_dir(proj_dir) {
        let mut batch_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("batch_plan_") && n.ends_with(".json"))
            })
            .collect();
        batch_files.sort();
        for bp in batch_files {
            if let Some(v) = read_json_opt(&bp) {
                extract_from(&v, &mut titles);
            }
        }
    }
    titles
}

fn cn_num(n: u32) -> String {
    match n {
        1 => "一".into(),
        2 => "二".into(),
        3 => "三".into(),
        4 => "四".into(),
        5 => "五".into(),
        6 => "六".into(),
        7 => "七".into(),
        8 => "八".into(),
        9 => "九".into(),
        10 => "十".into(),
        11 => "十一".into(),
        12 => "十二".into(),
        _ => n.to_string(),
    }
}

/// 重新拼装 `manuscripts/原文.txt` 合集文件（供阅读及导入 AI-Canvas `series.originalWork`）。
pub fn rebuild_manuscripts(proj_dir: &Path) -> AppResult<()> {
    manuscript::rebuild(proj_dir, |_, _| {}).map(|_| ())
}

#[path = "branch.rs"]
mod branch;
pub use branch::fork_project_branch;
