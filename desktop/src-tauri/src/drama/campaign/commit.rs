//! 多文件审批/撤回提交回滚日志 —— 在单次进程内提交期出错时逆序回滚全部目标文件。
//!
//! 边界说明：本提交器仅保障进程存活期 I/O 失败时的原子回滚，不覆盖进程崩溃或回滚自身 I/O 失败场景。

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use crate::novel::storage::{atomic_write_json, atomic_write_text};
use crate::response::{AppError, AppResult};

struct SavedEntry {
    path: PathBuf,
    prev_bytes: Option<Vec<u8>>,
}

/// 记录一组待提交文件的旧快照并在任意一步出错或未显式 `commit()` 提前返回时逆序回滚的轻量事务提交器。
#[derive(Default)]
pub struct CommitJournal {
    entries: Vec<SavedEntry>,
}

impl CommitJournal {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// 显式标记整组写入已完成，提交后析构不再触发回滚。
    pub fn commit(mut self) {
        self.entries.clear();
    }

    fn snapshot_if_new(&mut self, path: &Path) -> AppResult<()> {
        if self.entries.iter().any(|e| e.path == path) {
            return Ok(());
        }
        let prev_bytes = if path.exists() {
            if !path.is_file() {
                return Err(AppError::io(format!("目标路径不是常规文件（可能是目录）: {}", path.display())));
            }
            Some(fs::read(path).map_err(|e| AppError::io(format!("备份待覆写文件失败: {e}")))?)
        } else {
            None
        };
        self.entries.push(SavedEntry { path: path.to_path_buf(), prev_bytes });
        Ok(())
    }

    /// 原子写入文本并在失败时自动回滚此前已写入的所有文件。
    pub fn write_text(&mut self, path: &Path, content: &str) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                self.rollback();
                return Err(AppError::io(format!("创建目标目录失败: {e}")));
            }
        }
        if let Err(e) = self.snapshot_if_new(path) {
            self.rollback();
            return Err(e);
        }
        if let Err(e) = atomic_write_text(path, content) {
            self.rollback();
            return Err(e);
        }
        Ok(())
    }

    /// 原子写入 JSON 并在失败时自动回滚此前已写入的所有文件。
    pub fn write_json(&mut self, path: &Path, val: &Value) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                self.rollback();
                return Err(AppError::io(format!("创建目标目录失败: {e}")));
            }
        }
        if let Err(e) = self.snapshot_if_new(path) {
            self.rollback();
            return Err(e);
        }
        if let Err(e) = atomic_write_json(path, val) {
            self.rollback();
            return Err(e);
        }
        Ok(())
    }

    /// 将单条 JSONL 审计事件纳入同一提交事务：读取既有内容后原子替换，失败即连同此前全部文件一起回滚。
    pub fn append_jsonl_line(&mut self, path: &Path, event: &Value) -> AppResult<()> {
        let line = match serde_json::to_string(event) {
            Ok(s) => s,
            Err(e) => {
                self.rollback();
                return Err(AppError::io(format!("序列化审计事件失败: {e}")));
            }
        };
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                self.rollback();
                return Err(AppError::io(format!("创建审计日志目录失败: {e}")));
            }
        }
        if let Err(e) = self.snapshot_if_new(path) {
            self.rollback();
            return Err(e);
        }
        let existing = match self.entries.iter().find(|e| e.path == path).and_then(|e| e.prev_bytes.as_ref()) {
            Some(bytes) => match std::str::from_utf8(bytes) {
                Ok(s) => s.to_string(),
                Err(_) => {
                    self.rollback();
                    return Err(AppError::io("审计日志文件不是有效 UTF-8 文本"));
                }
            },
            None => String::new(),
        };
        let mut next = existing;
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str(&line);
        next.push('\n');
        if let Err(e) = atomic_write_text(path, &next) {
            self.rollback();
            return Err(e);
        }
        Ok(())
    }

    /// 逆序恢复所有已改动文件并删除本次新建文件。
    pub fn rollback(&mut self) {
        for entry in self.entries.drain(..).rev() {
            match entry.prev_bytes {
                Some(bytes) => {
                    let _ = fs::write(&entry.path, bytes);
                }
                None => {
                    let _ = fs::remove_file(&entry.path);
                }
            }
        }
    }
}

impl Drop for CommitJournal {
    fn drop(&mut self) {
        if !self.entries.is_empty() {
            self.rollback();
        }
    }
}
