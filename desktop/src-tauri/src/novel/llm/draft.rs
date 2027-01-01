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

impl LLMClient {
    /// 自由行文与普通文本调用共用路由。保留实际作者仅供本次会话定向返修。
    pub(crate) async fn text_draft(
        &self,
        slot: &str,
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: Option<u32>,
    ) -> AppResult<(String, Route)> {
        if let Some((choice, text)) = self
            .account_text(slot, step, system_prompt, user_prompt)
            .await?
        {
            return Ok((text, Route::Account(choice)));
        }
        let chain = self.build_fallback_chain(slot)?;
        let chain_desc = chain
            .iter()
            .map(|s| s.display_label.as_str())
            .collect::<Vec<_>>()
            .join(" → ");
        let in_chars = system_prompt.chars().count() + user_prompt.chars().count();
        self.push_log(
            step,
            "info",
            &format!("槽位 [{slot}] 启动文本生成 | 输入 {in_chars} 字 | 候选链：{chain_desc}"),
        );
        let mut errors = Vec::new();
        for (idx, spec) in chain.iter().enumerate() {
            if idx > 0 {
                self.push_log(
                    step,
                    "warn",
                    &format!("主候选失败，自动降级切换至备用模型：{}", spec.display_label),
                );
            }
            match self
                .chat_one(
                    spec,
                    slot,
                    step,
                    system_prompt,
                    user_prompt,
                    false,
                    3,
                    max_tokens,
                )
                .await
            {
                Ok(txt) => return Ok((txt, Route::Api(Box::new(spec.clone())))),
                Err((e, billed)) => {
                    errors.push(e);
                    if should_halt_fallback(billed) {
                        self.push_log(
                            step,
                            "error",
                            "上次请求可能已计费，已阻断自动切换备用模型以防重复扣费",
                        );
                        break;
                    }
                }
            }
        }
        Err(AppError::llm(format!(
            "槽位 [{slot}] 调用失败: {}",
            errors.join(" | ")
        )))
    }

    /// 另一稿或一次性反馈只交原作者。网络异常不自动重试、不转发给下一位作者。
    pub(crate) async fn same_author_text(
        &self,
        route: &Route,
        step: &str,
        sys: &str,
        user: &str,
        limit: u32,
    ) -> AppResult<String> {
        match route {
            Route::Account(c) => self.write_with_choice(c, "prose", step, sys, user).await,
            Route::Api(spec) => {
                if self
                    .accounts
                    .as_ref()
                    .is_some_and(|a| !matches!(a.selected(), Ok(None)))
                {
                    return Err(AppError::llm("写作渠道已改变，停止自动修订"));
                }
                self.chat_one(spec, "prose", step, sys, user, false, 1, Some(limit))
                    .await
                    .map_err(|(error, billed)| {
                        AppError::llm(if billed {
                            format!("修订可能已计费，{error}")
                        } else {
                            error
                        })
                    })
            }
        }
    }

    /// 显式单次调用（仅发主端点、零自动重试、零自动换模），用于短片创意与盲选。
    pub(crate) async fn single_shot_text(
        &self,
        slot: &str,
        step: &str,
        sys: &str,
        user: &str,
        expect_json: bool,
        max_tokens: Option<u32>,
    ) -> AppResult<SingleShotOutput> {
        let t0 = Instant::now();
        if let Some((choice, text)) = self.account_text(slot, step, sys, user).await? {
            return Ok(SingleShotOutput {
                text,
                route: Route::Account(choice),
                model: "writing_account".into(),
                provider: "account".into(),
                protocol: "account".into(),
                requested_thinking: "account_default".into(),
                elapsed_sec: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            });
        }
        let chain = resolve_slot_chain(&self.workspace_root, slot)?;
        let mut spec = chain
            .into_iter()
            .next()
            .ok_or_else(|| AppError::llm(format!("槽位 [{slot}] 未配置可用模型")))?;
        crate::security::thinking::resolve_film_legacy_switch(&mut spec);
        let text = self
            .chat_one(&spec, slot, step, sys, user, expect_json, 1, max_tokens)
            .await
            .map_err(|(e, billed)| {
                AppError::llm(if billed {
                    format!("请求失败（可能已计费，未自动重试或换模）：{e}")
                } else {
                    format!("请求失败（未自动重试或换模）：{e}")
                })
            })?;
        Ok(SingleShotOutput {
            text,
            route: Route::Api(Box::new(spec.clone())),
            model: spec.model,
            provider: spec.provider,
            protocol: spec.protocol,
            requested_thinking: spec.thinking,
            elapsed_sec: (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        })
    }

    /// 绑定同一路由的单次补问（绝不换模或自动重试）。
    pub(crate) async fn single_shot_same_route(
        &self,
        route: &Route,
        slot: &str,
        step: &str,
        sys: &str,
        user: &str,
        expect_json: bool,
        max_tokens: Option<u32>,
    ) -> AppResult<String> {
        match route {
            Route::Account(c) => self.write_with_choice(c, slot, step, sys, user).await,
            Route::Api(spec) => {
                if self
                    .accounts
                    .as_ref()
                    .is_some_and(|a| !matches!(a.selected(), Ok(None)))
                {
                    return Err(AppError::llm("写作渠道已改变，已停止补问"));
                }
                self.chat_one(spec, slot, step, sys, user, expect_json, 1, max_tokens)
                    .await
                    .map_err(|(e, billed)| {
                        AppError::llm(if billed {
                            format!("补问失败（可能已计费，未自动重试）：{e}")
                        } else {
                            format!("补问失败（未自动重试）：{e}")
                        })
                    })
            }
        }
    }
}

/// 显式单次调用返回正文、同路由句柄与脱敏元数据。
pub(crate) struct SingleShotOutput {
    pub text: String,
    pub route: Route,
    pub model: String,
    pub provider: String,
    pub protocol: String,
    pub requested_thinking: String,
    pub elapsed_sec: f64,
}
