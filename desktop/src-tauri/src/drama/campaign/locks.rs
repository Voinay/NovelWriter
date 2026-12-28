//! 项目级写锁与严格 JSON 读取辅助 —— 防止并发写盘交错及将损坏元数据误判为空项目。

use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::response::{AppError, AppResult};

static PROJECT_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();

fn lock_for_project(proj_dir: &Path) -> Arc<Mutex<()>> {
    let key = fs::canonicalize(proj_dir).unwrap_or_else(|_| proj_dir.to_path_buf());
    let map = PROJECT_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// 在同一项目目录上串行化状态写入，避免并发保存/批准/导出交错写坏状态。
pub fn with_project_lock<T, F>(proj_dir: &Path, f: F) -> AppResult<T>
where
    F: FnOnce() -> AppResult<T>,
{
    let lock = lock_for_project(proj_dir);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

/// 严格读取可选 JSON 对象文件：不存在返回 `Ok(None)`，存在但损坏/非对象则立即报错拦截。
pub fn read_json_object_strict(path: &Path, label: &str) -> AppResult<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| AppError::io(format!("读取 {label} 失败（已拒绝按空项目覆盖）：{e}")))?;
    let val: Value = serde_json::from_str(&raw)
        .map_err(|e| AppError::invalid(format!("{label} JSON 已损坏，已拒绝按空项目覆盖：{e}")))?;
    if !val.is_object() {
        return Err(AppError::invalid(format!("{label} 格式无效（须为 JSON 对象），已拒绝覆盖")));
    }
    Ok(Some(val))
}
