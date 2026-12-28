//! LLM 400/422 协议参数协商、结构化报错分类、脱敏与物理请求账本。
//!
//! 关键安全边界：
//! 1. 仅对明确点名可选参数的 `400/422` 做有限协商，严禁删除输出预算上限或绕过 401/403/429/审核拦截；
//! 2. 所有报错摘要与请求账本强制脱敏，剔除 Bearer 令牌、密钥与长原文片段；
//! 3. 超时、部分响应中断与流解析异常显式标记 `may_have_billed: true`，避免静默重跑造成重复计费。

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::novel::storage::utc_now_iso;

/// 脱敏后的结构化大模型错误诊断信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmErrorDiagnosis {
    pub category: String,
    pub status_code: Option<u16>,
    pub hint: String,
    pub detail: String,
    pub retryable: bool,
    pub may_have_billed: bool,
}

/// 单次物理模型请求的脱敏记账条目（落盘至 `logs/request_ledger.jsonl`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestLedgerEntry {
    pub timestamp: String,
    pub step: String,
    pub slot: String,
    pub protocol: String,
    pub model: String,
    pub attempt: u8,
    pub ok: bool,
    pub status_code: Option<u16>,
    pub param_changes: Vec<String>,
    pub error_category: Option<String>,
    pub hint: Option<String>,
    pub may_have_billed: bool,
    pub elapsed_sec: f64,
}

/// 剥离密钥、凭据与过长正文，防止敏感凭据或客户原稿写入日志与前端报错。
pub fn redact_error_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(200));
    let mut prev_bearer = false;
    for token in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        let lower = token.to_ascii_lowercase();
        let is_secret = prev_bearer
            || lower.starts_with("sk-")
            || lower.starts_with("aiza")
            || lower.starts_with("key-")
            || lower.contains("x-api-key")
            || lower.contains("api_key=")
            || lower.contains("apikey=");
        prev_bearer = lower == "bearer" || lower == "authorization:";
        if is_secret {
            out.push_str("[REDACTED]");
        } else {
            out.push_str(token);
        }
        if out.chars().count() >= 160 {
            break;
        }
    }
    out.chars().take(160).collect()
}

fn is_terminal_body(lower: &str) -> bool {
    [
        "invalid_api_key",
        "incorrect api key",
        "unauthorized",
        "authentication",
        "insufficient",
        "quota",
        "balance",
        "额度",
        "余额",
        "欠费",
        "rate_limit",
        "rate limit",
        "content_filter",
        "content_policy",
        "safety",
        "审核",
        "违规",
        "model_not_found",
        "no such model",
        "does not exist",
        "模型不存在",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

fn has_unsupported_hint(lower: &str) -> bool {
    [
        "unsupported",
        "not support",
        "not allowed",
        "invalid",
        "unrecognized",
        "unknown",
        "extra inputs",
        "extra fields",
        "不支持",
        "无效",
        "未知",
        "不允许",
    ]
    .iter()
    .any(|k| lower.contains(k))
}

fn extract_error_param(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/param")
        .or_else(|| v.pointer("/param"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn mentions_field(body: &str, param: Option<&str>, field: &str) -> bool {
    param.is_some_and(|p| p == field || p.starts_with(&format!("{field}."))) || body.contains(field)
}

/// Chat Completions 协议的 400/422 参数协商：允许 `max_tokens <-> max_completion_tokens`，绝不删除输出上限。
pub fn negotiate_chat_param(status: u16, body: &str, payload: &mut Map<String, Value>) -> Option<String> {
    if status != 400 && status != 422 {
        return None;
    }
    let slice: String = body.chars().take(4000).collect();
    let lower = slice.to_ascii_lowercase();
    if is_terminal_body(&lower) {
        return None;
    }
    let param = extract_error_param(&slice);
    if param.is_none() && !has_unsupported_hint(&lower) {
        return None;
    }
    if let Some(mt) = payload.get("max_tokens").cloned() {
        if mentions_field(&slice, param.as_deref(), "max_tokens") && slice.contains("max_completion_tokens") {
            payload.remove("max_tokens");
            payload.insert("max_completion_tokens".into(), mt);
            return Some("max_tokens->max_completion_tokens".into());
        }
    }
    if let Some(mt) = payload.get("max_completion_tokens").cloned() {
        if mentions_field(&slice, param.as_deref(), "max_completion_tokens") && slice.contains("max_tokens") {
            payload.remove("max_completion_tokens");
            payload.insert("max_tokens".into(), mt);
            return Some("max_completion_tokens->max_tokens".into());
        }
    }
    for k in [
        "response_format",
        "enable_thinking",
        "reasoning_effort",
        "temperature",
        "top_p",
        "presence_penalty",
        "frequency_penalty",
        "stream",
    ] {
        if payload.contains_key(k) && mentions_field(&slice, param.as_deref(), k) {
            payload.remove(k);
            return Some(format!("drop:{k}"));
        }
    }
    None
}

/// Responses 协议的 400/422 参数协商：保留 `max_output_tokens`，仅协商 `reasoning.effort` 与可选字段。
pub fn negotiate_responses_param(status: u16, body: &str, payload: &mut Map<String, Value>) -> Option<String> {
    if status != 400 && status != 422 {
        return None;
    }
    let slice: String = body.chars().take(4000).collect();
    let lower = slice.to_ascii_lowercase();
    if is_terminal_body(&lower) {
        return None;
    }
    let param = extract_error_param(&slice);
    if param.is_none() && !has_unsupported_hint(&lower) {
        return None;
    }
    if let Some(cur_eff) = payload
        .get("reasoning")
        .and_then(|r| r.get("effort"))
        .and_then(Value::as_str)
        .map(String::from)
    {
        if mentions_field(&slice, param.as_deref(), "reasoning")
            || lower.contains("unsupported_value")
            || slice.contains(&cur_eff)
        {
            if cur_eff != "low" && (slice.contains("'low'") || slice.contains("\"low\"") || cur_eff == "none") {
                payload.insert("reasoning".into(), json!({"effort": "low"}));
                return Some(format!("reasoning.effort:{cur_eff}->low"));
            }
            payload.remove("reasoning");
            return Some("drop:reasoning".into());
        }
    }
    for k in ["stream", "text"] {
        if payload.contains_key(k) && mentions_field(&slice, param.as_deref(), k) {
            payload.remove(k);
            return Some(format!("drop:{k}"));
        }
    }
    None
}

/// 解析状态码并给出面向用户的脱敏分类、人话排障建议与计费风险标记。
pub fn classify_llm_error(raw: &str) -> LlmErrorDiagnosis {
    let detail = redact_error_text(raw);
    let lower = raw.to_ascii_lowercase();
    let status_code = ["http 400", "http 401", "http 402", "http 403", "http 404", "http 405", "http 422", "http 429", "http 500", "http 502", "http 503", "http 504"]
        .iter()
        .find_map(|tag| lower.contains(tag).then(|| tag[5..].parse::<u16>().ok()).flatten());

    let (category, hint, retryable, may_have_billed) = match status_code {
        Some(401) => ("auth_invalid", "凭据无效（401）：请检查 API Key 是否完整、过期或填错接入源。", false, false),
        Some(402) => ("quota_exhausted", "余额或额度不足（402）：请前往服务商后台检查账户余额。", false, false),
        Some(403) => {
            if lower.contains("分组") || lower.contains("group") {
                ("group_forbidden", "分组无调用权限（403）：中转站分组限制了该模型或调用方式，请更换令牌分组。", false, false)
            } else if lower.contains("policy") || lower.contains("safety") || lower.contains("审核") || lower.contains("违规") {
                ("policy_blocked", "内容或合规策略拦截（403）：请检查输入提示或素材描述。", false, false)
            } else if lower.contains("model") || lower.contains("region") || lower.contains("country") {
                ("model_forbidden", "模型或地区无权限（403）：该密钥无权调用目标模型或当前地区受限。", false, false)
            } else {
                ("permission_unclear", "权限被拒（403，原因未明）：请核实该密钥对目标模型的实际调用权限（能拉取模型列表不代表有权对话）。", false, false)
            }
        }
        Some(404 | 405) => ("model_or_endpoint_not_found", "接口或模型不存在（404/405）：请核对 Base URL 协议路径与 Model ID。", false, false),
        Some(429) => {
            if ["quota", "insufficient", "balance", "余额", "额度", "欠费"].iter().any(|k| lower.contains(k)) {
                ("quota_exhausted", "额度已耗尽（429）：账户余额或配额不足，请先充值或切换模型。", false, false)
            } else {
                ("rate_limited", "请求触发限流（429）：请稍后重试或降低并发。", true, false)
            }
        }
        Some(400 | 422) => ("param_rejected", "请求参数被服务商拒绝（400/422）：请检查模型协议、思考开关或输出上限配置。", false, false),
        Some(s) if s >= 500 => ("provider_error", "服务商临时错误（5xx）：上游或中转网关波动，可稍后重试。", true, false),
        _ => {
            if lower.contains("timeout") || lower.contains("timed out") || lower.contains("超时") {
                ("timeout_ambiguous", "请求超时：远端可能已开始生成并产生费用，已暂停自动重发，请先检查日志再决定是否重试。", false, true)
            } else if lower.contains("非合法 json") || lower.contains("截断") || lower.contains("流式") || lower.contains("可能已计费") {
                ("stream_or_parse_ambiguous", "响应流中断或解析异常：远端可能已计费，已阻断自动重试与模型切换，请核对账本。", false, true)
            } else {
                ("network_or_unknown", "网络连接或未知异常：请检查接口地址、代理配置与本机网络。", true, false)
            }
        }
    };

    LlmErrorDiagnosis {
        category: category.into(),
        status_code,
        hint: hint.into(),
        detail,
        retryable,
        may_have_billed,
    }
}

/// 追加一条脱敏物理请求记账至 `logs/request_ledger.jsonl`。
pub fn append_request_ledger(log_dir: Option<&Path>, entry: &RequestLedgerEntry) {
    let Some(dir) = log_dir else { return };
    let _ = fs::create_dir_all(dir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("request_ledger.jsonl")) {
        if let Ok(line) = serde_json::to_string(entry) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// 读取最近 N 条物理请求账本记录（最新在前）。
pub fn read_recent_request_ledger(log_dir: &Path, limit: usize) -> Vec<RequestLedgerEntry> {
    let Ok(raw) = fs::read_to_string(log_dir.join("request_ledger.jsonl")) else { return Vec::new() };
    let mut rows: Vec<RequestLedgerEntry> = raw
        .lines()
        .filter_map(|line| serde_json::from_str::<RequestLedgerEntry>(line).ok())
        .collect();
    rows.reverse();
    rows.truncate(limit.clamp(1, 200));
    rows
}

/// 构造一条便捷记账条目。
#[allow(clippy::too_many_arguments)]
pub fn ledger_entry(
    step: &str,
    slot: &str,
    protocol: &str,
    model: &str,
    attempt: u8,
    ok: bool,
    param_changes: Vec<String>,
    err: Option<&LlmErrorDiagnosis>,
    elapsed_sec: f64,
) -> RequestLedgerEntry {
    RequestLedgerEntry {
        timestamp: utc_now_iso(),
        step: step.into(),
        slot: slot.into(),
        protocol: protocol.into(),
        model: model.into(),
        attempt,
        ok,
        status_code: err.and_then(|e| e.status_code).or(if ok { Some(200) } else { None }),
        param_changes,
        error_category: err.map(|e| e.category.clone()),
        hint: err.map(|e| e.hint.clone()),
        may_have_billed: ok || err.is_some_and(|e| e.may_have_billed),
        elapsed_sec,
    }
}
