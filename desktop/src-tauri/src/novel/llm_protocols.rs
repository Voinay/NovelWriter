//! 4 协议原生大模型传输层 —— 支持 OpenAI Chat / OpenAI Responses / Anthropic Messages / Gemini 原生接口。
//!
//! 统一封装思考模式开关（`off` / `auto` / `on`）与响应文本抽取，使每个职能槽位都可自由切换四大主流接口。

use reqwest::Client;
use serde_json::{json, Map, Value};
use std::sync::Arc;

use crate::novel::json_parser::strip_thinking;
use crate::novel::llm_stream::{
    read_openai_chat_stream, read_openai_responses_stream, ProtocolReply, StreamCounters,
};
use crate::security::config::EndpointSpec;

/// 统一分发至对应协议并解析文本内容（OpenAI Chat 默认启用 SSE 流式防断连与字数遥测）。
pub async fn send_protocol_request(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    let eff_max = spec.max_tokens_override.or(max_tokens);
    match spec.protocol.as_str() {
        "openai_responses" => {
            send_openai_responses(client, spec, system_prompt, user_prompt, expect_json, eff_max, counters).await
        }
        "anthropic" => send_anthropic(client, spec, system_prompt, user_prompt, eff_max).await,
        "gemini" => send_gemini_native(client, spec, system_prompt, user_prompt, expect_json, eff_max).await,
        _ => send_openai_chat(client, spec, system_prompt, user_prompt, expect_json, eff_max, counters).await,
    }
}

async fn send_openai_chat(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    let url = format!("{}/chat/completions", spec.base_url.trim_end_matches('/'));
    let mut payload = Map::new();
    payload.insert("model".into(), Value::String(spec.model.clone()));
    payload.insert("stream".into(), Value::Bool(true));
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
    } else if spec.thinking == "on" && !payload.contains_key("enable_thinking") && spec.provider == "qwen" {
        payload.insert("enable_thinking".into(), Value::Bool(true));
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
        if status.as_u16() == 400 {
            let body = resp.text().await.unwrap_or_default();
            let mut changed = false;
            for k in ["response_format", "enable_thinking", "reasoning_effort", "temperature", "stream"] {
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
            let brief: String = body.chars().take(180).collect();
            return Err(format!("HTTP 400 ({}): {brief}", spec.model));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let brief: String = body.chars().take(180).collect();
            return Err(format!("HTTP {} ({}): {brief}", status.as_u16(), spec.model));
        }
        return read_openai_chat_stream(resp, &spec.model, counters).await;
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
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    let url = format!("{}/responses", spec.base_url.trim_end_matches('/'));
    let mut payload = Map::new();
    payload.insert("model".into(), Value::String(spec.model.clone()));
    payload.insert("stream".into(), Value::Bool(true));
    payload.insert("instructions".into(), Value::String(system_prompt.to_string()));
    let input_text = if expect_json && !user_prompt.to_ascii_lowercase().contains("json") {
        format!("{user_prompt}\n\n(Output must be a single valid JSON object.)")
    } else {
        user_prompt.to_string()
    };
    payload.insert("input".into(), Value::String(input_text));
    if let Some(mt) = max_tokens {
        payload.insert("max_output_tokens".into(), json!(mt.max(4096)));
    }
    if expect_json {
        payload.insert("text".into(), json!({"format": {"type": "json_object"}}));
    }
    if spec.thinking == "off" {
        payload.insert("reasoning".into(), json!({"effort": "none"}));
    } else if spec.thinking == "on" {
        payload.insert("reasoning".into(), json!({"effort": "medium"}));
    }

    for _ in 0..4 {
        let resp = client
            .post(&url)
            .bearer_auth(&spec.api_key)
            .json(&Value::Object(payload.clone()))
            .send()
            .await
            .map_err(|e| format!("Responses 网络异常 ({}): {e}", spec.model))?;
        let status = resp.status();
        if status.as_u16() == 400 {
            let body = resp.text().await.unwrap_or_default();
            let mut changed = false;
            if let Some(cur_eff) = payload.get("reasoning").and_then(|r| r.get("effort")).and_then(Value::as_str).map(String::from) {
                if body.contains("reasoning") || body.contains("unsupported_value") || body.contains(&cur_eff) {
                    if cur_eff != "low" && body.contains("'low'") {
                        payload.insert("reasoning".into(), json!({"effort": "low"}));
                    } else {
                        payload.remove("reasoning");
                    }
                    changed = true;
                }
            }
            for k in ["stream", "text", "max_output_tokens"] {
                if payload.contains_key(k) && body.contains(k) {
                    payload.remove(k);
                    changed = true;
                }
            }
            if changed {
                continue;
            }
            let brief: String = body.chars().take(180).collect();
            return Err(format!("HTTP 400 ({}): {brief}", spec.model));
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let brief: String = body.chars().take(180).collect();
            return Err(format!("HTTP {} ({}): {brief}", status.as_u16(), spec.model));
        }
        match read_openai_responses_stream(resp, &spec.model, counters).await {
            Ok(reply) => return Ok(reply),
            Err(e) if payload.contains_key("stream") && (e.contains("非合法 JSON") || e.contains("流式报错") || e.contains("stream")) => {
                payload.remove("stream");
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Err(format!("{} Responses 参数协商失败", spec.model))
}

async fn send_anthropic(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: Option<u32>,
) -> Result<ProtocolReply, String> {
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
    let fr = data.get("stop_reason").and_then(Value::as_str).map(String::from);
    if stripped.is_empty() {
        Err(format!("{} Anthropic 返回内容为空", spec.model))
    } else {
        Ok(ProtocolReply { text: stripped, finish_reason: fr, reasoning_chars: 0, streamed: false })
    }
}

async fn send_gemini_native(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
) -> Result<ProtocolReply, String> {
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
    let fr = data.pointer("/candidates/0/finishReason").and_then(Value::as_str).map(String::from);
    if stripped.is_empty() {
        Err(format!("{} Gemini 返回内容为空", spec.model))
    } else {
        Ok(ProtocolReply { text: stripped, finish_reason: fr, reasoning_chars: 0, streamed: false })
    }
}
