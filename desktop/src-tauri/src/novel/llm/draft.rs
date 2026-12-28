//! 业务校验后的局部修订固定用原稿实际端点。传输失败不切换模型或重发。
use super::*;

/// 局部修订绑定首稿实际使用的提供方和模型，不允许跨渠道回退。
pub(crate) enum Route {
    Api(Box<EndpointSpec>),
    Account(crate::accounts::Choice),
}

impl LLMClient {
    /// 调用结构化 JSON 生成槽位（含内嵌引号防截断约束、截断诊断与残片自动降级）。
    pub async fn call_json(
        &self,
        slot: &str,
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: Option<u32>,
    ) -> AppResult<Value> {
        self.json_draft(
            slot,
            step,
            system_prompt,
            user_prompt,
            max_tokens,
            JsonPolicy::Standard,
        )
        .await
        .map(|x| x.0)
    }

    /// 在候选切换前按业务契约验证 JSON，不从错形的响应猜测缺失字段。
    pub(crate) async fn checked_json(
        &self,
        slot: &str,
        step: &str,
        sys: &str,
        user: &str,
        max: u32,
        check: fn(&mut Value) -> Result<(), String>,
    ) -> AppResult<Value> {
        self.json_draft(slot, step, sys, user, Some(max), JsonPolicy::Checked(check))
            .await
            .map(|x| x.0)
    }

    /// 复用原请求的协议、思考、预算与脱敏遥测，不重新读取绑定或进入回退链。
    pub(crate) async fn request_patch(
        &self,
        route: &Route,
        step: &str,
        sys: &str,
        user: &str,
        max: Option<u32>,
    ) -> AppResult<Option<Value>> {
        self.push_log(step, "info", "校验未通过，正向原模型请求局部修订");
        let raw = match route {
            Route::Api(spec) => {
                if self
                    .accounts
                    .as_ref()
                    .is_some_and(|a| !matches!(a.selected(), Ok(None)))
                {
                    return Err(AppError::llm("写作渠道已改变，停止自动修订"));
                }
                self.chat_one(spec, "reasoning", step, sys, user, true, 1, max)
                    .await
                    .map_err(|_| AppError::llm("修订请求失败，已停止自动修订"))?
            }
            Route::Account(choice) => {
                self.write_with_choice(choice, "reasoning", step, sys, user)
                    .await?
            }
        };
        // 不从截断片段或 JSON 数组中提取单条操作。
        Ok(serde_json::from_str(raw.trim()).ok())
    }

    /// 不把原文、回包或端点配置写入日志。
    pub(crate) fn patch_status(&self, step: &str, msg: &str) {
        self.push_log(step, "info", msg);
    }
}
