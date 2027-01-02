//! 多槽位异步大模型与 Decision 客户端 —— 含 SSE 流式实时字数播报、运行日志落盘、重试降级与遥测记账。
//!
//! 关键边界：
//! 1. 日志文件仅记录槽位、模型名、耗时、输出字数与脱敏报错，严禁写入 API Key；
//! 2. JSON 解析委托给 `novel::json_parser`；
//! 3. 每次重试、截断（`finish_reason=length`）与主备模型降级都实时写入 `runtime.log` 并推送 `studio-log`。

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use crate::novel::json_parser::extract_json_payload;
use crate::novel::llm_errors::{append_request_ledger, classify_llm_error, ledger_entry};
use crate::novel::llm_log::emit_runtime_log;
use crate::novel::llm_negotiate::should_halt_fallback;
use crate::novel::llm_protocols::resolve_effective_max_tokens;
use crate::novel::llm_stream::StreamCounters;
use crate::response::{AppError, AppResult};
use crate::security::config::{resolve_slot_chain, EndpointSpec};
use crate::security::role_config::build_routed_http_client;

pub(crate) mod director_budget;
mod json_policy;
mod production_budget;
pub(crate) use json_policy::JsonPolicy;
mod draft;
pub(crate) use draft::{Route as DraftRoute, SingleShotOutput};
mod account;

/// 推送给前端顶部进度条的实时事件载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioProgressEvent {
    pub project: String,
    pub stage: String,
    pub message: String,
    pub percent: u8,
}

/// 向主窗口广播当前生成阶段进度（同时记录关键阶段切换至实时运行日志）。
pub fn emit_progress(app: Option<&AppHandle>, project: &str, stage: &str, message: &str, percent: u8) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "studio-progress",
            StudioProgressEvent {
                project: project.to_string(),
                stage: stage.to_string(),
                message: message.to_string(),
                percent,
            },
        );
    } else {
        println!("  [{percent:>3}%] [{stage}] {message}");
    }
}

/// 构建自动兼容标准 `SSL_CERT_FILE` / `CURL_CA_BUNDLE` 证书环境变量的 HTTP 客户端。
pub fn build_http_client(timeout_sec: u64) -> Result<Client, String> {
    let mut builder = Client::builder().timeout(Duration::from_secs(timeout_sec));
    if let Ok(ca_path) = std::env::var("SSL_CERT_FILE").or_else(|_| std::env::var("CURL_CA_BUNDLE")) {
        if let Ok(raw) = fs::read_to_string(ca_path.trim()) {
            for chunk in raw.split_inclusive("-----END CERTIFICATE-----") {
                if let Some(pos) = chunk.find("-----BEGIN CERTIFICATE-----") {
                    if let Ok(cert) = reqwest::Certificate::from_pem(chunk[pos..].as_bytes()) {
                        builder = builder.add_root_certificate(cert);
                    }
                }
            }
        }
    }
    builder.build().map_err(|e| format!("HTTP 客户端初始化失败: {e}"))
}

/// 绑定当前工作区与脱敏遥测目录的大模型客户端（支持流式字数心跳与运行日志）。
pub struct LLMClient {
    pub(crate) accounts: Option<Arc<crate::accounts::Runtime>>,
    pub workspace_root: PathBuf,
    pub log_dir: Option<PathBuf>,
    progress_ctx: Option<(AppHandle, String, String, u8)>,
}

impl LLMClient {
    pub fn new(workspace_root: &Path, log_dir: Option<PathBuf>) -> Self {
        if let Some(ref d) = log_dir {
            let _ = fs::create_dir_all(d);
        }
        Self { workspace_root: workspace_root.to_path_buf(), log_dir, progress_ctx: None, accounts: crate::accounts::installed() }
    }

    /// 绑定实时进度播报上下文：在调用期间每 2 秒推送当前模型名、流式已收字数、尝试次数与耗时。
    pub fn with_progress(mut self, app: Option<&AppHandle>, project: &str, stage: &str, percent: u8) -> Self {
        if let Some(h) = app {
            self.progress_ctx = Some((h.clone(), project.to_string(), stage.to_string(), percent));
        }
        self
    }

    fn push_log(&self, step: &str, level: &str, msg: &str) {
        let (app, proj) = match &self.progress_ctx {
            Some((h, p, _, _)) => (Some(h), p.as_str()),
            None => (None, ""),
        };
        emit_runtime_log(app, self.log_dir.as_deref(), proj, step, level, msg);
    }

    fn log_telemetry(&self, record: &Value) {
        if let Some(ref dir) = self.log_dir {
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("telemetry.jsonl")) {
                if let Ok(line) = serde_json::to_string(record) {
                    let _ = writeln!(f, "{line}");
                }
            }
        }
    }

    async fn chat_one(
        &self,
        spec: &EndpointSpec,
        slot: &str,
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        expect_json: bool,
        attempts: u64,
        max_tokens: Option<u32>,
    ) -> Result<String, (String, bool)> {
        let client = build_routed_http_client(&self.workspace_root, &spec.base_url, spec.timeout_sec, None).map_err(|e| (e.message, false))?;
        let (eff_max, mt_source) = resolve_effective_max_tokens(spec, max_tokens);
        let mt_lbl = eff_max.map(|v| format!("{v}({mt_source})")).unwrap_or_else(|| "provider_default".into());
        let (mut last_err, mut last_billed, mut physical_seq) = (String::new(), false, 0u8);
        for attempt in 1..=attempts {
            let t0 = Instant::now();
            let counters = Arc::new(StreamCounters::default());
            self.push_log(step, "info", &format!("尝试 #{attempt}/{attempts} → {} [{} · 思考:{} · max_tokens:{mt_lbl} · 空闲超时:{}s]", spec.display_label, spec.protocol, spec.thinking, spec.timeout_sec));
            let hb_task = self.progress_ctx.clone().map(|(h, proj, stg, pct)| {
                let (lbl, think, cnt) = (spec.display_label.clone(), spec.thinking.clone(), Arc::clone(&counters));
                emit_progress(Some(&h), &proj, &stg, &format!("正在调用 {lbl}（思考:{think} · 第 {attempt} 次）..."), pct);
                tokio::spawn(async move {
                    let mut sec = 0u64;
                    loop {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        sec += 2;
                        let out_c = cnt.content_chars.load(Ordering::Relaxed);
                        let rsn_c = cnt.reasoning_chars.load(Ordering::Relaxed);
                        let msg = if out_c > 0 { format!("{lbl} 正在流式输出（已收 {out_c} 字 · 第 {attempt} 次 · {sec}s）...") }
                            else if rsn_c > 0 { format!("{lbl} 思考中（已思考 {rsn_c} 字 · 第 {attempt} 次 · {sec}s）...") }
                            else { format!("正在等待 {lbl} 首字响应（第 {attempt} 次 · 已耗时 {sec}s）...") };
                        emit_progress(Some(&h), &proj, &stg, &msg, pct);
                    }
                })
            });

            let allow_negotiate = attempts > 1;
            let outcome = crate::novel::llm_protocols::send_protocol_request_with_policy(&client, spec, system_prompt, user_prompt, expect_json, max_tokens, Some(&counters), allow_negotiate).await;
            if let Some(t) = hb_task { t.abort(); }
            let elapsed = (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0;

            for pa in &outcome.attempts {
                physical_seq = physical_seq.saturating_add(1);
                let diag = pa.error.as_deref().map(classify_llm_error);
                let mut entry = ledger_entry(step, slot, &spec.protocol, &spec.model, physical_seq, pa.ok, pa.param_changes.clone(), diag.as_ref(), pa.elapsed_sec);
                if pa.status_code.is_some() { entry.status_code = pa.status_code; }
                entry.may_have_billed = pa.may_have_billed || entry.may_have_billed;
                append_request_ledger(self.log_dir.as_deref(), &entry);
            }

            match outcome.result {
                Ok(reply) => {
                    let out_chars = reply.text.chars().count();
                    self.log_telemetry(&json!({
                        "step": step, "slot": slot, "protocol": spec.protocol, "provider": spec.provider,
                        "model": spec.model, "thinking": spec.thinking, "elapsed_sec": elapsed,
                        "attempt": attempt, "physical_attempts": physical_seq, "streamed": reply.streamed,
                        "output_chars": out_chars, "reasoning_chars": reply.reasoning_chars,
                        "finish_reason": reply.finish_reason, "stage_max_tokens": max_tokens,
                        "model_max_tokens_override": spec.max_tokens_override, "effective_max_tokens": eff_max, "max_tokens_source": mt_source,
                    }));
                    if reply.text.trim().is_empty() && super::llm_stream::exhausted(reply.finish_reason.as_deref()) {
                        let msg = format!("{} 输出达到上限且无正文（可能已计费），跳过重试与切换", spec.display_label);
                        self.push_log(step, "warn", &msg);
                        return Err((msg, true));
                    }
                    self.push_log(step, "success", &format!("✓ {} 完成（耗时 {elapsed}s · 输出 {out_chars} 字{}{}{}）", spec.display_label, if reply.reasoning_chars > 0 { format!(" · 思考 {} 字", reply.reasoning_chars) } else { String::new() }, if reply.streamed { " · 流式" } else { "" }, reply.finish_reason.as_deref().map(|r| format!(" · finish={r}")).unwrap_or_default()));
                    if super::llm_stream::exhausted(reply.finish_reason.as_deref()) {
                        self.push_log(step, "warn", &format!("⚠️ {} 触发 max_tokens 上限截断（输出 {out_chars} 字），建议在「模型中心」调大 Max Tokens", spec.display_label));
                    }
                    return Ok(reply.text);
                }
                Err(e) => {
                    let diag = classify_llm_error(&e);
                    let billed = outcome.may_have_billed || diag.may_have_billed;
                    last_billed = billed;
                    last_err = format!("{}（{}）", diag.hint, diag.detail);
                    let stop_retry = !diag.retryable || billed;
                    self.push_log(step, if stop_retry || attempt == attempts { "error" } else { "warn" }, &format!("✗ {} 第 {attempt} 次失败（{elapsed}s）[{}]{}：{}", spec.display_label, diag.category, if billed { "·可能已计费" } else { "" }, diag.hint));
                    if let Some((ref h, ref proj, ref stg, pct)) = self.progress_ctx {
                        let brief: String = diag.hint.chars().take(72).collect();
                        emit_progress(Some(h), proj, stg, &format!("{} 第 {attempt} 次失败({brief})", spec.display_label), pct);
                    }
                    if stop_retry || attempt == attempts { break; }
                }
            }
            tokio::time::sleep(Duration::from_millis(800 * attempt)).await;
        }
        Err((last_err, last_billed))
    }

    fn build_fallback_chain(&self, slot: &str) -> AppResult<Vec<EndpointSpec>> {
        let mut chain = resolve_slot_chain(&self.workspace_root, slot)?;
        if !slot.eq_ignore_ascii_case("fast") {
            if let Ok(fast_chain) = resolve_slot_chain(&self.workspace_root, "fast") {
                for f in fast_chain {
                    if !chain.iter().any(|c| c.provider == f.provider && c.model == f.model) {
                        chain.push(f);
                    }
                }
            }
        }
        Ok(chain)
    }

    /// 调用文本生成槽位（按主备模型链自动降级）。
    pub async fn call_text(&self, slot: &str, step: &str, system_prompt: &str, user_prompt: &str, max_tokens: Option<u32>) -> AppResult<String> {
        self.text_draft(slot, step, system_prompt, user_prompt, max_tokens).await.map(|(text, _)| text)
    }

    /// 留下实际成功的端点和预算供同一轮局部修订使用。路由仅在内存中流转。
    pub(crate) async fn json_draft(&self, slot: &str, step: &str, system_prompt: &str, user_prompt: &str, max_tokens: Option<u32>, policy: JsonPolicy) -> AppResult<(Value, draft::Route, Option<u32>)> {
        let json_sys = format!(
            "{system_prompt}\n\n【JSON 语法硬约束】：顶层必须返回单个完整 JSON Object `{{...}}`（严禁只返回数组 `[...]` 或残缺片段）；JSON 字符串值内部引用台词、地名、法器名时一律使用『』或中文弯引号“”，严禁在字符串值内部出现未转义的英文直双引号 `\"`！"
        );
        if let Some((choice, raw)) = self.account_text(slot, step, &json_sys, user_prompt).await? {
            return Ok((account::parse_object(&raw, &policy)?, draft::Route::Account(choice), max_tokens));
        }
        let mut chain = self.build_fallback_chain(slot)?;
        if let JsonPolicy::Director(_,low)=policy {
            if low {director_budget::retry_low(&mut chain)?;}
            for spec in &mut chain {
                if director_budget::prefer_output(spec) {
                    self.push_log(step, "info", &format!("导演分组 {} 自动模式优先输出正文，关闭额外思考",spec.model));
                }
            }
        }
        let chain_desc = chain.iter().map(|s| s.display_label.as_str()).collect::<Vec<_>>().join(" → ");
        let in_chars = json_sys.chars().count() + user_prompt.chars().count();
        self.push_log(step, "info", &format!("槽位 [{slot}] 启动 JSON 编译 | 输入 {in_chars} 字 | 候选链：{chain_desc}"));
        let mut errors = Vec::new();
        for (idx, spec) in chain.iter_mut().enumerate() {
            let max_tokens = production_budget::stage_limit(&policy, step, spec, max_tokens);
            if idx > 0 { self.push_log(step, "warn", &format!("上一候选失败，自动降级切换至：{}", spec.display_label)); }
            match self.chat_one(spec, slot, step, &json_sys, user_prompt, true, 3, max_tokens).await {
                Ok(raw) if policy.labels_only(&raw) => {
                    return Err(AppError::llm("导演仅返回字段名或空表，缺少实际分镜，未自动换模"));
                }
                Ok(raw) => match policy.payload(&raw) {
                    Ok(mut val) => match policy.validate(&mut val, &raw) {
                        Ok(()) => return Ok((val, draft::Route::Api(Box::new(spec.clone())), max_tokens)),
                        Err(reason) => {
                            let msg = format!("{}: {reason}", spec.model);
                            self.push_log(step, "error", &msg);
                            errors.push(msg);
                        }
                    },
                    Err(e) => {
                        let tail: String = raw.chars().rev().take(80).collect::<String>().chars().rev().collect();
                        let msg = format!("{}: {}（共 {} 字，末尾片段: …{}）", spec.model, e.message, raw.chars().count(), tail.replace('\n', " "));
                        self.push_log(step, "error", &msg);
                        errors.push(msg);
                    }
                },
                Err((e, billed)) => {
                    errors.push(e);
                    if should_halt_fallback(billed) {
                        self.push_log(step, "error", "上次请求可能已计费，已阻断自动切换备用模型以防重复扣费");
                        break;
                    }
                }
            }
        }
        Err(AppError::llm(format!("槽位 [{slot}] JSON 调用失败: {}", errors.join(" | "))))
    }

    /// 单次严格 JSON 请求：仅调用主槽位首端点且只尝试 1 次，绝不自动重试或降级换模（用于短片正式付费转写）。
    pub(crate) async fn json_single_attempt(
        &self, slot: &str, step: &str, system_prompt: &str, user_prompt: &str, max_tokens: Option<u32>, policy: JsonPolicy,
    ) -> AppResult<Value> {
        let json_sys = format!("{system_prompt}\n\n【JSON 语法硬约束】：顶层必须返回单个完整 JSON Object `{{...}}`，严禁在字符串值内出现未转义英文直双引号 `\"`！");
        if let Some((_choice, raw)) = self.account_text(slot, step, &json_sys, user_prompt).await? {
            return account::parse_object(&raw, &policy);
        }
        let mut chain = resolve_slot_chain(&self.workspace_root, slot)?;
        let spec = chain.first_mut().ok_or_else(|| AppError::llm(format!("槽位 [{slot}] 未配置主模型")))?;
        let limit = production_budget::stage_limit(&policy, step, spec, max_tokens);
        self.push_log(step, "info", &format!("槽位 [{slot}] 单次正式转写（禁止自动重试与换模）：{}", spec.display_label));
        let raw = self.chat_one(spec, slot, step, &json_sys, user_prompt, true, 1, limit)
            .await.map_err(|(e, _)| AppError::llm(format!("槽位 [{slot}] 单次转写失败（未自动重试或换模）: {e}")))?;
        let mut val = policy.payload(&raw)?;
        policy.validate(&mut val, &raw).map_err(|r| AppError::llm(format!("{}: {r}", spec.model)))?;
        Ok(val)
    }

    /// 调用零输出 Token 的 Decision 门控端点（区分 Google `/decisions` 与 Qwen `/systemone`，失败显式标 `degraded: true`）。
    pub async fn decide(&self, step: &str, context_text: &str, questions: &Value) -> Value {
        if self.accounts.as_ref().is_some_and(|a| !matches!(a.selected(), Ok(None))) {
            return json!({"degraded": true, "provider": "none", "model": "degraded", "answers": {}});
        }
        let Ok(chain) = resolve_slot_chain(&self.workspace_root, "decision") else {
            return json!({"degraded": true, "provider": "none", "model": "degraded", "answers": {}});
        };
        let mut errors = Vec::new();
        for spec in &chain {
            if spec.provider == "openai" { continue; }
            let Ok(client) = build_routed_http_client(&self.workspace_root, &spec.base_url, spec.timeout_sec, None) else { continue };
            let t0 = Instant::now();
            let req = if spec.provider == "google" {
                let root = spec.base_url.trim_end_matches('/').strip_suffix("/openai").unwrap_or(spec.base_url.trim_end_matches('/'));
                client.post(format!("{root}/decisions")).header("x-goog-api-key", &spec.api_key).json(&json!({"model": spec.model, "input": context_text, "questions": questions}))
            } else if spec.provider == "qwen" {
                client.post(format!("{}/systemone", spec.base_url.trim_end_matches('/'))).bearer_auth(&spec.api_key).json(&json!({"model": spec.model, "state": context_text, "questions": questions}))
            } else { continue };
            match req.send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(val) = resp.json::<Value>().await {
                        if val.get("answers").and_then(Value::as_object).is_some() {
                            let elapsed = (t0.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
                            self.log_telemetry(&json!({"step": step, "slot": "decision", "provider": spec.provider, "model": spec.model, "elapsed_sec": elapsed}));
                            self.push_log(step, "success", &format!("✓ Decision 盲审通过（{} · {elapsed}s）", spec.model));
                            return json!({"degraded": false, "provider": spec.provider, "model": spec.model, "answers": val["answers"], "usage": val.get("usage").cloned().unwrap_or_else(|| json!({}))});
                        }
                    }
                    errors.push(format!("{}: 缺少 answers 字段", spec.model));
                }
                Ok(resp) => errors.push(format!("HTTP {} ({})", resp.status().as_u16(), spec.model)),
                Err(e) => errors.push(format!("{} 网络异常: {e}", spec.model)),
            }
        }
        self.push_log(step, "warn", &format!("Decision 门控降级：{}", errors.join(" | ")));
        json!({"degraded": true, "provider": "none", "model": "degraded", "answers": {}, "errors": errors})
    }
}
