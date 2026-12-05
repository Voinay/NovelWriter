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

/// 生成 UTC ISO-8601 时间戳字符串。
pub fn utc_now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// 原子写入 UTF-8 文本文件。
pub fn atomic_write_text(path: &Path, content: &str) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(format!("创建目录失败: {e}")))?;
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::invalid("无效的目标文件名"))?;
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    fs::write(&tmp, content.as_bytes()).map_err(|e| AppError::io(format!("写入暂存文件失败: {e}")))?;
    fs::rename(&tmp, path).map_err(|e| AppError::io(format!("原子替换文件失败: {e}")))?;
    Ok(())
}

/// 原子写入格式化 JSON 文件（末尾保留换行符）。
pub fn atomic_write_json(path: &Path, value: &Value) -> AppResult<()> {
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::io(format!("JSON 序列化失败: {e}")))?;
    text.push('\n');
    atomic_write_text(path, &text)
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
    let nums = list_chapter_numbers(proj_dir);
    if nums.is_empty() {
        return Ok(());
    }
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let slug = proj_dir.file_name().and_then(|s| s.to_str()).unwrap_or("project");
    let series_title = bible
        .get("series_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(slug);
    let titles = collect_chapter_titles(proj_dir);
    let m_dir = proj_dir.join("manuscripts");
    fs::create_dir_all(&m_dir).map_err(|e| AppError::io(e.to_string()))?;

    let last = *nums.last().unwrap_or(&1);
    let mut lines = vec![
        format!("# 《{series_title}》（第1～{last}章连载合集）"),
        String::new(),
        "---".to_string(),
        String::new(),
    ];
    for n in &nums {
        let ch_path = proj_dir.join("chapters").join(format!("ch_{n:03}.md"));
        let txt = fs::read_to_string(&ch_path).unwrap_or_default().trim().to_string();
        let t = titles.get(n).cloned().unwrap_or_else(|| format!("第{n}章"));
        lines.push(format!("## 第{}章 《{t}》", cn_num(*n)));
        lines.push(String::new());
        lines.push(txt);
        lines.push(String::new());
        lines.push("---".to_string());
        lines.push(String::new());
    }
    let content = format!("{}\n", lines.join("\n").trim());
    atomic_write_text(&m_dir.join("原文.txt"), &content)?;
    atomic_write_text(&m_dir.join(format!("全本_第1至{last}章.txt")), &content)?;

    let meta_path = proj_dir.join("project.json");
    let mut meta = read_json_opt(&meta_path).unwrap_or_else(|| json!({ "slug": slug }));
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("updated_at".into(), Value::String(utc_now_iso()));
        obj.insert("latest_chapter".into(), json!(last));
    }
    atomic_write_json(&meta_path, &meta)?;
    Ok(())
}

/// 在任意章节节点一键分叉创建“平行宇宙新分支项目”，完全保留原书不污染。
pub fn fork_project_branch(
    workspace_root: &Path,
    source_slug: &str,
    up_to_chapter: u32,
    new_slug: &str,
    branch_note: &str,
) -> AppResult<ProjectOverview> {
    let src_dir = resolve_project_dir(workspace_root, source_slug, true)?;
    let dst_clean = validate_project_slug(new_slug)?;
    if crate::security::path_policy::resolve_projects_root(workspace_root).join(&dst_clean).exists() {
        return Err(AppError::exists(format!(
            "分支项目标识 '{dst_clean}' 已存在，请换一个名称"
        )));
    }
    let dst_dir = init_project_dir(workspace_root, &dst_clean)?;

    if let Some(mut bible) = read_json_opt(&src_dir.join("story_bible.json")) {
        let base_title = bible
            .get("series_title")
            .and_then(Value::as_str)
            .unwrap_or(source_slug)
            .to_string();
        let note_short: String = branch_note.trim().chars().take(12).collect();
        let suffix = if note_short.is_empty() {
            format!("平行分支·第{up_to_chapter}章起")
        } else {
            format!("分支·{note_short}")
        };
        if let Some(obj) = bible.as_object_mut() {
            obj.insert("series_title".into(), Value::String(format!("{base_title}（{suffix}）")));
        }
        atomic_write_json(&dst_dir.join("story_bible.json"), &bible)?;
    }

    for n in list_chapter_numbers(&src_dir) {
        if n <= up_to_chapter {
            let _ = fs::copy(
                src_dir.join("chapters").join(format!("ch_{n:03}.md")),
                dst_dir.join("chapters").join(format!("ch_{n:03}.md")),
            );
            let ev = src_dir.join("chapters").join(format!("ch_{n:03}_eval.json"));
            if ev.is_file() {
                let _ = fs::copy(ev, dst_dir.join("chapters").join(format!("ch_{n:03}_eval.json")));
            }
        }
    }

    let now = utc_now_iso();
    atomic_write_json(
        &dst_dir.join("project.json"),
        &json!({
            "slug": dst_clean,
            "parent_project": validate_project_slug(source_slug)?,
            "branched_at_chapter": up_to_chapter,
            "branch_note": branch_note.trim(),
            "created_at": now,
            "updated_at": now,
            "schema_version": "2.0"
        }),
    )?;
    rebuild_manuscripts(&dst_dir)?;
    build_overview(&dst_dir).ok_or_else(|| AppError::io("创建分支成功但读取摘要失败"))
}
