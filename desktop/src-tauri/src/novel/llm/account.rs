//! 账号模式在解析任何主备网关之前分流。只有未选择账号时才返回 None。

use super::{extract_json_payload, json, AppError, AppResult, Instant, LLMClient, Value};
use crate::novel::json_parser::strip_thinking;

impl LLMClient {
    pub(super) async fn account_text(
        &self,
        slot: &str,
        step: &str,
        system: &str,
        user: &str,
    ) -> AppResult<Option<String>> {
        let Some(accounts) = &self.accounts else {
            return Ok(None);
        };
        let Some(choice) = accounts.selected()? else {
            return Ok(None);
        };
        let started = Instant::now();
        let title = choice.provider.title();
        self.push_log(step, "info", &format!("槽位 [{slot}] 使用 {title} · {}", choice.model));
        let prompt = format!(
            "你是小说编辑，只根据本次提供的材料写作。禁止调用工具、访问文件、执行命令或联网。只返回要求的结果。\n\n【任务要求】\n{system}\n\n【输入材料】\n{user}"
        );
        let result = accounts.generate(&choice, &prompt).await;
        let raw = result.inspect_err(|e| self.push_log(step, "error", &e.message))?;
        let text = strip_thinking(&raw);
        if text.is_empty() {
            return Err(AppError::llm("账号模型未返回有效文本，请重试。"));
        }
        let chars = text.chars().count();
        self.log_telemetry(&json!({
            "step":step, "slot":slot, "provider":choice.provider, "model":choice.model,
            "elapsed_sec":started.elapsed().as_secs_f64(), "output_chars":chars,
        }));
        self.push_log(step, "success", &format!("{} 返回 {chars} 字", choice.model));
        Ok(Some(text))
    }
}

/// 与网关分支采用相同的完整对象判定，诊断信息不包含稿件内容。
pub(super) fn parse_object(raw: &str) -> AppResult<Value> {
    match extract_json_payload(raw) {
        Ok(value) if value.as_object().is_some_and(|m| m.len() >= 2 || m.values().any(Value::is_array)) => {
            Ok(value)
        }
        _ => Err(AppError::llm("账号模型未返回完整的 JSON 对象，请重试或切换模型。")),
    }
}
