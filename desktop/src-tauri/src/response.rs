//! 统一 IPC 响应信封 —— 所有 Tauri 命令固定返回 `IpcResponse<T>`。
//!
//! 设计不变量：
//! 1. 前端服务层只需解析单一 `{ ok, data, error, timestamp }` 结构，禁止裸抛不可预测字符串；
//! 2. 错误统一收敛为稳定机器码 `code` 与脱敏中文说明 `message`，绝不向 Renderer 泄漏密钥或系统栈；
//! 3. `timestamp` 采用毫秒级 Unix 时间戳，供前端 Store 拦截陈旧异步派生结果。

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// 稳定机器可读错误分类码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidInput,
    NotFound,
    AlreadyExists,
    MissingCredentials,
    LlmFailed,
    ArchiveFailed,
    IoError,
    UntrustedCaller,
}

impl ErrorCode {
    /// 转换为前后端约定的 snake_case 稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::NotFound => "not_found",
            Self::AlreadyExists => "already_exists",
            Self::MissingCredentials => "missing_credentials",
            Self::LlmFailed => "llm_failed",
            Self::ArchiveFailed => "archive_failed",
            Self::IoError => "io_error",
            Self::UntrustedCaller => "untrusted_caller",
        }
    }
}

/// 标准化业务错误体（可携带稳定错误码与面向用户的中文说明）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    /// 构建指定分类码的应用错误。
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: code.as_str().to_string(),
            message: message.into(),
        }
    }

    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, msg)
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, msg)
    }

    pub fn exists(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::AlreadyExists, msg)
    }

    pub fn creds(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::MissingCredentials, msg)
    }

    pub fn llm(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::LlmFailed, msg)
    }

    pub fn archive(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::ArchiveFailed, msg)
    }

    pub fn io(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::IoError, msg)
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// 所有 `#[tauri::command]` 唯一允许返回的固定信封格式。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcResponse<T> {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<AppError>,
    pub timestamp: u64,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl<T: Serialize> IpcResponse<T> {
    /// 包装成功载荷。
    pub fn ok(data: T) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            timestamp: now_millis(),
        }
    }

    /// 包装失败错误体。
    pub fn err(error: AppError) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error),
            timestamp: now_millis(),
        }
    }

    /// 将内部 `AppResult<T>` 一次性收敛为固定 IPC 信封。
    pub fn from_result(result: AppResult<T>) -> Self {
        match result {
            Ok(data) => Self::ok(data),
            Err(err) => Self::err(err),
        }
    }
}
