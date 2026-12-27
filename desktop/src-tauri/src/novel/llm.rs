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
use crate::novel::llm_log::emit_runtime_log;
use crate::novel::llm_protocols::send_protocol_request;
use crate::novel::llm_stream::StreamCounters;
use crate::response::{AppError, AppResult};
use crate::security::config::{resolve_slot_chain, EndpointSpec};
use crate::security::role_config::build_routed_http_client;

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
        max_tokens: Option<u32>,
    ) -> Result<String, String> {
        let client = build_routed_http_client(&self.workspace_root, &spec.base_url, spec.timeout_sec, None)
            .map_err(|e| e.message)?;

        let mut last_err = String::new();
        for attempt in 1..=3 {
            let t0 = Instant::now();
            let counters = Arc::new(StreamCounters::default());
            self.push_log(
                step,
                "info",
                &format!(
                    "尝试 #{attempt}/3 → {} [{} · 思考:{} · 空闲超时:{}s]",
                    spec.display_label, spec.protocol, spec.thinking, spec.timeout_sec
                ),
            );
            let hb_task = self.progress_ctx.clone().map(|(h, proj, stg, pct)| {
                let lbl = spec.display_label.clone();
                let think = spec.thinking.clone();
                let cnt = Arc::clone(&counters);
                emit_progress(Some(&h), &proj, &stg, &format!("正在调用 {lbl}（思考:{think} · 第 {attempt} 次）..."), pct);
                tokio::spawn(async move {
                    let mut sec = 0u64;
                    loop {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        sec += 2;
                        let out_c = cnt.content_chars.load(Ordering::Relaxed);
                        let rsn_c = cnt.reasoning_chars.load(Ordering::Relaxed);
                        let msg = if out_c > 0 {
                            format!("{lbl} 正在流式输出（已收 {out_c} 字 · 第 {attempt} 次 · {sec}s）...")
                        } else if rsn_c > 0 {
                            format!("{lbl} 思考中（已思考 {rsn_c} 字 · 第 {attempt} 次 · {sec}s）...")
                        } else {
                            format!("正在等待 {lbl} 首字响应（第 {attempt} 次 · 已耗时 {sec}s）...")
                        };
                        emit_progress(Some(&h), &proj, &stg, &msg, pct);
                    }
                })
            });

            let res = send_protocol_request(
                &client,
                spec,
                system_prompt,
                user_prompt,
                expect_json,
                max_tokens,
                Some(&counters),
            )
            .await;
            if let Some(t) = hb_task { t.abort(); }
            let elapsed = (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0;

            match res {
                Ok(reply) => {
                    let out_chars = reply.text.chars().count();
                    self.log_telemetry(&json!({
                        "step": step,
                        "slot": slot,
                        "protocol": spec.protocol,
                        "provider": spec.provider,
                        "model": spec.model,
                        "thinking": spec.thinking,
                        "elapsed_sec": elapsed,
                        "attempt": attempt,
                        "streamed": reply.streamed,
                        "output_chars": out_chars,
                        "reasoning_chars": reply.reasoning_chars,
                        "finish_reason": reply.finish_reason,
                    }));
                    self.push_log(
                        step,
                        "success",
                        &format!(
                            "✓ {} 完成（耗时 {elapsed}s · 输出 {out_chars} 字{}{}{}）",
                            spec.display_label,
                            if reply.reasoning_chars > 0 { format!(" · 思考 {} 字", reply.reasoning_chars) } else { String::new() },
                            if reply.streamed { " · 流式" } else { "" },
                            reply.finish_reason.as_deref().map(|r| format!(" · finish={r}")).unwrap_or_default(),
                        ),
                    );
                    if matches!(reply.finish_reason.as_deref(), Some("length" | "max_tokens" | "MAX_TOKENS")) {
                        self.push_log(
                            step,
                            "warn",
                            &format!("⚠️ {} 触发 max_tokens 上限截断（输出 {out_chars} 字），建议在「模型中心」调大该模型 Max Tokens", spec.display_label),
                        );
                    }
                    return Ok(reply.text);
                }
                Err(e) => {
                    last_err = e.clone();
                    let stop_retry = e.contains("HTTP 400") || e.contains("HTTP 401") || e.contains("HTTP 403") || e.contains("HTTP 404") || e.contains("HTTP 429");
                    self.push_log(
                        step,
                        if stop_retry || attempt == 3 { "error" } else { "warn" },
                        &format!("✗ {} 第 {attempt} 次失败（{elapsed}s）：{e}", spec.display_label),
                    );
                    if let Some((ref h, ref proj, ref stg, pct)) = self.progress_ctx {
                        let brief: String = e.chars().take(72).collect();
                        emit_progress(Some(h), proj, stg, &format!("{} 第 {attempt} 次失败({brief})，准备重试...", spec.display_label), pct);
                    }
                    if stop_retry {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(800 * attempt)).await;
        }
        Err(last_err)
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
        if let Some(text) = self.account_text(slot, step, system_prompt, user_prompt).await? {
            return Ok(text);
        }
        let chain = self.build_fallback_chain(slot)?;
        let chain_desc = chain.iter().map(|s| s.display_label.as_str()).collect::<Vec<_>>().join(" → ");
        let in_chars = system_prompt.chars().count() + user_prompt.chars().count();
        self.push_log(step, "info", &format!("槽位 [{slot}] 启动文本生成 | 输入 {in_chars} 字 | 候选链：{chain_desc}"));
        let mut errors = Vec::new();
        for (idx, spec) in chain.iter().enumerate() {
            if idx > 0 {
                self.push_log(step, "warn", &format!("主候选失败，自动降级切换至备用模型：{}", spec.display_label));
            }
            match self.chat_one(spec, slot, step, system_prompt, user_prompt, false, max_tokens).await {
                Ok(txt) => return Ok(txt),
                Err(e) => errors.push(e),
            }
        }
        Err(AppError::llm(format!("槽位 [{slot}] 调用失败: {}", errors.join(" | "))))
    }

    /// 调用结构化 JSON 生成槽位（含内嵌引号防截断约束、截断诊断与残片自动降级）。
    pub async fn call_json(&self, slot: &str, step: &str, system_prompt: &str, user_prompt: &str, max_tokens: Option<u32>) -> AppResult<Value> {
        let json_sys = format!(
            "{system_prompt}\n\n【JSON 语法硬约束】：顶层必须返回单个完整 JSON Object `{{...}}`（严禁只返回数组 `[...]` 或残缺片段）；JSON 字符串值内部引用台词、地名、法器名时一律使用『』或中文弯引号“”，严禁在字符串值内部出现未转义的英文直双引号 `\"`！"
        );
        if let Some(raw) = self.account_text(slot, step, &json_sys, user_prompt).await? {
            return account::parse_object(&raw);
        }
        let chain = self.build_fallback_chain(slot)?;
        let chain_desc = chain.iter().map(|s| s.display_label.as_str()).collect::<Vec<_>>().join(" → ");
        let in_chars = json_sys.chars().count() + user_prompt.chars().count();
        self.push_log(step, "info", &format!("槽位 [{slot}] 启动 JSON 编译 | 输入 {in_chars} 字 | 候选链：{chain_desc}"));
        let mut errors = Vec::new();
        for (idx, spec) in chain.iter().enumerate() {
            if idx > 0 {
                self.push_log(step, "warn", &format!("上一候选失败，自动降级切换至：{}", spec.display_label));
            }
            match self.chat_one(spec, slot, step, &json_sys, user_prompt, true, max_tokens).await {
                Ok(raw) => match extract_json_payload(&raw) {
                    Ok(val) if val.as_object().is_some_and(|m| m.len() >= 2 || m.values().any(Value::is_array)) => return Ok(val),
                    Ok(_) => {
                        let msg = format!("{}: 返回了非完整顶层 Object 残片（共 {} 字）", spec.model, raw.chars().count());
                        self.push_log(step, "error", &msg);
                        errors.push(msg);
                    }
                    Err(e) => {
                        let tail: String = raw.chars().rev().take(80).collect::<String>().chars().rev().collect();
                        let msg = format!("{}: {}（共 {} 字，末尾片段: …{}）", spec.model, e.message, raw.chars().count(), tail.replace('\n', " "));
                        self.push_log(step, "error", &msg);
                        errors.push(msg);
                    }
                },
                Err(e) => errors.push(e),
            }
        }
        Err(AppError::llm(format!("槽位 [{slot}] JSON 调用失败: {}", errors.join(" | "))))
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
