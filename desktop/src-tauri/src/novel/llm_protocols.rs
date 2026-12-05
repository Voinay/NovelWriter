//! 4 协议原生大模型传输层 —— 支持 OpenAI Chat / OpenAI Responses / Anthropic Messages / Gemini 原生接口。
//!
//! 统一封装思考模式开关（`off` / `auto` / `on`）与响应文本抽取，使每个职能槽位都可自由切换四大主流接口。

use reqwest::Client;
use serde_json::{json, Map, Value};

use crate::novel::json_parser::strip_thinking;
use crate::security::config::EndpointSpec;

/// 统一分发至对应协议并解析文本内容。
pub async fn send_protocol_request(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    match spec.protocol.as_str() {
        "openai_responses" => {
            send_openai_responses(client, spec, system_prompt, user_prompt, expect_json, max_tokens).await
        }
        "anthropic" => {
            send_anthropic(client, spec, system_prompt, user_prompt, max_tokens).await
        }
        "gemini" => {
            send_gemini_native(client, spec, system_prompt, user_prompt, expect_json, max_tokens).await
        }
        _ => send_openai_chat(client, spec, system_prompt, user_prompt, expect_json, max_tokens).await,
    }
}

async fn send_openai_chat(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let url = format!("{}/chat/completions", spec.base_url.trim_end_matches('/'));
    let mut payload = Map::new();
    payload.insert("model".into(), Value::String(spec.model.clone()));
    payload.insert(
        "messages".into(),
        json!([
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt}
        ]),
    );
    payload.insert("temperature".into(), json!(spec.temperature));
    if let Some(mt) = max_tokens {
        if spec.provider == "openai" {
            payload.insert("max_completion_tokens".into(), json!(mt.max(16384)));
        } else {
            payload.insert("max_tokens".into(), json!(mt));
        }
    }
    if expect_json && spec.provider != "qwen" {
        payload.insert("response_format".into(), json!({"type": "json_object"}));
    }
    for (k, v) in &spec.extra_body {
        payload.insert(k.clone(), v.clone());
    }
    if spec.thinking == "off" && !payload.contains_key("enable_thinking") {
        if spec.provider == "qwen" || spec.provider == "deepseek" {
            payload.insert("enable_thinking".into(), Value::Bool(false));
        } else if spec.provider == "google" {
            payload.insert("reasoning_effort".into(), Value::String("none".into()));
        }
    } else if spec.thinking == "on" && !payload.contains_key("enable_thinking") {
        if spec.provider == "qwen" {
            payload.insert("enable_thinking".into(), Value::Bool(true));
        }
    }

    for _ in 0..3 {
        let resp = client
            .post(&url)
            .bearer_auth(&spec.api_key)
            .json(&Value::Object(payload.clone()))
            .send()
            .await
            .map_err(|e| format!("网络异常 ({}): {e}", spec.model))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if status.as_u16() == 400 {
            let mut changed = false;
            for k in ["response_format", "enable_thinking", "reasoning_effort", "temperature"] {
                if payload.contains_key(k) && body.contains(k) {
                    payload.remove(k);
                    changed = true;
                }
            }
            if let Some(mt) = payload.get("max_tokens").cloned() {
                if body.contains("max_completion_tokens") {
                    payload.remove("max_tokens");
                    payload.insert("max_completion_tokens".into(), mt);
                    changed = true;
                }
            }
            if changed {
                continue;
            }
        }
        if !status.is_success() {
            return Err(format!("HTTP {} ({})", status.as_u16(), spec.model));
        }
        let data: Value = serde_json::from_str(&body).map_err(|_| format!("{} 响应非合法 JSON", spec.model))?;
        let content = data.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("");
        let stripped = strip_thinking(content);
        return if stripped.is_empty() { Err(format!("{} 返回内容为空", spec.model)) } else { Ok(stripped) };
    }
    Err(format!("{} 参数协商失败", spec.model))
}

async fn send_openai_responses(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let url = format!("{}/responses", spec.base_url.trim_end_matches('/'));
    let mut payload = Map::new();
    payload.insert("model".into(), Value::String(spec.model.clone()));
    payload.insert("instructions".into(), Value::String(system_prompt.to_string()));
    payload.insert("input".into(), Value::String(user_prompt.to_string()));
    if let Some(mt) = max_tokens {
        payload.insert("max_output_tokens".into(), json!(mt.max(4096)));
    }
    if expect_json {
        payload.insert("text".into(), json!({"format": {"type": "json_object"}}));
    }
    if spec.thinking == "off" {
        payload.insert("reasoning".into(), json!({"effort": "minimal"}));
    } else if spec.thinking == "on" {
        payload.insert("reasoning".into(), json!({"effort": "medium"}));
    }

    let resp = client
        .post(&url)
        .bearer_auth(&spec.api_key)
        .json(&Value::Object(payload))
        .send()
        .await
        .map_err(|e| format!("Responses 网络异常 ({}): {e}", spec.model))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let brief: String = body.chars().take(180).collect();
        return Err(format!("HTTP {} ({}): {brief}", status.as_u16(), spec.model));
    }
    let data: Value = serde_json::from_str(&body).map_err(|_| format!("{} Responses 非合法 JSON", spec.model))?;
    if let Some(txt) = data.get("output_text").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        return Ok(strip_thinking(txt));
    }
    let mut joined = Vec::new();
    if let Some(items) = data.get("output").and_then(Value::as_array) {
        for item in items {
            if let Some(parts) = item.get("content").and_then(Value::as_array) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(Value::as_str) {
                        joined.push(t);
                    }
                }
            }
        }
    }
    let stripped = strip_thinking(&joined.join("\n"));
    if stripped.is_empty() { Err(format!("{} Responses 返回内容为空", spec.model)) } else { Ok(stripped) }
}

async fn send_anthropic(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let base = spec.base_url.trim_end_matches('/');
    let url = if base.ends_with("/messages") { base.to_string() } else { format!("{base}/messages") };
    let mut payload = Map::new();
    payload.insert("model".into(), Value::String(spec.model.clone()));
    payload.insert("system".into(), Value::String(system_prompt.to_string()));
    payload.insert("messages".into(), json!([{"role": "user", "content": user_prompt}]));
    payload.insert("max_tokens".into(), json!(max_tokens.unwrap_or(4096).max(2048)));
    if spec.thinking == "on" {
        payload.insert("thinking".into(), json!({"type": "enabled", "budget_tokens": 2048}));
    } else {
        payload.insert("temperature".into(), json!(spec.temperature));
    }

    let resp = client
        .post(&url)
        .header("x-api-key", &spec.api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&Value::Object(payload))
        .send()
        .await
        .map_err(|e| format!("Anthropic 网络异常 ({}): {e}", spec.model))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let brief: String = body.chars().take(180).collect();
        return Err(format!("HTTP {} ({}): {brief}", status.as_u16(), spec.model));
    }
    let data: Value = serde_json::from_str(&body).map_err(|_| format!("{} Anthropic 响应非合法 JSON", spec.model))?;
    let texts: Vec<&str> = data
        .get("content")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let stripped = strip_thinking(&texts.join("\n"));
    if stripped.is_empty() { Err(format!("{} Anthropic 返回内容为空", spec.model)) } else { Ok(stripped) }
}

async fn send_gemini_native(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let base = spec.base_url.trim_end_matches('/').trim_end_matches("/openai");
    let url = format!("{base}/models/{}:generateContent", spec.model);
    let mut gen_cfg = Map::new();
    gen_cfg.insert("temperature".into(), json!(spec.temperature));
    if let Some(mt) = max_tokens {
        gen_cfg.insert("maxOutputTokens".into(), json!(mt));
    }
    if expect_json {
        gen_cfg.insert("responseMimeType".into(), Value::String("application/json".into()));
    }
    if spec.thinking == "off" {
        gen_cfg.insert("thinkingConfig".into(), json!({"thinkingBudget": 0}));
    } else if spec.thinking == "on" {
        gen_cfg.insert("thinkingConfig".into(), json!({"thinkingBudget": 2048}));
    }

    let payload = json!({
        "systemInstruction": {"parts": [{"text": system_prompt}]},
        "contents": [{"role": "user", "parts": [{"text": user_prompt}]}],
        "generationConfig": Value::Object(gen_cfg),
    });

    let resp = client
        .post(&url)
        .header("x-goog-api-key", &spec.api_key)
        .header("content-type", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Gemini 原生网络异常 ({}): {e}", spec.model))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let brief: String = body.chars().take(180).collect();
        return Err(format!("HTTP {} ({}): {brief}", status.as_u16(), spec.model));
    }
    let data: Value = serde_json::from_str(&body).map_err(|_| format!("{} Gemini 响应非合法 JSON", spec.model))?;
    let parts: Vec<&str> = data
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    let stripped = strip_thinking(&parts.join("\n"));
    if stripped.is_empty() { Err(format!("{} Gemini 返回内容为空", spec.model)) } else { Ok(stripped) }
}
