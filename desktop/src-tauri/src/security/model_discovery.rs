//! 多协议模型列表探测（OpenAI Chat/Responses、Gemini 原生、Anthropic）—— API Key 仅驻留 Rust 侧不回传前端。
//!
//! 关键安全边界：
//! 1. 仅允许 `http://` 或 `https://` 协议；
//! 2. 优先使用用户在输入框刚填写的临时密钥，留空/掩码时按 `provider_id` 从 `0600` 模型注册表或默认 `LLM_API_KEY` 读取。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Instant;

use crate::response::{AppError, AppResult};
use crate::security::config::resolve_primary_llm_creds;
use crate::security::model_registry::resolve_provider_creds_by_id;
use crate::security::role_config::{build_routed_http_client, default_base_for_protocol, normalize_protocol};

/// 单次接口连通性测试回执（严格区分服务可达、可列模型与目标模型实调通过三态）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub reachable: bool,
    pub models_listed: bool,
    pub live_call_verified: bool,
    pub status_code: u16,
    pub elapsed_ms: u64,
    pub model_count: usize,
    pub message: String,
}

/// 轻量测试接入源连通性（不消耗生成额度，绝不将“能拉取模型列表”包装成“有权生成对话”）。
pub async fn test_connection_endpoint(
    workspace_root: &Path,
    protocol: &str,
    base_url: &str,
    api_key_override: Option<&str>,
    provider_id: Option<&str>,
) -> AppResult<ConnectionTestResult> {
    let t0 = Instant::now();
    match fetch_models_for_connection(workspace_root, protocol, base_url, api_key_override, provider_id).await {
        Ok(models) => Ok(ConnectionTestResult {
            ok: true,
            reachable: true,
            models_listed: !models.is_empty(),
            live_call_verified: false,
            status_code: 200,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            model_count: models.len(),
            message: if models.is_empty() {
                "服务可达（未返回模型列表，可手填 Model ID；目标模型实际生成权限需在真实调用时验证）".into()
            } else {
                format!("服务可达并列出 {} 个模型（仅证明列表可读，不代表各模型均有对话权限）", models.len())
            },
        }),
        Err(e) => {
            let diag = crate::novel::llm_errors::classify_llm_error(&e.message);
            Ok(ConnectionTestResult {
                ok: false,
                reachable: diag.status_code.is_some(),
                models_listed: false,
                live_call_verified: false,
                status_code: diag.status_code.unwrap_or(0),
                elapsed_ms: t0.elapsed().as_millis() as u64,
                model_count: 0,
                message: format!("{}（{}）", diag.hint, diag.detail),
            })
        }
    }
}

/// 调用默认 OpenAI 兼容网关的 `GET {base_url}/models`（保留向后兼容入口）。
pub async fn fetch_provider_models(
    workspace_root: &Path,
    base_url: &str,
    api_key_override: Option<&str>,
) -> AppResult<Vec<String>> {
    fetch_models_for_connection(workspace_root, "openai_chat", base_url, api_key_override, None).await
}

/// 按指定接口协议探测模型列表（支持 OpenAI Chat/Responses、Gemini 原生、Anthropic）。
pub async fn fetch_models_for_connection(
    workspace_root: &Path,
    protocol: &str,
    base_url: &str,
    api_key_override: Option<&str>,
    provider_id: Option<&str>,
) -> AppResult<Vec<String>> {
    let saved_prov = provider_id.map(str::trim).filter(|s| !s.is_empty()).and_then(|id| resolve_provider_creds_by_id(workspace_root, id));
    let proto = if protocol.trim().is_empty() {
        saved_prov.as_ref().map(|(p, _, _)| p.clone()).unwrap_or_else(|| "openai_chat".into())
    } else {
        normalize_protocol(protocol)
    };
    let (primary_url, primary_key) = resolve_primary_llm_creds(workspace_root);
    let url_clean = {
        let t = base_url.trim().trim_end_matches('/');
        if !t.is_empty() {
            t.to_string()
        } else if let Some((_, ref su, _)) = saved_prov {
            su.clone()
        } else if !primary_url.is_empty() {
            primary_url
        } else {
            default_base_for_protocol(&proto).to_string()
        }
    };
    if !url_clean.starts_with("http://") && !url_clean.starts_with("https://") {
        return Err(AppError::invalid("Base URL 必须以 http:// 或 https:// 开头"));
    }
    let key = api_key_override
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("••••"))
        .map(String::from)
        .or_else(|| saved_prov.map(|(_, _, k)| k).filter(|k| !k.is_empty()))
        .unwrap_or(primary_key);

    let endpoint = if proto == "gemini" {
        if key.is_empty() { format!("{url_clean}/models") } else { format!("{url_clean}/models?key={key}") }
    } else {
        format!("{url_clean}/models")
    };
    let client = build_routed_http_client(workspace_root, &endpoint, 20, None)?;
    let mut req = client.get(&endpoint);
    if proto == "anthropic" {
        req = req.header("anthropic-version", "2023-06-01");
        if !key.is_empty() { req = req.header("x-api-key", &key); }
    } else if proto != "gemini" && !key.is_empty() {
        req = req.bearer_auth(&key);
    }

    let resp = req.send().await.map_err(|e| AppError::llm(format!("连接模型列表接口失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("拉取模型列表失败: HTTP {}", resp.status().as_u16())));
    }
    let body: Value = resp.json().await.map_err(|e| AppError::llm(format!("解析模型列表 JSON 失败: {e}")))?;

    let mut ids: Vec<String> = if let Some(arr) = body.get("data").and_then(Value::as_array) {
        arr.iter().filter_map(|it| {
            let raw = it.get("id").and_then(Value::as_str)?.trim();
            let clean = raw.strip_prefix("models/").unwrap_or(raw).trim();
            (!clean.is_empty()).then(|| clean.to_string())
        }).collect()
    } else if let Some(arr) = body.get("models").and_then(Value::as_array) {
        arr.iter().filter_map(|it| {
            let raw = it.get("name").or_else(|| it.get("id")).and_then(Value::as_str)?.trim();
            Some(raw.strip_prefix("models/").unwrap_or(raw).to_string())
        }).filter(|s| !s.is_empty()).collect()
    } else {
        Vec::new()
    };
    ids.sort();
    ids.dedup();
    Ok(ids)
}
