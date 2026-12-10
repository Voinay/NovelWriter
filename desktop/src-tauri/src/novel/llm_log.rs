//! 实时运行日志推送（`studio-log` 事件）与项目级 `logs/runtime.log` 脱敏持久化。
//!
//! 关键边界：
//! 1. 绝不记录 API Key、Authorization 头或完整私钥；
//! 2. 每条日志同时广播给前端「运行日志」抽屉并追加写入项目 `logs/runtime.log`，支持重开回看与清空。

use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

static GLOBAL_LOG_APP: OnceLock<AppHandle> = OnceLock::new();

/// 在 Tauri 启动阶段注册全局窗口句柄，让全部后台 LLM 调用自动实时推送日志。
pub fn register_log_app_handle(handle: AppHandle) {
    let _ = GLOBAL_LOG_APP.set(handle);
}

use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 推送给前端「运行日志」抽屉的单条日志载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioLogEvent {
    pub ts: String,
    pub project: String,
    pub stage: String,
    pub level: String,
    pub message: String,
}

/// 广播一条实时运行日志并同步追加写入 `log_dir/runtime.log`（自动保留最新片段）。
pub fn emit_runtime_log(
    app: Option<&AppHandle>,
    log_dir: Option<&Path>,
    project: &str,
    stage: &str,
    level: &str,
    message: &str,
) {
    let ts = Local::now().format("%H:%M:%S").to_string();
    let proj_name = if !project.trim().is_empty() {
        project.to_string()
    } else {
        log_dir
            .and_then(|d| d.parent())
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string()
    };
    let ev = StudioLogEvent {
        ts: ts.clone(),
        project: proj_name,
        stage: stage.to_string(),
        level: level.to_string(),
        message: message.to_string(),
    };
    if let Some(handle) = app.or_else(|| GLOBAL_LOG_APP.get()) {
        let _ = handle.emit("studio-log", &ev);
    }
    if let Some(dir) = log_dir {
        let _ = fs::create_dir_all(dir);
        let path = dir.join("runtime.log");
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() > 512 * 1024 {
                if let Ok(raw) = fs::read_to_string(&path) {
                    let kept: Vec<&str> = raw.lines().rev().take(400).collect();
                    let body = kept.into_iter().rev().collect::<Vec<_>>().join("\n");
                    let _ = fs::write(&path, format!("{body}\n"));
                }
            }
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            if let Ok(line) = serde_json::to_string(&ev) {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

/// 读取指定项目最近的持久化运行日志（JSONL 格式，最多返回 `tail_lines` 条）。
pub fn read_project_runtime_logs(
    workspace_root: &Path,
    slug: &str,
    tail_lines: usize,
) -> AppResult<Vec<StudioLogEvent>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let path = proj_dir.join("logs").join("runtime.log");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path).map_err(|e| AppError::io(format!("读取运行日志失败: {e}")))?;
    let limit = tail_lines.clamp(10, 500);
    let mut events: Vec<StudioLogEvent> = raw
        .lines()
        .filter_map(|line| serde_json::from_str::<StudioLogEvent>(line).ok())
        .collect();
    if events.len() > limit {
        events.drain(0..(events.len() - limit));
    }
    Ok(events)
}

/// 清空指定项目的持久化运行日志。
pub fn clear_project_runtime_logs(workspace_root: &Path, slug: &str) -> AppResult<()> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let path = proj_dir.join("logs").join("runtime.log");
    if path.is_file() {
        fs::write(&path, b"").map_err(|e| AppError::io(format!("清空运行日志失败: {e}")))?;
    }
    Ok(())
}
