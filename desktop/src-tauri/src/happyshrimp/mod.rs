//! HappyShrimp 官网账号非官方接入模块（PKCE 回环授权、系统安全存储、会员/积分查询、报价与音乐生成）。
//!
//! 安全与合规不变量：
//! 1. 仅使用用户本人官网账号授权，绝不内置任何共享账号、Token 或阿里云百炼 API Key；
//! 2. 访问令牌与刷新令牌仅驻留操作系统安全存储，绝不写入日志、项目文件或暴露给前端 Renderer；
//! 3. 音乐生成强制先报价并做客户端上限校验，提交接口严禁静默自动重试。

pub mod api;
pub mod client;
mod errors;
pub mod pkce_loopback;
pub mod runtime;
mod secret_platform;
pub mod secret_store;
pub mod tasks;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_flow;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::response::{AppError, ErrorCode};

pub use runtime::{install, installed, HappyShrimpRuntime};

/// 官方 CLI 0.1.0 协议对齐版本号。
pub const HAPPYSHRIMP_APP_VERSION: &str = "0.1.0";
/// 默认音乐生成模型名。
pub const HAPPYSHRIMP_DEFAULT_MODEL: &str = "happyshrimp-2.0";

/// HappyShrimp 站点区域（国内站 `cn` / 海外站 `global`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HappyShrimpRegion {
    #[default]
    Cn,
    Global,
}

impl HappyShrimpRegion {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cn => "cn",
            Self::Global => "global",
        }
    }

    pub fn site(self) -> SiteConfig {
        match self {
            Self::Cn => SiteConfig {
                region: self,
                app_id: "shrimp_cn".into(),
                web_origin: "https://www.happyshrimp.cn".into(),
                web_login_url: "https://www.happyshrimp.cn/cli/auth".into(),
                api_base_url: "https://happy-gateway.happyshrimp.cn".into(),
            },
            Self::Global => SiteConfig {
                region: self,
                app_id: "shrimp".into(),
                web_origin: "https://www.happyshrimp.ai".into(),
                web_login_url: "https://www.happyshrimp.ai/cli/auth".into(),
                api_base_url: "https://happy-gateway.happyshrimp.ai".into(),
            },
        }
    }
}

/// 站点端点与 AppId 配置（测试可注入本地 Mock 网关地址）。
#[derive(Debug, Clone)]
pub struct SiteConfig {
    pub region: HappyShrimpRegion,
    pub app_id: String,
    pub web_origin: String,
    pub web_login_url: String,
    pub api_base_url: String,
}

/// 脱敏后的用户账号信息（永不包含令牌）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpProfile {
    pub id: String,
    pub app_id: String,
    pub nickname: String,
}

/// 会员等级与 CLI 音乐生成权益快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpLimits {
    pub tier: String,
    pub cli_generation_allowed: bool,
    pub max_batch_size: u32,
    pub wav_download_allowed: bool,
    pub max_concurrent_generations: Option<u32>,
    pub active_generation_count: Option<u32>,
}

/// 当前站点可用音乐模型条目。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpModelInfo {
    pub id: String,
    pub name: String,
    pub version_id: String,
    pub status: String,
    pub default_selected: bool,
}

/// 返回前端展示的完整脱敏登录态与额度快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpStatusView {
    pub region: HappyShrimpRegion,
    pub active_region: Option<HappyShrimpRegion>,
    pub signed_in: bool,
    pub pending_login: bool,
    pub pending_auth_url: Option<String>,
    pub web_origin: String,
    pub profile: Option<HappyShrimpProfile>,
    pub limits: Option<HappyShrimpLimits>,
    pub credits_balance: Option<f64>,
    pub models: Vec<HappyShrimpModelInfo>,
    pub storage_backend: String,
    pub notice: Option<String>,
}

/// 前端提交的报价 / 音乐生成 MVP 请求参数。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct HappyShrimpMusicInput {
    pub region: HappyShrimpRegion,
    pub prompt: String,
    pub instrumental: bool,
    pub batch_size: Option<u32>,
    pub model: Option<String>,
    pub lyrics: Option<String>,
    pub title: Option<String>,
    pub style: Option<String>,
    pub negative_tags: Option<String>,
    pub vocal_gender: Option<String>,
    pub style_weight: Option<f64>,
    pub weirdness: Option<f64>,
}

/// 免费报价接口返回结果（`price` 已是整批折后总积分）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpQuote {
    pub region: HappyShrimpRegion,
    pub model: String,
    pub version_id: String,
    pub batch_size: u32,
    pub price: f64,
    pub original_price: Option<f64>,
    pub unit_price: Option<f64>,
    pub generation_mode: Option<String>,
    pub balance: Option<f64>,
    pub sufficient_credits: bool,
}

/// 单首歌曲任务状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpSong {
    pub song_id: String,
    pub title: String,
    pub status: String,
    pub duration_ms: Option<u64>,
    pub model_version: Option<String>,
    pub error_code: Option<String>,
}

/// 生成任务或历史条目快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpGeneration {
    pub generation_id: String,
    pub status: String,
    pub batch_size: u32,
    pub title: Option<String>,
    pub gmt_created: Option<String>,
    pub all_settled: Option<bool>,
    pub error_code: Option<String>,
    pub trace_id: Option<String>,
    pub song_ids: Vec<String>,
    pub songs: Vec<HappyShrimpSong>,
}

/// 云端历史任务分页结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpHistoryPage {
    pub items: Vec<HappyShrimpGeneration>,
    pub next_cursor: Option<String>,
}

/// 歌曲下载状态响应。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HappyShrimpDownloadSpec {
    pub song_id: String,
    pub status: String,
    pub url: Option<String>,
    pub failure_code: Option<String>,
}

/// 面向前端和调用方的结构化 HappyShrimp 业务错误码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HappyShrimpErrorKind {
    AuthRequired,
    AuthCodeRejected,
    LoginTimeout,
    LoginCancelled,
    AccountUnavailable,
    MembershipRequired,
    InsufficientCredits,
    ConfirmationRequired,
    QueueFull,
    ContentAuditRejected,
    SubmitOutcomeUnknown,
    CapabilityNotAvailable,
    DownloadFailed,
    TokenRefreshFailed,
    InvalidArgument,
    NetworkOrService,
}

impl HappyShrimpErrorKind {
    pub fn tag(&self) -> &'static str {
        match self {
            Self::AuthRequired => "AUTH_REQUIRED",
            Self::AuthCodeRejected => "AUTH_CODE_REJECTED",
            Self::LoginTimeout => "LOGIN_TIMEOUT",
            Self::LoginCancelled => "LOGIN_CANCELLED",
            Self::AccountUnavailable => "ACCOUNT_UNAVAILABLE",
            Self::MembershipRequired => "MEMBERSHIP_REQUIRED",
            Self::InsufficientCredits => "INSUFFICIENT_CREDITS",
            Self::ConfirmationRequired => "CONFIRMATION_REQUIRED",
            Self::QueueFull => "QUEUE_FULL",
            Self::ContentAuditRejected => "CONTENT_AUDIT_REJECTED",
            Self::SubmitOutcomeUnknown => "SUBMIT_OUTCOME_UNKNOWN",
            Self::CapabilityNotAvailable => "CAPABILITY_NOT_AVAILABLE",
            Self::DownloadFailed => "DOWNLOAD_FAILED",
            Self::TokenRefreshFailed => "TOKEN_REFRESH_FAILED",
            Self::InvalidArgument => "INVALID_ARGUMENT",
            Self::NetworkOrService => "SERVICE_ERROR",
        }
    }
}

/// 将 HappyShrimp 业务错误转换为统一 `AppError`（消息带清晰中文指引与机器前缀）。
pub fn hs_error(kind: HappyShrimpErrorKind, message: impl AsRef<str>) -> AppError {
    let code = match kind {
        HappyShrimpErrorKind::AuthRequired
        | HappyShrimpErrorKind::AuthCodeRejected
        | HappyShrimpErrorKind::AccountUnavailable
        | HappyShrimpErrorKind::MembershipRequired
        | HappyShrimpErrorKind::TokenRefreshFailed => ErrorCode::MissingCredentials,
        HappyShrimpErrorKind::InvalidArgument | HappyShrimpErrorKind::ConfirmationRequired => {
            ErrorCode::InvalidInput
        }
        _ => ErrorCode::LlmFailed,
    };
    AppError::new(code, format!("[{}] {}", kind.tag(), message.as_ref()))
}

/// 安全将 JSON 字符串或大整数（如 64 位雪花 ID）转为字符串，避免浮点精度丢失。
pub fn json_id_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// 对齐官方 CLI 0.1.0 的模型版本名归一化规则（如 `V2.0` / `HappyShrimp V2.0` -> `happyshrimp-2.0`）。
pub fn normalize_model_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(s) = lower.strip_prefix("happyshrimp-") {
        s
    } else if let Some(s) = lower.strip_prefix("happyshrimp v") {
        s
    } else if let Some(s) = lower.strip_prefix("hs v") {
        s
    } else if let Some(s) = lower.strip_prefix('v') {
        s
    } else {
        return None;
    };
    let valid = !rest.is_empty()
        && rest.split('.').count() >= 2
        && rest.split('.').count() <= 3
        && rest.split('.').all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()));
    if valid {
        Some(format!("happyshrimp-{rest}"))
    } else {
        None
    }
}
