//! 4 协议原生大模型传输层 —— 支持 OpenAI Chat / OpenAI Responses / Anthropic Messages / Gemini 原生接口。
//!
//! 统一封装思考模式开关、有限 400/422 参数协商与逐次物理 HTTP 请求账目回传。

use reqwest::Client;
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use crate::novel::json_parser::strip_thinking;
use crate::novel::llm_errors::redact_error_text;
use crate::novel::llm_negotiate::{
    run_negotiated_loop, HttpStepOutcome, PhysicalAttempt, ProtocolOutcome,
};
use crate::novel::llm_stream::{
    read_openai_chat_stream, read_openai_responses_stream, ProtocolReply, StreamCounters,
};
use crate::security::config::EndpointSpec;

/// 统一解析生效的输出上限与来源（模型中心 `max_tokens_override` > 阶段默认值 > 供应商默认）。
pub fn resolve_effective_max_tokens(spec: &EndpointSpec, stage_default: Option<u32>) -> (Option<u32>, &'static str) {
    if let Some(ov) = spec.max_tokens_override {
        (Some(ov), "model_override")
    } else if let Some(sd) = stage_default {
        // 旧版协议默认下限只作用在阶段建议，用户显式预算不能被抬高。
        let floor = match spec.protocol.as_str(){
            "openai_responses"=>4096,
            "openai_chat" if spec.provider=="openai"=>16384,
            _=>0,
        };
        (Some(sd.max(floor)), "stage_default")
    } else {
        (None, "provider_default")
    }
}

/// 统一分发至对应协议并回传每次真实发出的物理 HTTP 请求账目。
pub async fn send_protocol_request_tracked(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
    counters: Option<&Arc<StreamCounters>>,
) -> ProtocolOutcome {
    let (eff_max, _) = resolve_effective_max_tokens(spec, max_tokens);
    match spec.protocol.as_str() {
        "openai_responses" => {
            send_openai_responses(client, spec, system_prompt, user_prompt, expect_json, eff_max, counters).await
        }
        "anthropic" => wrap_single_attempt(send_anthropic(client, spec, system_prompt, user_prompt, eff_max)).await,
        "gemini" => wrap_single_attempt(send_gemini_native(client, spec, system_prompt, user_prompt, expect_json, eff_max)).await,
        _ => send_openai_chat(client, spec, system_prompt, user_prompt, expect_json, eff_max, counters).await,
    }
}

/// 兼容旧签名的协议请求入口。
pub async fn send_protocol_request(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    send_protocol_request_tracked(client, spec, system_prompt, user_prompt, expect_json, max_tokens, counters)
        .await
        .result
}

async fn wrap_single_attempt(
    fut: impl std::future::Future<Output = Result<ProtocolReply, (Option<u16>, String, bool)>>,
) -> ProtocolOutcome {
    let t0 = Instant::now();
    let res = fut.await;
    let elapsed = (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    match res {
        Ok(reply) => ProtocolOutcome {
            result: Ok(reply),
            attempts: vec![PhysicalAttempt {
                status_code: Some(200),
                ok: true,
                param_changes: vec![],
                error: None,
                may_have_billed: true,
                elapsed_sec: elapsed,
            }],
            may_have_billed: true,
        },
        Err((status, msg, billed)) => ProtocolOutcome {
            result: Err(msg.clone()),
            attempts: vec![PhysicalAttempt {
                status_code: status,
                ok: false,
                param_changes: vec![],
                error: Some(msg),
                may_have_billed: billed,
                elapsed_sec: elapsed,
            }],
            may_have_billed: billed,
        },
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
) -> ProtocolOutcome {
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
            payload.insert("max_completion_tokens".into(), json!(mt));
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
    if spec.thinking == "off" && !payload.contains_key("thinking") && !payload.contains_key("enable_thinking") {
        if spec.provider == "qwen" || spec.provider == "deepseek" {
            payload.insert("enable_thinking".into(), Value::Bool(false));
        } else if spec.provider == "google" {
            payload.insert("reasoning_effort".into(), Value::String("none".into()));
        }
    } else if spec.thinking == "on" && !payload.contains_key("enable_thinking") && spec.provider == "qwen" {
        payload.insert("enable_thinking".into(), Value::Bool(true));
    }

    let url_ref = url.as_str();
    run_negotiated_loop("openai_chat", &spec.model, payload, |body_map| async move {
        let before_bytes = counters.map(|c| c.received_bytes.load(Ordering::Relaxed)).unwrap_or(0);
        let resp = match client.post(url_ref).bearer_auth(&spec.api_key).json(&Value::Object(body_map)).send().await {
            Ok(r) => r,
            Err(e) => return HttpStepOutcome::TransportError { message: format!("网络异常 ({}): {e}", spec.model), may_have_billed: e.is_timeout() },
        };
        let status = resp.status();
        if !status.is_success() {
            return HttpStepOutcome::HttpError { status: status.as_u16(), body: resp.text().await.unwrap_or_default() };
        }
        match read_openai_chat_stream(resp, &spec.model, counters).await {
            Ok(reply) => HttpStepOutcome::Success(reply),
            Err(message) => {
                let after = counters.map(|c| c.received_bytes.load(Ordering::Relaxed)).unwrap_or(0);
                HttpStepOutcome::StreamOrParseError { message, received_any_bytes: after > before_bytes }
            }
        }
    })
    .await
}

async fn send_openai_responses(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    expect_json: bool,
    max_tokens: Option<u32>,
    counters: Option<&Arc<StreamCounters>>,
) -> ProtocolOutcome {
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
        payload.insert("max_output_tokens".into(), json!(mt));
    }
    if expect_json {
        payload.insert("text".into(), json!({"format": {"type": "json_object"}}));
    }
    if spec.thinking == "off" {
        payload.insert("reasoning".into(), json!({"effort": "none"}));
    } else if spec.thinking == "production_high" {
        payload.insert("reasoning".into(), json!({"effort": "high"}));
    } else if spec.thinking == "director_low" {
        payload.insert("reasoning".into(), json!({"effort": "low"}));
    } else if spec.thinking == "on" {
        payload.insert("reasoning".into(), json!({"effort": "medium"}));
    }

    let url_ref = url.as_str();
    run_negotiated_loop("openai_responses", &spec.model, payload, |body_map| async move {
        let before_bytes = counters.map(|c| c.received_bytes.load(Ordering::Relaxed)).unwrap_or(0);
        let resp = match client.post(url_ref).bearer_auth(&spec.api_key).json(&Value::Object(body_map)).send().await {
            Ok(r) => r,
            Err(e) => return HttpStepOutcome::TransportError { message: format!("Responses 网络异常 ({}): {e}", spec.model), may_have_billed: e.is_timeout() },
        };
        let status = resp.status();
        if !status.is_success() {
            return HttpStepOutcome::HttpError { status: status.as_u16(), body: resp.text().await.unwrap_or_default() };
        }
        match read_openai_responses_stream(resp, &spec.model, counters).await {
            Ok(reply) => HttpStepOutcome::Success(reply),
            Err(message) => {
                let after = counters.map(|c| c.received_bytes.load(Ordering::Relaxed)).unwrap_or(0);
                HttpStepOutcome::StreamOrParseError { message, received_any_bytes: after > before_bytes }
            }
        }
    })
    .await
}

async fn send_anthropic(
    client: &Client,
    spec: &EndpointSpec,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: Option<u32>,
) -> Result<ProtocolReply, (Option<u16>, String, bool)> {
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
        .map_err(|e| (None, format!("Anthropic 网络异常 ({}): {e}", spec.model), e.is_timeout()))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let code = status.as_u16();
        return Err((Some(code), format!("HTTP {code} ({}): {}", spec.model, redact_error_text(&body)), false));
    }
    let data: Value = serde_json::from_str(&body)
        .map_err(|_| (Some(200), format!("{} Anthropic 响应非合法 JSON", spec.model), true))?;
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
        Err((Some(200), format!("{} Anthropic 返回内容为空", spec.model), true))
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
) -> Result<ProtocolReply, (Option<u16>, String, bool)> {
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
        .map_err(|e| (None, format!("Gemini 原生网络异常 ({}): {e}", spec.model), e.is_timeout()))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let code = status.as_u16();
        return Err((Some(code), format!("HTTP {code} ({}): {}", spec.model, redact_error_text(&body)), false));
    }
    let data: Value = serde_json::from_str(&body)
        .map_err(|_| (Some(200), format!("{} Gemini 响应非合法 JSON", spec.model), true))?;
    let parts: Vec<&str> = data
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    let stripped = strip_thinking(&parts.join("\n"));
    let fr = data.pointer("/candidates/0/finishReason").and_then(Value::as_str).map(String::from);
    if stripped.is_empty() {
        Err((Some(200), format!("{} Gemini 返回内容为空", spec.model), true))
    } else {
        Ok(ProtocolReply { text: stripped, finish_reason: fr, reasoning_chars: 0, streamed: false })
    }
}
