//! HappyShrimp 网关 HTTP 客户端、授权码换令牌、账号校验与 40102 自动刷新重试。
//!
//! 协议不变量（对齐官方 CLI 0.1.0）：
//! 1. 仅 `user/profile`（及歌词/社区音色 GET 接口）用 GET，其余认证与生成接口均用 POST；
//! 2. 全链路禁止 HTTP 重定向，防止鉴权头跨站泄漏；
//! 3. 令牌在到期前 60 秒主动刷新；业务请求遇业务码 `40102` 时单次刷新重试；
//! 4. 刷新遇 `40101`–`40104` 或刷新令牌过期时立即清空本地站点凭据并要求重新登录。

use chrono::Utc;
use reqwest::{Client, Method};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use crate::happyshrimp::errors::{
    build_no_redirect_client, parse_and_verify_profile, parse_token_bundle, RawGatewayError,
};
use crate::happyshrimp::secret_store::{RegionCredential, SecretStore};
use crate::happyshrimp::{
    hs_error, json_id_to_string, HappyShrimpErrorKind, HappyShrimpProfile, HappyShrimpRegion,
    SiteConfig, HAPPYSHRIMP_APP_VERSION,
};
use crate::response::AppResult;

const ACCESS_REFRESH_SKEW_MS: i64 = 60_000;

/// 网关调用结果（包含可选 `eagleeye-traceid` 用于排障与 `SUBMIT_OUTCOME_UNKNOWN` 核对）。
#[derive(Debug, Clone)]
pub struct GatewayReply {
    pub data: Value,
    pub trace_id: Option<String>,
}

/// 绑定到指定站点与安全存储的 HappyShrimp HTTP 客户端。
pub struct HappyShrimpClient {
    pub site: SiteConfig,
    store: Arc<dyn SecretStore>,
    workspace_root: PathBuf,
    refresh_lock: Arc<Mutex<()>>,
    #[cfg(test)]
    pub(crate) allow_loopback_http_download: bool,
}

impl HappyShrimpClient {
    pub fn new(
        site: SiteConfig,
        store: Arc<dyn SecretStore>,
        workspace_root: PathBuf,
        refresh_lock: Arc<Mutex<()>>,
    ) -> Self {
        Self {
            site,
            store,
            workspace_root,
            refresh_lock,
            #[cfg(test)]
            allow_loopback_http_download: false,
        }
    }

    pub fn region(&self) -> HappyShrimpRegion {
        self.site.region
    }

    /// 构建禁用重定向且遵循 NovelWriter 全局代理与国内直连策略的 HTTP 客户端。
    pub fn build_http_client(&self, target_url: &str, timeout_secs: u64) -> AppResult<Client> {
        build_no_redirect_client(&self.workspace_root, target_url, timeout_secs)
    }

    /// 用一次性授权码 + PKCE `code_verifier` 换取令牌，并立即校验 `user/profile` 归属。
    pub async fn exchange_code(
        &self,
        authorization_code: &str,
        code_verifier: &str,
    ) -> AppResult<HappyShrimpProfile> {
        let device_id = self.store.device_id()?;
        let body = json!({
            "authorizationCode": authorization_code,
            "codeVerifier": code_verifier,
            "appVersion": HAPPYSHRIMP_APP_VERSION,
            "deviceId": device_id,
        });
        let token_reply = self
            .send_raw("auth/cli/token", Some(&body), &[], false)
            .await
            .map_err(|e| e.into_app_error(&self.site))?;
        let (access_token, refresh_token, access_exp_in, refresh_exp_in) =
            parse_token_bundle(&token_reply.data)?;

        let auth_header = format!("Bearer {access_token}");
        let profile_reply = self
            .send_raw("user/profile", None, &[("Authorization", auth_header.as_str())], true)
            .await
            .map_err(|e| e.into_app_error(&self.site))?;
        let profile = parse_and_verify_profile(&profile_reply.data, &self.site.app_id)?;

        let now_ms = Utc::now().timestamp_millis();
        self.store.write_region(
            self.site.region,
            RegionCredential {
                app_id: self.site.app_id.clone(),
                access_token,
                refresh_token,
                access_expires_at_ms: now_ms + access_exp_in * 1000,
                refresh_expires_at_ms: now_ms + refresh_exp_in * 1000,
                user_id: profile.id.clone(),
                nickname: profile.nickname.clone(),
            },
        )?;
        Ok(profile)
    }

    /// 校验当前已登录账号的 `user/profile`。
    pub async fn fetch_profile(&self) -> AppResult<HappyShrimpProfile> {
        let reply = self.call_authed("user/profile", None, false).await?;
        let profile = parse_and_verify_profile(&reply.data, &self.site.app_id)?;
        // 旧查询返回时用户可能已经切号，不能用旧身份覆盖新凭据。
        if !self.store.read_region(self.region())?.is_some_and(|c| c.user_id == profile.id) {
            return Err(hs_error(HappyShrimpErrorKind::AuthRequired, "登录状态已改变，请刷新账号。"));
        }
        Ok(profile)
    }

    /// 退出登录；`all_devices` 为 true 时先调用网关 `auth/logout` 吊销该站点所有 CLI 会话，再清空本地安全存储。
    pub async fn logout(&self, all_devices: bool) -> AppResult<()> {
        if all_devices && self.store.read_region(self.site.region)?.is_some() {
            let _ = self.call_authed("auth/logout", None, true).await;
        }
        self.store.clear_region(self.site.region)
    }

    /// 携带 `Authorization: Bearer` 发起业务调用；`no_retry` 为 true（如创建生成任务）时绝不静默重试。
    pub async fn call_authed(
        &self,
        path: &str,
        body: Option<&Value>,
        no_retry: bool,
    ) -> AppResult<GatewayReply> {
        let Some(existing) = self.store.read_region(self.site.region)? else {
            return Err(hs_error(
                HappyShrimpErrorKind::AuthRequired,
                "尚未登录当前站点的 HappyShrimp 官网账号，请先完成授权登录。",
            ));
        };
        if existing.app_id != self.site.app_id {
            return Err(hs_error(
                HappyShrimpErrorKind::AuthRequired,
                "本地凭据与所选站点不匹配，请重新登录。",
            ));
        }

        let token = self.get_access_token(false).await?;
        let auth = format!("Bearer {token}");
        match self
            .send_raw(path, body, &[("Authorization", auth.as_str())], !no_retry)
            .await
        {
            Ok(reply) => Ok(reply),
            Err(err) if !no_retry && err.business_code.as_deref() == Some("40102") => {
                let fresh = self.get_access_token(true).await?;
                let fresh_auth = format!("Bearer {fresh}");
                self.send_raw(path, body, &[("Authorization", fresh_auth.as_str())], true)
                    .await
                    .map_err(|e| e.into_app_error(&self.site))
            }
            Err(err) => Err(err.into_app_error(&self.site)),
        }
    }

    /// 付费创建固定使用核验过的同一枚令牌，不允许中途切号或自动重发。
    pub(crate) async fn create_confirmed(&self, payload: &Value, expected: Option<&str>) -> AppResult<GatewayReply> {
        let token = self.get_access_token(false).await?;
        let valid = self.store.read_region(self.region())?.is_some_and(|c|
            c.app_id == self.site.app_id && c.access_token == token && expected.is_none_or(|id| !id.is_empty() && c.user_id == id));
        if !valid {
            return Err(hs_error(HappyShrimpErrorKind::ConfirmationRequired, "登录账号已变化，未提交，请重新报价。"));
        }
        let header = format!("Bearer {token}");
        self.send_raw("cli/generation/create", Some(payload), &[("Authorization", &header)], false).await
            .map_err(|e| e.into_app_error(&self.site))
    }

    /// 获取可用访问令牌；即将过期（<= 60s）或强制刷新时，带锁串行刷新一次。
    pub async fn get_access_token(&self, force_refresh: bool) -> AppResult<String> {
        let Some(cred) = self.store.read_region(self.site.region)? else {
            return Err(hs_error(
                HappyShrimpErrorKind::AuthRequired,
                "尚未登录 HappyShrimp 官网账号，请先授权登录。",
            ));
        };
        let now_ms = Utc::now().timestamp_millis();
        if !force_refresh && cred.access_expires_at_ms > now_ms + ACCESS_REFRESH_SKEW_MS {
            return Ok(cred.access_token);
        }

        let _guard = self.refresh_lock.lock().await;
        let Some(latest) = self.store.read_region(self.site.region)? else {
            return Err(hs_error(
                HappyShrimpErrorKind::AuthRequired,
                "登录态已失效，请重新登录 HappyShrimp 官网账号。",
            ));
        };
        let now_ms = Utc::now().timestamp_millis();
        if latest.access_token != cred.access_token
            && latest.access_expires_at_ms > now_ms + ACCESS_REFRESH_SKEW_MS
        {
            return Ok(latest.access_token);
        }
        if latest.refresh_expires_at_ms <= now_ms {
            let _ = self.store.clear_region(self.site.region);
            return Err(hs_error(
                HappyShrimpErrorKind::AuthRequired,
                "HappyShrimp 登录凭据已过期，请重新登录。",
            ));
        }

        match self
            .send_raw(
                "auth/token/refresh",
                None,
                &[("X-Refresh-Token", latest.refresh_token.as_str())],
                false,
            )
            .await
        {
            Ok(reply) => {
                let (access_token, refresh_token, access_exp_in, refresh_exp_in) =
                    parse_token_bundle(&reply.data)?;
                let refreshed_at = Utc::now().timestamp_millis();
                let next_refresh_exp = if refresh_token == latest.refresh_token {
                    latest.refresh_expires_at_ms
                } else {
                    refreshed_at + refresh_exp_in * 1000
                };
                self.store.write_region(
                    self.site.region,
                    RegionCredential {
                        app_id: latest.app_id,
                        access_token: access_token.clone(),
                        refresh_token,
                        access_expires_at_ms: refreshed_at + access_exp_in * 1000,
                        refresh_expires_at_ms: next_refresh_exp,
                        user_id: latest.user_id,
                        nickname: latest.nickname,
                    },
                )?;
                Ok(access_token)
            }
            Err(err) => {
                if matches!(
                    err.business_code.as_deref(),
                    Some("40101" | "40102" | "40103" | "40104")
                ) {
                    let _ = self.store.clear_region(self.site.region);
                    return Err(hs_error(
                        HappyShrimpErrorKind::AuthRequired,
                        "HappyShrimp 刷新令牌已失效，本地登录态已清空，请重新登录。",
                    ));
                }
                Err(hs_error(
                    HappyShrimpErrorKind::TokenRefreshFailed,
                    format!("刷新 HappyShrimp 登录令牌失败：{}", err.message),
                ))
            }
        }
    }

    async fn send_raw(
        &self,
        path: &str,
        body: Option<&Value>,
        extra_headers: &[(&str, &str)],
        allow_transient_retry: bool,
    ) -> Result<GatewayReply, RawGatewayError> {
        let url = format!("{}/api/v1/{}", self.site.api_base_url.trim_end_matches('/'), path);
        let client = self
            .build_http_client(&url, 30)
            .map_err(|e| RawGatewayError::network(e.message, None))?;
        let method = if path == "user/profile"
            || path == "community/voices/config"
            || path.starts_with("lyrics/")
        {
            Method::GET
        } else {
            Method::POST
        };

        let max_attempts = if allow_transient_retry { 3 } else { 1 };
        for attempt in 0..max_attempts {
            let mut req = client
                .request(method.clone(), &url)
                .header("Accept", "application/json")
                .header("X-App-Id", &self.site.app_id)
                .header("X-Language", "en-US")
                .header("Accept-Language", "en-US");
            for (k, v) in extra_headers {
                req = req.header(*k, *v);
            }
            if let Some(payload) = body {
                req = req.header("Content-Type", "application/json").json(payload);
            }

            let resp = match req.send().await {
                Ok(r) => r,
                Err(err) => {
                    if attempt + 1 < max_attempts {
                        tokio::time::sleep(Duration::from_millis(400 * (1u64 << attempt))).await;
                        continue;
                    }
                    return Err(RawGatewayError::network(
                        format!("连接 HappyShrimp 网关失败: {err}"),
                        None,
                    ));
                }
            };

            let status = resp.status().as_u16();
            let trace_id = resp.headers().get("eagleeye-traceid").and_then(|v| v.to_str().ok())
                .map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            let text = resp.text().await.unwrap_or_default();
            let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

            if (200..300).contains(&status) && parsed.get("success").and_then(Value::as_bool) == Some(true) {
                return Ok(GatewayReply { data: parsed.get("data").cloned().unwrap_or(Value::Null), trace_id });
            }

            let transient = status >= 500 || status == 429 || parsed.get("success").and_then(Value::as_bool).is_none();
            if transient && attempt + 1 < max_attempts {
                tokio::time::sleep(Duration::from_millis(400 * (1u64 << attempt))).await;
                continue;
            }

            let biz_code = parsed.get("errorCode").or_else(|| parsed.get("code"))
                .and_then(json_id_to_string).or_else(|| Some(status.to_string()));
            let raw_msg = parsed.get("errorMessage").or_else(|| parsed.get("message"))
                .and_then(Value::as_str).unwrap_or("").trim().to_string();
            return Err(RawGatewayError {
                business_code: biz_code, http_status: Some(status), trace_id, transient,
                message: if raw_msg.is_empty() { format!("网关返回异常 (HTTP {status})") } else { raw_msg },
            });
        }
        Err(RawGatewayError::network("HappyShrimp 网关请求未返回有效结果".into(), None))
    }
}
