//! 重建合集前核对章节、项目元数据和暂存结果。展示层的容错扫描不能用作写入依据。

use super::text_publication::{plain_file, StagedText};
use super::{cn_num, collect_chapter_titles, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(PartialEq, Eq)]
struct Source {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn chapters(project: &Path) -> AppResult<BTreeMap<u32, Source>> {
    let root = project.join("chapters");
    let mut sources = BTreeMap::new();
    let failure = || AppError::io("无法完整枚举章节，请检查章节目录与存储状态");
    match fs::symlink_metadata(&root) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(sources),
        Ok(meta) if meta.is_dir() => {}
        _ => return Err(failure()),
    }
    let pattern = Regex::new(r"^ch_([0-9]+)\.md$").unwrap();
    for entry in fs::read_dir(root).map_err(|_| failure())? {
        let entry = entry.map_err(|_| failure())?;
        let name = entry.file_name();
        let Some(caps) = name.to_str().and_then(|name| pattern.captures(name)) else {
            continue;
        };
        let number = caps[1].parse::<u32>().map_err(|_| failure())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|_| failure())?;
        if !meta.is_file() {
            return Err(AppError::io(format!(
                "第 {number} 章不是普通文件，已停止重建"
            )));
        }
        #[cfg(windows)]
        if !plain_file(&path)? {
            return Err(failure());
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let source = Source {
            path,
            len: meta.len(),
            modified: meta.modified().map_err(|_| failure())?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
        };
        if sources.insert(number, source).is_some() {
            return Err(AppError::io(format!(
                "第 {number} 章存在多个同编号文件，已停止重建"
            )));
        }
    }
    Ok(sources)
}

/// 分支与合集共用严格枚举，保留原文件名并拒绝歧义章号。
pub(super) fn branch_chapters(project: &Path, limit: u32) -> AppResult<Vec<(u32, PathBuf)>> {
    Ok(chapters(project)?.into_iter().filter(|(n, _)| *n <= limit)
        .map(|(n, source)| (n, source.path)).collect())
}

fn optional_text(path: &Path) -> AppResult<Option<String>> {
    if !plain_file(path)? {
        return Ok(None);
    }
    fs::read_to_string(path)
        .map(Some)
        .map_err(|_| AppError::io("无法读取既有原文或项目元数据，请检查权限和 UTF-8 编码"))
}

fn lock_rebuild(project: &Path) -> AppResult<File> {
    let state = project.join("state");
    fs::create_dir_all(&state).map_err(|_| AppError::io("无法创建项目状态目录"))?;
    let path = state.join("manuscripts.lock");
    plain_file(&path)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| AppError::io("无法打开合集重建锁"))?;
    file.try_lock()
        .map_err(|_| AppError::io("无法独占重建合集，请检查存储状态或稍后重试"))?;
    Ok(file)
}

/// 只有成功发布的正文才能用于本次导出。通用包可同时保留各章未裁剪的原始文本。
pub(super) fn rebuild(
    project: &Path,
    mut on_chapter: impl FnMut(u32, String),
) -> AppResult<Option<String>> {
    let sources = chapters(project)?;
    let Some(&last) = sources.keys().next_back() else {
        return Ok(None);
    };
    let _lock = lock_rebuild(project)?;
    let slug = project
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project");
    let meta_path = project.join("project.json");
    let previous = optional_text(&meta_path)?;
    let mut meta = match &previous {
        Some(raw) => serde_json::from_str::<Value>(raw)
            .map_err(|_| AppError::io("项目元数据损坏，已停止重建"))?,
        None => json!({"slug": slug}),
    };
    let obj = meta
        .as_object_mut()
        .ok_or_else(|| AppError::io("项目元数据格式无效，已停止重建"))?;
    let bible = read_json_opt(&project.join("story_bible.json")).unwrap_or_default();
    let series_title = bible
        .get("series_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(slug);
    let titles = collect_chapter_titles(project);
    let mut content = format!("# 《{series_title}》（第1～{last}章连载合集）\n\n---\n");
    for (&n, source) in &sources {
        crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        let text = fs::read_to_string(&source.path).map_err(|_| {
            AppError::io(format!(
                "无法读取第 {n} 章，请检查文件权限和 UTF-8 编码。旧合集未替换。"
            ))
        })?;
        let title = titles
            .get(&n)
            .cloned()
            .unwrap_or_else(|| format!("第{n}章"));
        content.push_str(&format!("\n## 第{}章 《{title}》\n\n", cn_num(n)));
        content.push_str(text.trim());
        content.push_str("\n\n---\n");
        on_chapter(n, text);
    }
    obj.insert("updated_at".into(), Value::String(utc_now_iso()));
    obj.insert("latest_chapter".into(), json!(last));
    let dir = project.join("manuscripts");
    let original = StagedText::prepare(&dir.join("原文.txt"), &content)?;
    let edition = StagedText::prepare(&dir.join(format!("全本_第1至{last}章.txt")), &content)?;
    let metadata = StagedText::prepare(&meta_path, &super::json_text(&meta)?)?;
    if sources != chapters(project)? || previous != optional_text(&meta_path)? {
        return Err(AppError::io("重建期间章节或项目记录发生变化，已保留旧合集"));
    }
    // 三个固定名称不能一起原子替换。先发布派生副本，最后更新项目元数据。
    crate::file_job::checkpoint(0, 0).map_err(AppError::io)?;
    edition.publish()?;
    original
        .publish()
        .map_err(|e| AppError::io(format!("分卷合集已更新，请核对原文。{}", e.message)))?;
    metadata
        .publish()
        .map_err(|e| AppError::io(format!("合集已更新，请核对项目记录。{}", e.message)))?;
    Ok(Some(content))
}

/// 允许纯分集项目没有章节或原文。已有原文若不可读，禁止改用标题替代。
pub(crate) fn manuscript_for_export(
    project: &Path,
    on_chapter: impl FnMut(u32, String),
) -> AppResult<Option<String>> {
    match rebuild(project, on_chapter)? {
        Some(text) => Ok(Some(text)),
        None => optional_text(&project.join("manuscripts").join("原文.txt")),
    }
}
