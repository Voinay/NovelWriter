//! 按职能角色配置的多协议模型路由与全局网络代理存储（0600 隔离，前端永不接触明文密钥）。
//! 按职能独立配置协议、模型与思考开关，统一处理全局代理及国内直连。

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::response::{AppError, AppResult};
use crate::security::path_policy::SECRET_SETTINGS_FILE;

const DOMESTIC_BYPASS_HOSTS: &[&str] = &[
    "volces.com",
    "aliyuncs.com",
    "deepseek.com",
    "minimaxi.com",
    "xiaomimimo.com",
    "happyshrimp.cn",
    "localhost",
    "127.0.0.1",
];

/// 单个职能槽位前端提交配置（密钥留空或掩码则保留原密钥）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleSlotInput {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub thinking: String,
}

/// 单个职能槽位返回前端的脱敏视图（含 `.env` / 界面合并后的实际生效链）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MaskedRoleSlotView {
    pub protocol: String,
    pub base_url: String,
    pub key_configured: bool,
    pub model: String,
    pub thinking: String,
    pub effective_model: String,
    pub effective_source: String,
    pub effective_base_url: String,
    pub effective_key_configured: bool,
}

/// 全局网络代理与分角色配置保存载荷。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleAndProxySettingsInput {
    pub global_proxy: String,
    pub bypass_domestic_proxy: bool,
    pub roles: HashMap<String, RoleSlotInput>,
}

/// 全局网络代理与分角色配置脱敏视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedRoleAndProxyView {
    pub global_proxy: String,
    pub bypass_domestic_proxy: bool,
    pub roles: HashMap<String, MaskedRoleSlotView>,
}

/// 仅在 Rust 内部使用的完整角色覆盖配置。
#[derive(Debug, Clone)]
pub struct ResolvedRoleOverride {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub thinking: String,
}

fn read_settings_object(workspace_root: &Path) -> Map<String, Value> {
    let file = workspace_root.join(SECRET_SETTINGS_FILE);
    fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_settings_object(workspace_root: &Path, obj: &Map<String, Value>) -> AppResult<()> {
    let file = workspace_root.join(SECRET_SETTINGS_FILE);
    let body = serde_json::to_string_pretty(&Value::Object(obj.clone()))
        .map_err(|e| AppError::io(format!("序列化配置失败: {e}")))?;
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, body.as_bytes()).map_err(|e| AppError::io(format!("写入凭据暂存失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &file).map_err(|e| AppError::io(format!("原子发布配置失败: {e}")))
}

fn load_env_key(workspace_root: &Path, keys: &[&str]) -> String {
    for k in keys {
        if let Ok(v) = env::var(k) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    for file in [
        workspace_root.join(".env.tts"),
        workspace_root.join(".env"),
        workspace_root.join("prototype").join(".env"),
    ] {
        if file.is_file() {
            if let Ok(iter) = dotenvy::from_path_iter(&file) {
                for (k, v) in iter.flatten() {
                    if keys.contains(&k.as_str()) && !v.trim().is_empty() {
                        return v.trim().to_string();
                    }
                }
            }
        }
    }
    String::new()
}

/// 读取全局网络代理配置 `(proxy_url, bypass_domestic_proxy)`。
pub fn resolve_global_proxy(workspace_root: &Path) -> (String, bool) {
    let obj = read_settings_object(workspace_root);
    let saved_proxy = obj
        .get("globalProxy")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let bypass = obj
        .get("bypassDomesticProxy")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !saved_proxy.is_empty() {
        return (saved_proxy, bypass);
    }
    let env_proxy = load_env_key(workspace_root, &["GLOBAL_PROXY", "HTTPS_PROXY", "https_proxy"]);
    (env_proxy, bypass)
}

/// 判断目标 URL 是否应受全局代理路由（若开启国内直连绕过则自动跳过国内常见直连域名）。
pub fn effective_proxy_for_url(
    workspace_root: &Path,
    target_url: &str,
    explicit_override: Option<&str>,
) -> Option<String> {
    if let Some(ov) = explicit_override.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(ov.to_string());
    }
    let (proxy, bypass_domestic) = resolve_global_proxy(workspace_root);
    if proxy.is_empty() {
        return None;
    }
    if bypass_domestic {
        let low = target_url.to_ascii_lowercase();
        if DOMESTIC_BYPASS_HOSTS.iter().any(|h| low.contains(h)) {
            return None;
        }
    }
    Some(proxy)
}

/// 构建自动遵循全局代理（含国内直连绕过）与自定义 CA 证书的异步 HTTP 客户端。
pub fn build_routed_http_client(
    workspace_root: &Path,
    target_url: &str,
    timeout_sec: u64,
    explicit_proxy_override: Option<&str>,
) -> AppResult<Client> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // 使用空闲读超时（仅连续无字节返回达 timeout_sec 才中止），流式持续吐字时绝不中途硬截断；总时长仅做 15 分钟兜底。
        .read_timeout(Duration::from_secs(timeout_sec))
        .timeout(Duration::from_secs((timeout_sec.saturating_mul(6)).max(900)));
    if let Some(p) = effective_proxy_for_url(workspace_root, target_url, explicit_proxy_override) {
        let proxy = reqwest::Proxy::all(&p)
            .map_err(|e| AppError::invalid(format!("全局代理地址 '{p}' 格式无效: {e}")))?;
        builder = builder.proxy(proxy);
    } else {
        // 显式关闭系统/环境变量代理，防止 localhost/127.0.0.1 或国内直连被系统代理劫持报 Direct IP access is not allowed
        builder = builder.no_proxy();
    }
    if let Ok(ca_path) = env::var("SSL_CERT_FILE").or_else(|_| env::var("CURL_CA_BUNDLE")) {
        if let Ok(raw) = fs::read_to_string(ca_path.trim()) {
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
        .map_err(|e| AppError::io(format!("初始化网络客户端失败: {e}")))
}

/// 百炼决策模型的官方 ID 不含 qwen，只匹配完整名称，避免误接管自定义模型。
pub fn infer_provider_from_model(model: &str) -> &'static str {
    let low = model.to_ascii_lowercase();
    if low.contains("gemini") { "google" }
    else if low.contains("claude") { "anthropic" }
    else if low.starts_with("gpt-") || low.starts_with("o1") || low.starts_with("o3") || low.starts_with("o4") { "openai" }
    else if low.contains("deepseek") { "deepseek" }
    else if low.contains("qwen") || matches!(low.as_str(), "decision-model" | "decision-model-preview") { "qwen" }
    else { "llm" }
}

pub fn default_base_for_protocol(protocol: &str) -> &'static str {
    match protocol {
        "anthropic" => "https://api.anthropic.com/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta",
        _ => "https://api.openai.com/v1",
    }
}

pub fn default_thinking_for_role(role: &str) -> &'static str {
    if role == "reasoning" { "auto" } else { "off" }
}

pub fn normalize_protocol(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "openai_responses" | "responses" => "openai_responses".to_string(),
        "anthropic" | "claude" => "anthropic".to_string(),
        "gemini" | "google_native" => "gemini".to_string(),
        _ => "openai_chat".to_string(),
    }
}
pub fn normalize_thinking(raw: &str, role: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "false" | "disabled" => "off".to_string(),
        "on" | "true" | "enabled" => "on".to_string(),
        t if t == "auto" || super::thinking::explicit(t) => t.to_string(),
        _ => default_thinking_for_role(role).to_string(),
    }
}

/// 读取指定职能槽位在 `desktop_settings.json` 中的显式覆盖配置。
pub fn resolve_role_override(workspace_root: &Path, role: &str) -> Option<ResolvedRoleOverride> {
    let key = role.trim().to_ascii_lowercase();
    let obj = read_settings_object(workspace_root);
    let roles = obj.get("roleConfigs").and_then(Value::as_object)?;
    let entry = roles.get(&key)?;
    let parsed: RoleSlotInput = serde_json::from_value(entry.clone()).ok()?;
    if parsed.model.trim().is_empty()
        && parsed.base_url.trim().is_empty()
        && parsed.api_key.trim().is_empty()
        && parsed.protocol.trim().is_empty()
        && parsed.thinking.trim().is_empty()
    {
        return None;
    }
    Some(ResolvedRoleOverride {
        protocol: normalize_protocol(&parsed.protocol),
        base_url: parsed.base_url.trim().trim_end_matches('/').to_string(),
        api_key: parsed.api_key.trim().to_string(),
        model: parsed.model.trim().to_string(),
        thinking: normalize_thinking(&parsed.thinking, &key),
    })
}

/// 返回前端展示的全局代理与五大职能模型脱敏快照。
pub fn read_masked_role_and_proxy(workspace_root: &Path) -> MaskedRoleAndProxyView {
    let (global_proxy, bypass_domestic_proxy) = resolve_global_proxy(workspace_root);
    let obj = read_settings_object(workspace_root);
    let saved_roles = obj.get("roleConfigs").and_then(Value::as_object);

    let mut roles = HashMap::new();
    for role in ["prose", "reasoning", "fast", "asset_review", "decision"] {
        let parsed = saved_roles
            .and_then(|m| m.get(role))
            .and_then(|v| serde_json::from_value::<RoleSlotInput>(v.clone()).ok())
            .unwrap_or_default();
        let (eff_model, eff_src, eff_base, eff_key) = crate::security::config::describe_effective_role(workspace_root, role);
        roles.insert(
            role.to_string(),
            MaskedRoleSlotView {
                protocol: if parsed.protocol.trim().is_empty() { "openai_chat".to_string() } else { normalize_protocol(&parsed.protocol) },
                base_url: parsed.base_url.trim().to_string(),
                key_configured: !parsed.api_key.trim().is_empty(),
                model: parsed.model.trim().to_string(),
                thinking: normalize_thinking(&parsed.thinking, role),
                effective_model: eff_model,
                effective_source: eff_src,
                effective_base_url: eff_base,
                effective_key_configured: eff_key,
            },
        );
    }

    MaskedRoleAndProxyView {
        global_proxy,
        bypass_domestic_proxy,
        roles,
    }
}

/// 原子保存全局代理与五大职能槽位配置（留空密钥保持不变，权限锁定 `0600`）。
pub fn save_role_and_proxy_settings(
    workspace_root: &Path,
    incoming: RoleAndProxySettingsInput,
) -> AppResult<MaskedRoleAndProxyView> {
    let mut obj = read_settings_object(workspace_root);
    obj.insert("globalProxy".into(), Value::String(incoming.global_proxy.trim().to_string()));
    obj.insert("bypassDomesticProxy".into(), Value::Bool(incoming.bypass_domestic_proxy));

    let mut existing_roles = obj
        .get("roleConfigs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    for (role, inc) in incoming.roles {
        let role_k = role.trim().to_ascii_lowercase();
        if !matches!(role_k.as_str(), "prose" | "reasoning" | "fast" | "asset_review" | "decision") {
            continue;
        }
        let mut prev = existing_roles
            .get(&role_k)
            .and_then(|v| serde_json::from_value::<RoleSlotInput>(v.clone()).ok())
            .unwrap_or_default();
        prev.protocol = normalize_protocol(&inc.protocol);
        prev.base_url = inc.base_url.trim().to_string();
        prev.model = inc.model.trim().to_string();
        prev.thinking = normalize_thinking(&inc.thinking, &role_k);
        super::thinking::validate(&prev.protocol, &prev.model, &prev.thinking)?;
        let key_t = inc.api_key.trim();
        if !key_t.is_empty() && !key_t.starts_with("••••") {
            prev.api_key = key_t.to_string();
        }
        existing_roles.insert(
            role_k,
            serde_json::to_value(prev).map_err(|e| AppError::io(e.to_string()))?,
        );
    }
    obj.insert("roleConfigs".into(), Value::Object(existing_roles));

    write_settings_object(workspace_root, &obj)?;
    Ok(read_masked_role_and_proxy(workspace_root))
}
