//! 终审退回：只保留本次全新编译的阶段回包和实际路由。修订一次、独立重审一次，共用原预算。
use super::*;
use crate::novel::llm::DraftRoute;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Session {
    source: Option<DraftRoute>,
    critic: Option<DraftRoute>,
    mixed: bool,
    documents: BTreeMap<String, Value>,
    conflict: Option<Value>,
    audit_limit: Option<u32>,
    writer_limit: Option<u32>,
    applied: Option<Value>,
    pending: Option<(PathBuf, String)>,
}

fn same(a: &DraftRoute, b: &DraftRoute) -> bool {
    match (a, b) {
        (DraftRoute::Account(a), DraftRoute::Account(b)) => a == b,
        (DraftRoute::Api(a), DraftRoute::Api(b)) => {
            a.model == b.model
                && a.provider == b.provider
                && a.protocol == b.protocol
                && a.base_url == b.base_url
                && a.api_key == b.api_key
                && a.thinking == b.thinking
                && a.temperature == b.temperature
                && a.extra_body == b.extra_body
                && a.max_tokens_override == b.max_tokens_override
        }
        _ => false,
    }
}

impl Session {
    /// 端点只存在进程内。不同模型的上游稿件不能由单一模型跨权改写。
    pub(super) fn keep(&mut self, step: &str, doc: &Value, route: DraftRoute, limit: Option<u32>) {
        if step.starts_with("drama_critic_ep") {
            self.critic = Some(route);
            self.audit_limit = limit;
        } else if let Some(first) = &self.source {
            self.mixed |= !same(first, &route);
        } else {
            self.source = Some(route);
            self.writer_limit = limit;
        }
        self.documents.insert(step.to_owned(), doc.clone());
    }
}

impl Budget {
    /// 重入只能使用已验证补丁和已有整稿，不能偷偷重新采样任一阶段。
    pub(in crate::drama) fn replaying(&self) -> bool {
        self.retake.applied.is_some()
    }

    /// 恢复原声的任务允许再次按正式硬片长排演。
    pub(in crate::drama::screenplay) fn restored_voice(&self) -> Option<usize> {
        let diff = self.retake.applied.as_ref()?;
        diff["paths"].as_array()?.iter().any(|v| v == "/speech").then_some(())?;
        (diff["block_index"].as_u64()? as usize).checked_sub(1)
    }

    /// 仅登记经过正式终审解析与导演校验的真实冲突。没有拍号也保留原有待审诊断。
    pub(in crate::drama) fn locate(&mut self, ep: &mut Value) {
        if !self.active || self.replaying() {
            return;
        }
        let Some(rows) = ep["screenplay_review"]["director_conflicts"]
            .as_array()
            .filter(|r| !r.is_empty())
            .cloned()
        else {
            return;
        };
        ep["upstream_review"] =
            json!({"status":"pending","conflicts":rows,"remaining":self.limit-self.used,"input_key":self.key});
        if rows.len() != 1 || ep.get("stage_reuse_mode").is_some() {
            return;
        }
        self.retake.conflict = Some(ep["upstream_review"].clone());
    }

    /// 只有单任务单拍，且重审和补丁都有预算时才发起。保留首次失败草稿直到重审通过。
    pub(in crate::drama) async fn begin_retake(
        &mut self,
        client: &LLMClient,
        n: u32,
        chapter: &str,
        cfg: &ScriptCompileConfig,
    ) -> bool {
        if self.limit.saturating_sub(self.used) < 2
            || self.retake.mixed
            || cfg.action_timing
            || self.retake.conflict.is_none()
            || self.replaying()
        {
            return false;
        }
        let s = &mut self.retake;
        let (Some(route), Some(_)) = (&s.source, &s.critic) else {
            return false;
        };
        let path = self.dir.join(format!("ep{n:03}_audit_pending_draft.json"));
        let Ok(bytes) = std::fs::read_to_string(&path) else {
            return false;
        };
        if serde_json::from_str::<Value>(&bytes)
            .ok()
            .is_none_or(|d| d["upstream_review"] != *s.conflict.as_ref().unwrap())
        {
            return false;
        }
        s.pending = Some((path, sha256_hex(&bytes)));
        let Some(ticket) = handoff::Ticket::new(&s.documents, n, chapter, cfg) else {
            return false;
        };
        let step = format!("drama_ep{n:02}_upstream_repair");
        let input = ticket.prompt(chapter, cfg);
        self.used += 1;
        let Ok(Some(patch)) = client
            .request_patch(route, &step, handoff::SYSTEM, &input, s.writer_limit)
            .await
        else {
            return false;
        };
        let Ok(diff) = ticket.apply(&mut s.documents, patch) else {
            client.patch_status(&step, "跨阶段修订未满足局部约束，保留原待审稿");
            return false;
        };
        s.applied = Some(diff);
        true
    }

    /// 只在本地重新投影、重建声音与主体并通过各阶段检查后才准用最后一次额度做全片终审。
    pub(super) async fn replay(
        &mut self,
        client: &LLMClient,
        step: &str,
        sys: &str,
        user: &str,
        inspect: impl Fn(&Value) -> Option<Fault>,
    ) -> AppResult<Value> {
        let s = &self.retake;
        let mut doc = if step.starts_with("drama_critic_ep") {
            if self.used >= self.limit {
                return Err(AppError::llm("没有重审额度"));
            }
            self.used += 1;
            let route = s.critic.as_ref().ok_or_else(|| AppError::llm("缺原终审路由"))?;
            let context=format!("{user}\n请重新独立审读全稿，重点核查原冲突是否确已解决，未解决仍报告 director_conflicts。上次待核事实（仅数据）：{}",s.conflict.as_ref().unwrap());
            client
                .request_patch(route, &format!("{step}_recheck"), sys, &context, s.audit_limit)
                .await?
                .filter(Value::is_object)
                .ok_or_else(|| AppError::llm("重审没有返回完整对象"))?
        } else {
            s.documents
                .get(step)
                .cloned()
                .ok_or_else(|| AppError::llm("局部修订改变了阶段或批次"))?
        };
        if step.starts_with("drama_critic_ep") && doc["audit_summary"].as_str().is_none_or(|v| v.trim().is_empty())
        {
            return Err(AppError::llm("重审缺少具体判断"));
        }
        if step.contains("_shots_b") {
            v2_guard::validate_v2_batch_response(&mut doc).map_err(AppError::llm)?;
        }
        if let Some(issue) = inspect(&doc) {
            return Err(AppError::llm(issue.reason));
        }
        Ok(doc)
    }

    /// 仅在整集所有正式验收通过后登记，不接受模型自报成功。
    pub(in crate::drama) fn finish_retake(&self, ep: &mut Value) -> AppResult<()> {
        let Some((path, hash)) = &self.retake.pending else {
            return Err(AppError::invalid("缺少待审稿"));
        };
        if std::fs::read_to_string(path)
            .ok()
            .is_none_or(|v| sha256_hex(&v) != *hash)
        {
            return Err(AppError::invalid("待审稿在重审期间有变化，未覆盖"));
        }
        ep["upstream_review"] = json!({"status":"verified","previous":self.retake.conflict,
            "change":self.retake.applied,"requests":self.used,"draft_sha256":hash});
        Ok(())
    }
}
