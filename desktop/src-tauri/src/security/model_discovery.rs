//! 统一 OpenAI 兼容端点 `/models` 模型列表探测 —— API Key 仅驻留 Rust 侧不回传前端。
//!
//! 关键安全边界：
//! 1. 仅允许 `http://` 或 `https://` 协议；
//! 2. 优先使用用户在设置框中刚输入的临时密钥，留空时回退读取本地 `0600` 凭据仓中的 `LLM_API_KEY`。

use serde_json::Value;
use std::path::Path;

use crate::response::{AppError, AppResult};
use crate::security::config::resolve_primary_llm_creds;
use crate::security::role_config::build_routed_http_client;

/// 调用兼容网关的 `GET {base_url}/models`（自动遵循全局网络代理）并返回排序去重后的模型 ID 列表。
pub async fn fetch_provider_models(
    workspace_root: &Path,
    base_url: &str,
    api_key_override: Option<&str>,
) -> AppResult<Vec<String>> {
    let (saved_url, saved_key) = resolve_primary_llm_creds(workspace_root);
    let url_clean = {
        let t = base_url.trim().trim_end_matches('/');
        if t.is_empty() { saved_url } else { t.to_string() }
    };
    if !url_clean.starts_with("http://") && !url_clean.starts_with("https://") {
        return Err(AppError::invalid("Base URL 必须以 http:// 或 https:// 开头"));
    }
    let key = api_key_override
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("••••"))
        .map(String::from)
        .unwrap_or(saved_key);

    let endpoint = format!("{url_clean}/models");
    let client = build_routed_http_client(workspace_root, &endpoint, 20, None)?;
    let mut req = client.get(&endpoint);
    if !key.is_empty() {
        req = req.bearer_auth(&key);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| AppError::llm(format!("连接模型列表接口失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::llm(format!("拉取模型列表失败: HTTP {}", resp.status().as_u16())));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| AppError::llm(format!("解析模型列表 JSON 失败: {e}")))?;
    let mut ids: Vec<String> = body
        .get("data")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str).map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    Ok(ids)
}
