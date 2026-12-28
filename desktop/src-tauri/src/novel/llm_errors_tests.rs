//! LLM 400/422 参数协商、错误分类脱敏与物理请求账本离线回归测试。
use super::llm_errors::*;
use serde_json::{json, Map, Value};

#[test]
fn chat_and_responses_negotiate_400_422_without_dropping_output_budget() {
    let mut chat: Map<String, Value> = serde_json::from_value(json!({
        "model": "gpt-o",
        "max_tokens": 4096,
        "temperature": 0.7,
        "response_format": {"type": "json_object"}
    }))
    .unwrap();
    let c1 = negotiate_chat_param(400, r#"{"error":{"param":"max_tokens","message":"Use max_completion_tokens instead"}}"#, &mut chat);
    assert_eq!(c1.as_deref(), Some("max_tokens->max_completion_tokens"));
    assert_eq!(chat["max_completion_tokens"], 4096);
    assert!(!chat.contains_key("max_tokens"));

    let c2 = negotiate_chat_param(422, r#"{"error":{"param":"temperature","message":"unsupported parameter"}}"#, &mut chat);
    assert_eq!(c2.as_deref(), Some("drop:temperature"));
    // 绝不因 400/422 直接删掉输出预算上限
    let c3 = negotiate_chat_param(400, r#"{"error":{"param":"max_completion_tokens","message":"invalid value"}}"#, &mut chat);
    assert!(c3.is_none());
    assert_eq!(chat["max_completion_tokens"], 4096);

    // Responses 协议：none -> low 协商并严守 max_output_tokens 不被删除
    let mut resp: Map<String, Value> = serde_json::from_value(json!({
        "model": "gpt-6.2-sol",
        "max_output_tokens": 5500,
        "reasoning": {"effort": "none"}
    }))
    .unwrap();
    let r1 = negotiate_responses_param(400, r#"{"error":{"code":"unsupported_value","param":"reasoning.effort","message":"Supported values: 'low'"}}"#, &mut resp);
    assert_eq!(r1.as_deref(), Some("reasoning.effort:none->low"));
    assert_eq!(resp["reasoning"]["effort"], "low");
    let r2 = negotiate_responses_param(422, r#"{"error":{"param":"max_output_tokens","message":"invalid"}}"#, &mut resp);
    assert!(r2.is_none());
    assert_eq!(resp["max_output_tokens"], 5500);

    // 终态错误（鉴权/额度/风控）绝不走参数协商
    assert!(negotiate_chat_param(400, "content_filter safety violation temperature", &mut chat).is_none());
}

#[test]
fn error_taxonomy_redacts_secrets_and_marks_ambiguous_billing() {
    let e401 = classify_llm_error("HTTP 401 (gpt): invalid_api_key Bearer sk-secret123456789");
    assert_eq!(e401.category, "auth_invalid");
    assert!(!e401.detail.contains("sk-secret123456789"));
    assert!(!e401.may_have_billed);

    let e403_group = classify_llm_error("HTTP 403 (relay): 当前令牌分组不允许调用该模型");
    assert_eq!(e403_group.category, "group_forbidden");
    let e403_plain = classify_llm_error("HTTP 403 (relay): forbidden");
    assert_eq!(e403_plain.category, "permission_unclear");

    let e429_quota = classify_llm_error("HTTP 429 (ds): insufficient quota 余额不足");
    assert_eq!(e429_quota.category, "quota_exhausted");
    assert!(!e429_quota.retryable);
    let e429_rate = classify_llm_error("HTTP 429 (ds): too many requests");
    assert_eq!(e429_rate.category, "rate_limited");
    assert!(e429_rate.retryable);

    let timeout = classify_llm_error("网络异常: operation timed out");
    assert!(timeout.may_have_billed);

    let dir = std::env::temp_dir().join(format!("nw_ledger_{}", uuid::Uuid::new_v4()));
    append_request_ledger(Some(&dir), &ledger_entry("pitch", "reasoning", "openai_responses", "gpt-6.2-sol", 1, false, vec!["reasoning.effort:none->low".into()], Some(&timeout), 12.5));
    let rows = read_recent_request_ledger(&dir, 10);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].may_have_billed);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn negotiated_loop_logs_every_physical_http_attempt_and_blocks_post_bytes_stream_retry() {
    use super::llm_negotiate::{run_negotiated_loop, should_halt_fallback, HttpStepOutcome};
    use super::llm_stream::ProtocolReply;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // 1. 400 -> 参数协商 -> 200：记录 2 次真实物理请求，含准确状态码与 param_changes
    let seq1 = AtomicUsize::new(0);
    let init1: Map<String, Value> = serde_json::from_value(json!({"model": "m1", "max_tokens": 2048})).unwrap();
    let out1 = run_negotiated_loop("openai_chat", "m1", init1, |payload| {
        let n = seq1.fetch_add(1, Ordering::SeqCst);
        async move {
            if n == 0 {
                assert!(payload.contains_key("max_tokens"));
                HttpStepOutcome::HttpError {
                    status: 400,
                    body: r#"{"error":{"param":"max_tokens","message":"Use max_completion_tokens instead"}}"#.into(),
                }
            } else {
                assert!(payload.contains_key("max_completion_tokens"));
                HttpStepOutcome::Success(ProtocolReply { text: "ok".into(), finish_reason: Some("stop".into()), reasoning_chars: 0, streamed: true })
            }
        }
    }).await;
    assert!(out1.result.is_ok());
    assert_eq!(out1.attempts.len(), 2);
    assert_eq!(out1.attempts[0].status_code, Some(400));
    assert_eq!(out1.attempts[0].param_changes, vec!["max_tokens->max_completion_tokens"]);
    assert!(!out1.attempts[0].may_have_billed);
    assert_eq!(out1.attempts[1].status_code, Some(200));
    assert!(out1.attempts[1].ok);

    // 2. 422 -> 参数协商 -> 200：记录 2 次真实物理请求
    let seq2 = AtomicUsize::new(0);
    let init2: Map<String, Value> = serde_json::from_value(json!({"model": "m2", "max_output_tokens": 4096, "reasoning": {"effort": "none"}})).unwrap();
    let out2 = run_negotiated_loop("openai_responses", "m2", init2, |_| {
        let n = seq2.fetch_add(1, Ordering::SeqCst);
        async move {
            if n == 0 {
                HttpStepOutcome::HttpError { status: 422, body: r#"{"error":{"param":"reasoning.effort","message":"unsupported_value, Supported values: 'low'"}}"#.into() }
            } else {
                HttpStepOutcome::Success(ProtocolReply { text: "ok".into(), finish_reason: Some("stop".into()), reasoning_chars: 0, streamed: true })
            }
        }
    }).await;
    assert!(out2.result.is_ok() && out2.attempts.len() == 2 && out2.attempts[0].status_code == Some(422));

    // 3. Responses 流中途断开且已收到字节：严禁去掉 stream 自动重发，且阻断外层切换备用模型
    let seq3 = AtomicUsize::new(0);
    let init3: Map<String, Value> = serde_json::from_value(json!({"model": "m3", "stream": true})).unwrap();
    let out3 = run_negotiated_loop("openai_responses", "m3", init3, |_| {
        seq3.fetch_add(1, Ordering::SeqCst);
        async move {
            HttpStepOutcome::StreamOrParseError { message: "Responses 流式中断 (m3 · 已收 40 字): eof".into(), received_any_bytes: true }
        }
    }).await;
    assert!(out3.result.is_err());
    assert_eq!(seq3.load(Ordering::SeqCst), 1);
    assert_eq!(out3.attempts.len(), 1);
    assert!(out3.may_have_billed);
    assert!(should_halt_fallback(out3.may_have_billed));
}
