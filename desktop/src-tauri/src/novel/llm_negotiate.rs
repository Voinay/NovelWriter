//! 协议层物理 HTTP 请求协商驱动 —— 逐次记录每一次真实 HTTP 发送、400/422 参数变更与防重复计费闸门。
//!
//! 关键安全不变量：
//! 1. 每发出一次真实 HTTP 请求（包括触发协商前的 400/422）都独立产出一笔 `PhysicalAttempt`，绝不合并漏记；
//! 2. 流式响应一旦收到任何响应体字节（`received_any_bytes == true`），绝不降级去掉 `stream` 自动重发；
//! 3. 任何可能已计费的失败（`may_have_billed == true`）向上透出，强制阻断外层重试与备用模型切换。

use serde_json::{Map, Value};
use std::future::Future;
use std::time::Instant;

use crate::novel::llm_errors::{
    negotiate_chat_param, negotiate_responses_param, redact_error_text,
};
use crate::novel::llm_stream::ProtocolReply;

/// 单次真实发出的物理 HTTP 请求结果摘要。
#[derive(Debug, Clone)]
pub struct PhysicalAttempt {
    pub status_code: Option<u16>,
    pub ok: bool,
    pub param_changes: Vec<String>,
    pub error: Option<String>,
    pub may_have_billed: bool,
    pub elapsed_sec: f64,
}

/// 一次协议调用（可能含 1~4 次物理 HTTP 发送）的完整结果与逐次物理请求账目。
#[derive(Debug, Clone)]
pub struct ProtocolOutcome {
    pub result: Result<ProtocolReply, String>,
    pub attempts: Vec<PhysicalAttempt>,
    pub may_have_billed: bool,
}

/// 单次物理 HTTP 步骤的抽象结果（便于生产传输与离线单测共用同一套协商状态机）。
pub enum HttpStepOutcome {
    Success(ProtocolReply),
    HttpError { status: u16, body: String },
    StreamOrParseError { message: String, received_any_bytes: bool },
    TransportError { message: String, may_have_billed: bool },
}

fn round_sec(t0: Instant) -> f64 {
    (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0
}

/// 执行最多 4 轮有限参数协商的物理请求循环，精确记录每一次物理发送并严防已收字节后重复重发。
pub async fn run_negotiated_loop<F, Fut>(
    protocol: &str,
    model: &str,
    payload: Map<String, Value>,
    send_step: F,
) -> ProtocolOutcome
where
    F: FnMut(Map<String, Value>) -> Fut,
    Fut: Future<Output = HttpStepOutcome>,
{
    run_with_effort_guard(protocol, model, false, payload, send_step).await
}

/// 明确指定档位时仍可协商无关字段，但不得静默删除或改变思考参数。
pub(crate) async fn run_with_effort_guard<F, Fut>(
    protocol: &str,
    model: &str,
    pinned: bool,
    payload: Map<String, Value>,
    send_step: F,
) -> ProtocolOutcome
where
    F: FnMut(Map<String, Value>) -> Fut,
    Fut: Future<Output = HttpStepOutcome>,
{
    run_with_policy(protocol, model, pinned, true, payload, send_step).await
}

/// 可选关闭 400/422 参数协商与流式降级重发（`allow_negotiate = false` 时严格最多 1 次物理 HTTP 发送）。
pub(crate) async fn run_with_policy<F, Fut>(
    protocol: &str,
    model: &str,
    pinned: bool,
    allow_negotiate: bool,
    mut payload: Map<String, Value>,
    mut send_step: F,
) -> ProtocolOutcome
where
    F: FnMut(Map<String, Value>) -> Fut,
    Fut: Future<Output = HttpStepOutcome>,
{
    let mut attempts = Vec::new();
    let mut applied_changes: Vec<String> = Vec::new();
    let max_rounds = if allow_negotiate { 4 } else { 1 };

    for _ in 0..max_rounds {
        let t0 = Instant::now();
        let step = send_step(payload.clone()).await;
        let elapsed = round_sec(t0);

        match step {
            HttpStepOutcome::Success(reply) => {
                attempts.push(PhysicalAttempt {
                    status_code: Some(200),
                    ok: true,
                    param_changes: applied_changes.clone(),
                    error: None,
                    may_have_billed: true,
                    elapsed_sec: elapsed,
                });
                return ProtocolOutcome { result: Ok(reply), attempts, may_have_billed: true };
            }
            HttpStepOutcome::HttpError { status, body } => {
                let brief = redact_error_text(&body);
                let mut err_msg = format!("HTTP {status} ({model}): {brief}");
                if allow_negotiate && (status == 400 || status == 422) {
                    let effort = |p: &Map<String, Value>| {
                        ["reasoning", "reasoning_effort", "thinking", "enable_thinking"]
                            .map(|key| p.get(key).cloned())
                    };
                    let prev = pinned.then(|| effort(&payload));
                    let change = if protocol == "openai_responses" {
                        negotiate_responses_param(status, &body, &mut payload)
                    } else {
                        negotiate_chat_param(status, &body, &mut payload)
                    };
                    if prev.is_some_and(|old| old != effort(&payload)) {
                        err_msg = format!("HTTP {status} ({model})：接入源拒绝指定的思考参数，已停止自动降档。{brief}");
                    } else if let Some(ch) = change {
                        applied_changes.push(ch.clone());
                        attempts.push(PhysicalAttempt {
                            status_code: Some(status),
                            ok: false,
                            param_changes: vec![ch],
                            error: Some(err_msg),
                            may_have_billed: false,
                            elapsed_sec: elapsed,
                        });
                        continue;
                    }
                }
                attempts.push(PhysicalAttempt {
                    status_code: Some(status),
                    ok: false,
                    param_changes: applied_changes.clone(),
                    error: Some(err_msg.clone()),
                    may_have_billed: false,
                    elapsed_sec: elapsed,
                });
                return ProtocolOutcome { result: Err(err_msg), attempts, may_have_billed: false };
            }
            HttpStepOutcome::StreamOrParseError { message, received_any_bytes } => {
                let can_drop_stream = allow_negotiate
                    && protocol == "openai_responses"
                    && !received_any_bytes
                    && payload.contains_key("stream")
                    && (message.contains("非合法 JSON") || message.contains("stream"));
                if can_drop_stream {
                    payload.remove("stream");
                    applied_changes.push("drop:stream".into());
                    attempts.push(PhysicalAttempt {
                        status_code: Some(200),
                        ok: false,
                        param_changes: vec!["drop:stream".into()],
                        error: Some(message),
                        may_have_billed: false,
                        elapsed_sec: elapsed,
                    });
                    continue;
                }
                attempts.push(PhysicalAttempt {
                    status_code: Some(200),
                    ok: false,
                    param_changes: applied_changes.clone(),
                    error: Some(message.clone()),
                    may_have_billed: true,
                    elapsed_sec: elapsed,
                });
                return ProtocolOutcome { result: Err(message), attempts, may_have_billed: true };
            }
            HttpStepOutcome::TransportError { message, may_have_billed } => {
                attempts.push(PhysicalAttempt {
                    status_code: None,
                    ok: false,
                    param_changes: applied_changes.clone(),
                    error: Some(message.clone()),
                    may_have_billed,
                    elapsed_sec: elapsed,
                });
                return ProtocolOutcome { result: Err(message), attempts, may_have_billed };
            }
        }
    }

    let msg = format!("{model} 参数协商达到上限（已尝试：{applied_changes:?}）");
    ProtocolOutcome { result: Err(msg), attempts, may_have_billed: false }
}

/// 判定外层模型降级链是否应立即中止（一旦本次请求可能已计费，禁止自动切换备用模型重复扣费）。
pub fn should_halt_fallback(may_have_billed: bool) -> bool {
    may_have_billed
}
