//! HappyShrimp 网关错误码映射、令牌/账号校验解析与无重定向 HTTP 客户端工厂。

use reqwest::redirect::Policy;
use reqwest::Client;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

use crate::happyshrimp::{
    hs_error, json_id_to_string, HappyShrimpErrorKind, HappyShrimpProfile, SiteConfig,
};
use crate::response::{AppError, AppResult};
use crate::security::role_config::effective_proxy_for_url;

/// 内部网关错误结构，便于区分 `40102` 刷新重试与面向用户的清晰中文提示。
#[derive(Debug)]
pub(crate) struct RawGatewayError {
    pub business_code: Option<String>,
    pub http_status: Option<u16>,
    pub message: String,
    pub trace_id: Option<String>,
    pub transient: bool,
}

impl RawGatewayError {
    pub fn network(message: String, trace_id: Option<String>) -> Self {
        Self {
            business_code: Some("NO_RESPONSE".into()),
            http_status: None,
            message,
            trace_id,
            transient: true,
        }
    }

    pub fn into_app_error(self, site: &SiteConfig) -> AppError {
        let code = self.business_code.as_deref().unwrap_or("");
        let trace_hint = self
            .trace_id
            .as_deref()
            .map(|t| format!(" (traceId: {t})"))
            .unwrap_or_default();
        if code == "40105" || code == "40106" {
            return hs_error(
                HappyShrimpErrorKind::AuthCodeRejected,
                format!("授权码无效或已过期，请重新登录{trace_hint}"),
            );
        }
        if code.starts_with("401") || self.http_status == Some(401) {
            return hs_error(
                HappyShrimpErrorKind::AuthRequired,
                format!("登录状态已失效，请重新登录 HappyShrimp 官网账号{trace_hint}"),
            );
        }
        if code == "CREDITS_INSUFFICIENT" {
            return hs_error(
                HappyShrimpErrorKind::InsufficientCredits,
                format!("积分余额不足，请前往 {} 充值或升级会员后再试{trace_hint}", site.web_origin),
            );
        }
        if matches!(
            code,
            "MEMBERSHIP_REQUIRED"
                | "WAV_DOWNLOAD_MEMBER_ONLY"
                | "GENERATION_BATCH_SIZE_LIMIT"
                | "REFERENCE_TRACK_LIMIT"
        ) {
            return hs_error(
                HappyShrimpErrorKind::MembershipRequired,
                format!(
                    "当前账号会员权益不足（{code}），需 Standard 或 Pro 会员，请前往 {} 查看会员方案{trace_hint}",
                    site.web_origin
                ),
            );
        }
        if code == "GENERATION_CONCURRENCY_LIMIT" {
            return hs_error(
                HappyShrimpErrorKind::QueueFull,
                format!("并发生成名额已满（官网与桌面端共享名额），请等待进行中任务完成后再试{trace_hint}"),
            );
        }
        if code.starts_with("CONTENT_AUDIT") {
            return hs_error(
                HappyShrimpErrorKind::ContentAuditRejected,
                format!("提示词或歌词未通过内容审核（{code}），请调整后重试{trace_hint}"),
            );
        }
        if code == "GENERATION_SUBMIT_ERROR" {
            return hs_error(
                HappyShrimpErrorKind::SubmitOutcomeUnknown,
                format!("提交结果未知（严禁自动重复提交），请先点击「查看最近任务」核对是否已创建{trace_hint}"),
            );
        }
        if code.starts_with("4000")
            || code.starts_with("INVALID_PARAM")
            || code.starts_with("GENERATION_SUBMIT_INVALID")
        {
            return hs_error(
                HappyShrimpErrorKind::InvalidArgument,
                format!("请求参数不符合要求（{code}）：{}{trace_hint}", self.message),
            );
        }
        if code.contains("LIMIT")
            || code.contains("FORBIDDEN")
            || code.contains("UNAVAILABLE")
            || code.contains("UNSUPPORTED")
        {
            return hs_error(
                HappyShrimpErrorKind::CapabilityNotAvailable,
                format!("当前模型或功能在所选站点暂不可用（{code}）：{}{trace_hint}", self.message),
            );
        }
        if self.transient {
            return hs_error(
                HappyShrimpErrorKind::NetworkOrService,
                format!("HappyShrimp 服务或网络暂时异常：{}{}（请稍后重试）", self.message, trace_hint),
            );
        }
        hs_error(
            HappyShrimpErrorKind::NetworkOrService,
            format!("HappyShrimp 请求失败（{code}）：{}{trace_hint}", self.message),
        )
    }
}

/// 解析令牌交换或刷新响应体。
pub(crate) fn parse_token_bundle(data: &Value) -> AppResult<(String, String, i64, i64)> {
    let access = data
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::AuthCodeRejected, "令牌响应缺少 accessToken"))?;
    let refresh = data
        .get("refreshToken")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::AuthCodeRejected, "令牌响应缺少 refreshToken"))?;
    let access_exp = data
        .get("accessExpiresIn")
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::AuthCodeRejected, "令牌响应缺少有效 accessExpiresIn"))?;
    let refresh_exp = data
        .get("refreshExpiresIn")
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::AuthCodeRejected, "令牌响应缺少有效 refreshExpiresIn"))?;
    Ok((access.to_string(), refresh.to_string(), access_exp, refresh_exp))
}

/// 解析并校验 `user/profile`（必须确认 `appId == expected_app_id` 且存在 `id`）。
pub(crate) fn parse_and_verify_profile(
    data: &Value,
    expected_app_id: &str,
) -> AppResult<HappyShrimpProfile> {
    let id = data
        .get("id")
        .and_then(json_id_to_string)
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::AccountUnavailable, "账号信息缺少 id，无法确认身份。"))?;
    let app_id = data
        .get("appId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if app_id != expected_app_id {
        return Err(hs_error(
            HappyShrimpErrorKind::AccountUnavailable,
            format!("账号站点不匹配（期望 {expected_app_id}，返回 {app_id}），请切换正确站点重新登录。"),
        ));
    }
    let nickname = data
        .get("nickname")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(HappyShrimpProfile {
        id: id.clone(),
        app_id,
        nickname: if nickname.is_empty() { id } else { nickname },
    })
}

/// 构建禁用重定向、自动适配全局代理与国内直连绕过的 `reqwest::Client`。
pub fn build_no_redirect_client(
    workspace_root: &Path,
    target_url: &str,
    timeout_secs: u64,
) -> AppResult<Client> {
    let mut builder = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs));
    if let Some(p) = effective_proxy_for_url(workspace_root, target_url, None) {
        let proxy = reqwest::Proxy::all(&p)
            .map_err(|e| AppError::invalid(format!("全局代理地址 '{p}' 格式无效: {e}")))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    if let Ok(ca_path) = std::env::var("SSL_CERT_FILE").or_else(|_| std::env::var("CURL_CA_BUNDLE")) {
        if let Ok(raw) = std::fs::read_to_string(ca_path.trim()) {
            for chunk in raw.split_inclusive("-----END CERTIFICATE-----") {
                if let Some(pos) = chunk.find("-----BEGIN CERTIFICATE-----") {
                    if let Ok(cert) = reqwest::Certificate::from_pem(chunk[pos..].as_bytes()) {
                        builder = builder.add_root_certificate(cert);
                    }
                }
            }
        }
    }
    builder
        .build()
        .map_err(|e| AppError::io(format!("初始化 HappyShrimp HTTP 客户端失败: {e}")))
}
