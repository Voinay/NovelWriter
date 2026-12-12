//! 原生路径与调用方安全策略 —— 拦截越界路径、非法项目标识与非主窗口调用。
//!
//! 对齐 AI-Canvas-tauri 的 `path_policy.rs` 安全边界：
//! 1. 自定义 Tauri 命令不经过前端 fs scope，必须在入口统一校验窗口身份与项目标识；
//! 2. 项目标识 `slug` 严格限定为 `^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$`，拒绝 `..`、斜杠与控制字符；
//! 3. 所有导出与定位文件操作必须落在 `workspace_root/projects` 沙箱之内，拒绝访问凭据文件。

use regex::Regex;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::WebviewWindow;

use crate::response::{AppError, AppResult, ErrorCode};

/// 私有凭据配置文件名，禁止通过通用文件打开或导出路径暴露。
pub const SECRET_SETTINGS_FILE: &str = "desktop_settings.json";

/// 校验 IPC 调用方是否来自受信任的主窗口 `main`。
pub fn ensure_trusted_window(window: &WebviewWindow) -> AppResult<()> {
    if window.label() != "main" {
        return Err(AppError::new(
            ErrorCode::UntrustedCaller,
            "拒绝来自非主窗口的原生命令调用",
        ));
    }
    Ok(())
}

/// 校验并规范化项目英文标识 `slug`。
pub fn validate_project_slug(slug: &str) -> AppResult<String> {
    let trimmed = slug.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid("项目英文标识（slug）不能为空"));
    }
    if trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('%')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.chars().any(char::is_control)
    {
        return Err(AppError::invalid(format!(
            "非法的项目标识 '{trimmed}'：禁止包含路径分隔符或控制字符"
        )));
    }
    let valid_re = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$")
        .map_err(|e| AppError::invalid(e.to_string()))?;
    if !valid_re.is_match(trimmed) {
        return Err(AppError::invalid(format!(
            "项目标识 '{trimmed}' 仅允许字母、数字、下划线与连字符（1-64位，首字符为字母或数字）"
        )));
    }
    Ok(trimmed.to_string())
}

/// 解析项目保存根目录（优先读取 `desktop_settings.json` 中的 `projectsDir`，未配置时默认 `workspace_root/projects`）。
pub fn resolve_projects_root(workspace_root: &Path) -> PathBuf {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    if let Ok(raw) = fs::read_to_string(&settings_file) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(custom) = val.get("projectsDir").and_then(Value::as_str).map(str::trim) {
                return projects_root_for_setting(workspace_root, custom);
            }
        }
    }
    workspace_root.join("projects")
}

/// 实际读写必须区分未配置、设置损坏及离线卷，禁止因读取失败转向另一套项目。
pub(crate) fn configured_projects_root(workspace_root: &Path) -> AppResult<Option<PathBuf>> {
    let file = workspace_root.join(SECRET_SETTINGS_FILE);
    let raw = match fs::read(&file) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
            && fs::symlink_metadata(&file).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) => return Ok(None),
        Err(_) => return Err(AppError::io("无法读取当前项目目录设置，已停止访问")),
    };
    let settings: serde_json::Map<String, Value> = serde_json::from_slice(&raw)
        .map_err(|_| AppError::io("项目目录设置损坏，请先恢复设置"))?;
    let Some(value) = settings.get("projectsDir") else { return Ok(None) };
    if value.is_null() { return Ok(None); }
    let custom = value.as_str().ok_or_else(|| AppError::io("项目目录设置格式错误"))?.trim();
    if custom.is_empty() { return Ok(None); }
    if custom.starts_with("~/") && env::var_os("HOME").is_none() {
        return Err(AppError::io("无法定位用户目录"));
    }
    Ok(Some(projects_root_for_setting(workspace_root, custom)))
}

pub(crate) fn checked_projects_root(workspace_root: &Path) -> AppResult<PathBuf> {
    let Some(root) = configured_projects_root(workspace_root)? else {
        return Ok(workspace_root.join("projects"));
    };
    if !fs::metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(AppError::io("自定义项目目录不可用，请检查挂载状态和权限"));
    }
    Ok(root)
}

/// 写入配置前与读取配置时共用相同的目录解析规则。
pub(crate) fn projects_root_for_setting(workspace_root: &Path, custom: &str) -> PathBuf {
    let custom = custom.trim();
    if custom.is_empty() {
        return workspace_root.join("projects");
    }
    if let Some(stripped) = custom.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home).join(stripped);
        }
    }
    workspace_root.join(custom)
}

/// 解析用户自定义的 AI Canvas 应用路径（读取 `desktop_settings.json` 中的 `aiCanvasAppPath`，支持 `~/`）。
pub fn resolve_ai_canvas_app_path(workspace_root: &Path) -> Option<PathBuf> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let raw = fs::read_to_string(&settings_file).ok()?;
    let val = serde_json::from_str::<Value>(&raw).ok()?;
    let custom = val.get("aiCanvasAppPath").and_then(Value::as_str)?.trim();
    if custom.is_empty() {
        return None;
    }
    if let Some(stripped) = custom.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return Some(PathBuf::from(home).join(stripped));
        }
    }
    Some(PathBuf::from(custom))
}

/// 解析项目根目录并确保其位于项目保存根目录 `<projects_root>/<slug>` 之内。
pub fn resolve_project_dir(workspace_root: &Path, slug: &str, must_exist: bool) -> AppResult<PathBuf> {
    let clean = validate_project_slug(slug)?;
    let projects_root = checked_projects_root(workspace_root)?;
    if !must_exist && projects_root == workspace_root.join("projects") {
        fs::create_dir_all(&projects_root)
            .map_err(|e| AppError::io(format!("无法初始化项目保存目录: {e}")))?;
    }
    let proj_dir = projects_root.join(&clean);
    if must_exist && !proj_dir.is_dir() {
        return Err(AppError::not_found(format!(
            "找不到项目 '{clean}'，请确认项目是否已创建"
        )));
    }
    Ok(proj_dir)
}

/// 校验待在 Finder 定位或用外部应用打开的路径必须归属项目保存目录，且不是凭据文件。
pub fn authorize_reveal_path(workspace_root: &Path, raw_path: &str) -> AppResult<PathBuf> {
    let candidate = PathBuf::from(raw_path.trim());
    if !candidate.exists() {
        return Err(AppError::not_found("目标导出文件尚未生成或已被移除"));
    }
    let canon_target = fs::canonicalize(&candidate)
        .map_err(|e| AppError::io(format!("无法解析目标路径: {e}")))?;
    let canon_projects = fs::canonicalize(checked_projects_root(workspace_root)?)
        .map_err(|e| AppError::io(format!("无法解析项目沙箱根目录: {e}")))?;

    if !canon_target.starts_with(&canon_projects) {
        return Err(AppError::invalid("安全策略拦截：禁止访问项目沙箱目录之外的路径"));
    }
    if canon_target
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|name| name == SECRET_SETTINGS_FILE || name == ".env")
    {
        return Err(AppError::invalid("安全策略拦截：禁止直接打开凭据配置文件"));
    }
    Ok(canon_target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slug_validation_blocks_traversal() {
        assert!(validate_project_slug("haunted_sleeper").is_ok());
        assert!(validate_project_slug("../etc/passwd").is_err());
        assert!(validate_project_slug("bad/slug").is_err());
        assert!(validate_project_slug("%2e%2e").is_err());
    }
}
