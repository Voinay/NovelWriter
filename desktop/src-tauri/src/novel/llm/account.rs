//! 账号模式在解析任何主备网关之前分流。只有未选择账号时才返回 None。

use super::{
    extract_json_payload, json, AppError, AppResult, Instant, JsonPolicy, LLMClient, Value,
};
use crate::accounts::Choice;
use crate::novel::json_parser::strip_thinking;

impl LLMClient {
    pub(super) async fn account_text(
        &self,
        slot: &str,
        step: &str,
        system: &str,
        user: &str,
    ) -> AppResult<Option<(Choice, String)>> {
        let Some(accounts) = &self.accounts else {
            return Ok(None);
        };
        let Some(choice) = accounts.selected()? else {
            return Ok(None);
        };
        let text = self
            .write_with_choice(&choice, slot, step, system, user)
            .await?;
        Ok(Some((choice, text)))
    }

    /// Runtime 在生成前后同时核验选择。切换、断开及授权失效均中止当前请求。
    pub(super) async fn write_with_choice(
        &self,
        choice: &Choice,
        slot: &str,
        step: &str,
        system: &str,
        user: &str,
    ) -> AppResult<String> {
        let accounts = self
            .accounts
            .as_ref()
            .ok_or_else(|| AppError::llm("写作账号未就绪"))?;
        let started = Instant::now();
        let title = choice.provider.title();
        self.push_log(
            step,
            "info",
            &format!("槽位 [{slot}] 使用 {title} · {}", choice.model),
        );
        let prompt = format!(
            "你是小说编辑，只根据本次提供的材料写作。禁止调用工具、访问文件、执行命令或联网。只返回要求的结果。\n\n【任务要求】\n{system}\n\n【输入材料】\n{user}"
        );
        let result = accounts.generate(choice, &prompt).await;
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
        self.push_log(
            step,
            "success",
            &format!("{} 返回 {chars} 字", choice.model),
        );
        Ok(text)
    }
}

/// 按调用阶段复用原有的完整对象、导演和业务检查，账号错误不回显稿件。
pub(super) fn parse_object(raw: &str, policy: &JsonPolicy) -> AppResult<Value> {
    if policy.labels_only(raw) {
        return Err(AppError::llm(
            "导演仅返回字段名或空表，缺少实际分镜，未自动换模",
        ));
    }
    let mut value = extract_json_payload(raw)
        .map_err(|_| AppError::llm("账号模型未返回完整的 JSON 对象，请重试或切换模型。"))?;
    policy
        .validate(&mut value, raw)
        .map_err(|_| AppError::llm("账号模型返回内容未通过本阶段 JSON 校验，未自动换模。"))?;
    Ok(value)
}
