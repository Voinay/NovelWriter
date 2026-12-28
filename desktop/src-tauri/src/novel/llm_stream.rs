//! OpenAI Chat & Responses SSE 流式响应增量解析器（自动兼容普通 JSON 响应与流内错误事件）。
//!
//! 关键收益：
//! 1. 流式逐块接收字节，彻底避免中转站/代理因 60s 无响应体字节而强制断开（502/504/EOF）；
//! 2. 实时统计 `reasoning_content`（思考字数）、`content`（正文/JSON 输出字数）、`finish_reason` 与流内 `error`/`response.failed` 事件。

use reqwest::Response;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::novel::json_parser::strip_thinking;

/// 协议层统一返回结构：携带最终文本、截断原因与流式遥测指标。
#[derive(Debug, Clone)]
pub struct ProtocolReply {
    pub text: String,
    pub finish_reason: Option<String>,
    pub reasoning_chars: usize,
    pub streamed: bool,
}

/// 显式长度耗尽是供应商终止信号，与暂时网络故障分开处理。
pub(super) fn exhausted(reason: Option<&str>) -> bool {
    matches!(reason, Some("length" | "max_tokens" | "MAX_TOKENS" | "max_output_tokens"))
}

/// 流式进度实时计数器（供后台心跳每 2s 推送给界面，并记录是否已收到任何响应字节）。
#[derive(Debug, Default)]
pub struct StreamCounters {
    pub reasoning_chars: AtomicUsize,
    pub content_chars: AtomicUsize,
    pub received_bytes: AtomicUsize,
}

fn compact_preview(raw: &str, max_chars: usize) -> String {
    raw.replace(['\r', '\n'], " ").chars().take(max_chars).collect()
}

fn extract_responses_output_text(val: &Value) -> String {
    if let Some(ot) = val.get("output_text").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        return ot.to_string();
    }
    let mut joined = Vec::new();
    if let Some(items) = val.get("output").and_then(Value::as_array) {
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
    joined.join("\n")
}

fn consume_chat_sse_line(
    line: &str,
    content: &mut String,
    finish_reason: &mut Option<String>,
    stream_err: &mut Option<String>,
    reasoning_chars: &mut usize,
    content_chars: &mut usize,
    counters: Option<&Arc<StreamCounters>>,
) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return false;
    }
    let data_str = trimmed.strip_prefix("data:").map(str::trim).unwrap_or("");
    if data_str.is_empty() || data_str == "[DONE]" {
        return !data_str.is_empty();
    }
    let Ok(val) = serde_json::from_str::<Value>(data_str) else {
        return false;
    };
    if let Some(em) = val.pointer("/error/message").and_then(Value::as_str) {
        *stream_err = Some(compact_preview(em, 200));
        return true;
    }
    if let Some(choice) = val.pointer("/choices/0") {
        if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            *finish_reason = Some(fr.to_string());
        }
        if let Some(delta) = choice.get("delta") {
            if let Some(rc) = delta.get("reasoning_content").or_else(|| delta.get("reasoning")).and_then(Value::as_str) {
                *reasoning_chars += rc.chars().count();
                if let Some(c) = counters { c.reasoning_chars.store(*reasoning_chars, Ordering::Relaxed); }
            }
            if let Some(ct) = delta.get("content").and_then(Value::as_str) {
                content.push_str(ct);
                *content_chars += ct.chars().count();
                if let Some(c) = counters { c.content_chars.store(*content_chars, Ordering::Relaxed); }
            }
        }
    }
    true
}

/// 逐块读取 OpenAI Chat SSE 响应流；若中转站无视 `stream: true` 返回普通 JSON，自动无缝解析。
pub async fn read_openai_chat_stream(
    mut resp: Response,
    model: &str,
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    let is_sse = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
    let (mut raw_bytes, mut offset, mut content) = (Vec::new(), 0, String::new());
    let (mut finish_reason, mut stream_err) = (None, None);
    let (mut reasoning_chars, mut content_chars, mut saw_sse) = (0usize, 0usize, is_sse);

    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("流式读取中断 ({model} · 已收 {content_chars} 字): {e}"))? {
        if let Some(c) = counters { c.received_bytes.fetch_add(chunk.len(), Ordering::Relaxed); }
        raw_bytes.extend_from_slice(&chunk);
        // 在完整事件行上解码，避免网络分块截开中文字符。
        while let Some(nl) = raw_bytes[offset..].iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&raw_bytes[offset..offset + nl]);
            offset += nl + 1;
            if consume_chat_sse_line(&line, &mut content, &mut finish_reason, &mut stream_err, &mut reasoning_chars, &mut content_chars, counters) {
                saw_sse = true;
            }
        }
    }
    let line_buf = String::from_utf8_lossy(&raw_bytes[offset..]);
    if !line_buf.trim().is_empty() && consume_chat_sse_line(&line_buf, &mut content, &mut finish_reason, &mut stream_err, &mut reasoning_chars, &mut content_chars, counters) {
        saw_sse = true;
    }
    if let Some(err) = stream_err {
        return Err(format!("{model} 流式报错: {err}"));
    }
    if saw_sse && (!content.trim().is_empty() || exhausted(finish_reason.as_deref())) {
        let stripped = strip_thinking(&content);
        return if stripped.is_empty() && !exhausted(finish_reason.as_deref()) {
            Err(format!("{model} 流式返回内容为空（仅含思考内容 {reasoning_chars} 字）"))
        } else {
            Ok(ProtocolReply { text: stripped, finish_reason, reasoning_chars, streamed: true })
        };
    }

    let body = String::from_utf8_lossy(&raw_bytes);
    let data: Value = serde_json::from_str(&body).map_err(|_| {
        format!("{model} 响应非合法 JSON（{} 字节）: {}", raw_bytes.len(), compact_preview(&body, 220))
    })?;
    if let Some(err_msg) = data.pointer("/error/message").and_then(Value::as_str) {
        return Err(format!("{model} 网关报错: {}", compact_preview(err_msg, 200)));
    }
    let fr = data.pointer("/choices/0/finish_reason").and_then(Value::as_str).map(String::from);
    let stripped = strip_thinking(data.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or(""));
    if stripped.is_empty() && !exhausted(fr.as_deref()) { Err(format!("{model} 返回内容为空")) } else { Ok(ProtocolReply { text: stripped, finish_reason: fr, reasoning_chars, streamed: false }) }
}

fn consume_responses_sse_line(
    line: &str,
    content: &mut String,
    finish_reason: &mut Option<String>,
    stream_err: &mut Option<String>,
    reasoning_chars: &mut usize,
    content_chars: &mut usize,
    counters: Option<&Arc<StreamCounters>>,
) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return trimmed.starts_with("event:");
    }
    let data_str = trimmed.strip_prefix("data:").map(str::trim).unwrap_or("");
    if data_str.is_empty() || data_str == "[DONE]" {
        return !data_str.is_empty();
    }
    let Ok(val) = serde_json::from_str::<Value>(data_str) else {
        return false;
    };
    let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    if ev_type == "error" || ev_type == "response.failed" {
        let em = val
            .pointer("/error/message")
            .or_else(|| val.pointer("/response/error/message"))
            .or_else(|| val.get("message"))
            .and_then(Value::as_str)
            .unwrap_or(data_str);
        *stream_err = Some(compact_preview(em, 220));
    } else if ev_type == "response.output_text.delta" {
        if let Some(d) = val.get("delta").and_then(Value::as_str) {
            content.push_str(d);
            *content_chars += d.chars().count();
            if let Some(c) = counters { c.content_chars.store(*content_chars, Ordering::Relaxed); }
        }
    } else if ev_type.contains("reasoning") && ev_type.ends_with(".delta") {
        if let Some(d) = val.get("delta").and_then(Value::as_str) {
            *reasoning_chars += d.chars().count();
            if let Some(c) = counters { c.reasoning_chars.store(*reasoning_chars, Ordering::Relaxed); }
        }
    } else if ev_type == "response.incomplete" {
        *finish_reason = val.pointer("/response/incomplete_details/reason").and_then(Value::as_str).map(String::from).or_else(|| Some("length".into()));
    } else if ev_type == "response.completed" || ev_type == "response.output_text.done" {
        if ev_type == "response.completed" { *finish_reason = Some("stop".into()); }
        if content.is_empty() {
            if let Some(t) = val.get("text").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                content.push_str(t);
            } else if let Some(resp_obj) = val.get("response") {
                let extracted = extract_responses_output_text(resp_obj);
                if !extracted.is_empty() { content.push_str(&extracted); }
            }
        }
    }
    true
}

/// 逐块读取 OpenAI Responses SSE 响应流；若网关返回普通 JSON，自动无缝解析；流内报错明确透出原因。
pub async fn read_openai_responses_stream(
    mut resp: Response,
    model: &str,
    counters: Option<&Arc<StreamCounters>>,
) -> Result<ProtocolReply, String> {
    let is_sse = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
    let (mut raw_bytes, mut offset, mut content) = (Vec::new(), 0, String::new());
    let (mut finish_reason, mut stream_err) = (None, None);
    let (mut reasoning_chars, mut content_chars, mut saw_sse) = (0usize, 0usize, is_sse);

    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Responses 流式中断 ({model} · 已收 {content_chars} 字): {e}"))? {
        if let Some(c) = counters { c.received_bytes.fetch_add(chunk.len(), Ordering::Relaxed); }
        raw_bytes.extend_from_slice(&chunk);
        // 在完整事件行上解码，避免网络分块截开中文字符。
        while let Some(nl) = raw_bytes[offset..].iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&raw_bytes[offset..offset + nl]);
            offset += nl + 1;
            if consume_responses_sse_line(&line, &mut content, &mut finish_reason, &mut stream_err, &mut reasoning_chars, &mut content_chars, counters) {
                saw_sse = true;
            }
        }
    }
    let line_buf = String::from_utf8_lossy(&raw_bytes[offset..]);
    if !line_buf.trim().is_empty() && consume_responses_sse_line(&line_buf, &mut content, &mut finish_reason, &mut stream_err, &mut reasoning_chars, &mut content_chars, counters) {
        saw_sse = true;
    }
    if let Some(err) = stream_err {
        return Err(format!("{model} Responses 流式报错: {err}"));
    }
    if saw_sse && (!content.trim().is_empty() || exhausted(finish_reason.as_deref())) {
        let stripped = strip_thinking(&content);
        return if stripped.is_empty() && !exhausted(finish_reason.as_deref()) {
            Err(format!("{model} Responses 流式返回为空"))
        } else {
            Ok(ProtocolReply { text: stripped, finish_reason, reasoning_chars, streamed: true })
        };
    }

    let body = String::from_utf8_lossy(&raw_bytes);
    let data: Value = serde_json::from_str(&body).map_err(|_| {
        format!("{model} Responses 非合法 JSON（{} 字节）: {}", raw_bytes.len(), compact_preview(&body, 220))
    })?;
    if let Some(err_msg) = data.pointer("/error/message").and_then(Value::as_str) {
        return Err(format!("{model} Responses 网关报错: {}", compact_preview(err_msg, 200)));
    }
    let stripped = strip_thinking(&extract_responses_output_text(&data));
    let finish_reason = data.pointer("/incomplete_details/reason").and_then(Value::as_str).map(String::from);
    if stripped.is_empty() && !exhausted(finish_reason.as_deref()) {
        Err(format!("{model} Responses 返回内容为空（{} 字节）", raw_bytes.len()))
    } else {
        Ok(ProtocolReply { text: stripped, finish_reason, reasoning_chars, streamed: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sse_line_parser_tracks_reasoning_content_and_finish_reason() {
        let counters = Arc::new(StreamCounters::default());
        let (mut content, mut fr, mut err, mut rc, mut cc) = (String::new(), None, None, 0, 0);
        for l in [
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"思考中\"}}]}",
            "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"ok\\\":\"},\"finish_reason\":null}]}",
            "data: {\"choices\":[{\"delta\":{\"content\":\"true}\"},\"finish_reason\":\"stop\"}]}",
            "data: [DONE]",
        ] {
            assert!(consume_chat_sse_line(l, &mut content, &mut fr, &mut err, &mut rc, &mut cc, Some(&counters)));
        }
        assert_eq!(content, "{\"ok\":true}");
        assert_eq!(fr.as_deref(), Some("stop"));
        assert!(err.is_none());
        assert_eq!(counters.reasoning_chars.load(Ordering::Relaxed), 3);
        assert_eq!(counters.content_chars.load(Ordering::Relaxed), 11);
    }

    #[test]
    fn test_responses_sse_line_parser_tracks_deltas_completion_and_errors() {
        let counters = Arc::new(StreamCounters::default());
        let (mut content, mut fr, mut err, mut rc, mut cc) = (String::new(), None, None, 0, 0);
        for l in [
            "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"推演\"}",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"{\\\"a\\\":1}\"}",
            "data: {\"type\":\"response.completed\"}",
        ] {
            assert!(consume_responses_sse_line(l, &mut content, &mut fr, &mut err, &mut rc, &mut cc, Some(&counters)));
        }
        assert_eq!(content, "{\"a\":1}");
        assert_eq!(fr.as_deref(), Some("stop"));
        assert!(err.is_none());
        assert_eq!(counters.reasoning_chars.load(Ordering::Relaxed), 2);
        assert_eq!(counters.content_chars.load(Ordering::Relaxed), 7);

        let mut err2 = None;
        consume_responses_sse_line(
            "data: {\"type\":\"error\",\"error\":{\"message\":\"invalid stream param\"}}",
            &mut content, &mut fr, &mut err2, &mut rc, &mut cc, None,
        );
        assert_eq!(err2.as_deref(), Some("invalid stream param"));
    }
}

#[cfg(test)]
#[tokio::test]
async fn empty_length_stream_preserves_finish_reason_for_telemetry() {
    let input = r#"data: {"choices":[{"delta":{"role":"assistant"},"finish_reason":"length"}]}

data: [DONE]

"#;
    let response = reqwest::Response::from(tauri::http::Response::new(input.as_bytes().to_vec()));
    let reply = read_openai_chat_stream(response,"local",None).await.unwrap();
    assert_eq!(reply.finish_reason.as_deref(),Some("length"));
    assert!(reply.text.is_empty() && reply.streamed);
}

#[cfg(test)]
#[tokio::test]
async fn reasoning_only_budget_is_not_a_json_error() {
    for body in [
        r#"data: {"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
        r#"{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}"#,
    ] {
        let response = reqwest::Response::from(tauri::http::Response::new(body.as_bytes().to_vec()));
        let reply = read_openai_responses_stream(response,"local",None).await.unwrap();
        assert!(reply.text.is_empty() && exhausted(reply.finish_reason.as_deref()));
    }
}
