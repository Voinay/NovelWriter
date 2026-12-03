//! 多槽位异步大模型与 Decision 客户端 —— 含重试降级、遥测记账与实时进度广播。
//!
//! 关键边界：
//! 1. 日志文件仅记录槽位、模型名、耗时与步骤名，严禁写入 API Key 或完整本地路径；
//! 2. JSON 解析委托给 `novel::json_parser`；
//! 3. 遇到不支持 `response_format` 或 `enable_thinking` 的 400 响应自动剥离参数重试。

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use crate::novel::json_parser::{extract_json_payload, strip_thinking};
use crate::response::{AppError, AppResult};
use crate::security::config::{resolve_slot_chain, EndpointSpec};

/// 推送给前端顶部进度条的实时事件载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioProgressEvent {
    pub project: String,
    pub stage: String,
    pub message: String,
    pub percent: u8,
}

/// 向主窗口广播当前生成阶段进度。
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

/// 绑定当前工作区与脱敏遥测目录的大模型客户端。
pub struct LLMClient {
    pub workspace_root: PathBuf,
    pub log_dir: Option<PathBuf>,
}

impl LLMClient {
    pub fn new(workspace_root: &Path, log_dir: Option<PathBuf>) -> Self {
        if let Some(ref d) = log_dir {
            let _ = fs::create_dir_all(d);
        }
        Self {
            workspace_root: workspace_root.to_path_buf(),
            log_dir,
        }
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
        let url = format!("{}/chat/completions", spec.base_url);
        let mut payload = Map::new();
        payload.insert("model".into(), Value::String(spec.model.clone()));
        payload.insert(
            "messages".into(),
            json!([
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt}
            ]),
        );
        payload.insert("temperature".into(), json!(spec.temperature));
        if let Some(mt) = max_tokens {
            if spec.provider == "openai" {
                payload.insert("max_completion_tokens".into(), json!(mt.max(16384)));
            } else {
                payload.insert("max_tokens".into(), json!(mt));
            }
        }
        if expect_json && spec.provider != "qwen" {
            payload.insert("response_format".into(), json!({"type": "json_object"}));
        }
        for (k, v) in &spec.extra_body {
            payload.insert(k.clone(), v.clone());
        }
        if matches!(slot.to_ascii_lowercase().as_str(), "prose" | "fast" | "reasoning")
            && spec.provider == "qwen"
            && !payload.contains_key("enable_thinking")
        {
            payload.insert("enable_thinking".into(), Value::Bool(false));
        }

        let client = build_http_client(spec.timeout_sec)?;

        let mut last_err = String::new();
        for attempt in 1..=3 {
            let t0 = Instant::now();
            match client
                .post(&url)
                .bearer_auth(&spec.api_key)
                .json(&Value::Object(payload.clone()))
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body_txt = resp.text().await.unwrap_or_default();
                    if status.as_u16() == 400 {
                        let mut changed = false;
                        if payload.contains_key("response_format")
                            && (body_txt.contains("response_format") || body_txt.contains("json_object"))
                        {
                            payload.remove("response_format");
                            changed = true;
                        }
                        if payload.contains_key("enable_thinking") && body_txt.contains("enable_thinking") {
                            payload.remove("enable_thinking");
                            changed = true;
                        }
                        if payload.contains_key("temperature") && body_txt.contains("temperature") {
                            payload.remove("temperature");
                            changed = true;
                        }
                        if let Some(mt) = payload.get("max_tokens").cloned() {
                            if body_txt.contains("max_completion_tokens") {
                                payload.remove("max_tokens");
                                payload.insert("max_completion_tokens".into(), mt);
                                changed = true;
                            }
                        }
                        if changed {
                            continue;
                        }
                    }
                    if !status.is_success() {
                        last_err = format!("HTTP {} ({})", status.as_u16(), spec.model);
                        if matches!(status.as_u16(), 401 | 403 | 404 | 429) {
                            break;
                        }
                    } else if let Ok(data) = serde_json::from_str::<Value>(&body_txt) {
                        let content = data
                            .pointer("/choices/0/message/content")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let stripped = strip_thinking(content);
                        if !stripped.is_empty() {
                            self.log_telemetry(&json!({
                                "step": step,
                                "slot": slot,
                                "provider": spec.provider,
                                "model": spec.model,
                                "elapsed_sec": (t0.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                                "attempt": attempt
                            }));
                            return Ok(stripped);
                        }
                        last_err = format!("{} 返回内容为空", spec.model);
                    } else {
                        last_err = format!("{} 响应非合法 JSON", spec.model);
                    }
                }
                Err(e) => last_err = format!("网络异常 ({}): {e}", spec.model),
            }
            tokio::time::sleep(Duration::from_millis(800 * attempt)).await;
        }
        Err(last_err)
    }

    /// 调用文本生成槽位（按主备模型链自动降级）。
    pub async fn call_text(
        &self,
        slot: &str,
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: Option<u32>,
    ) -> AppResult<String> {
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
        let mut errors = Vec::new();
        for spec in &chain {
            match self.chat_one(spec, slot, step, system_prompt, user_prompt, false, max_tokens).await {
                Ok(txt) => return Ok(txt),
                Err(e) => errors.push(e),
            }
        }
        Err(AppError::llm(format!("槽位 [{slot}] 调用失败: {}", errors.join(" | "))))
    }

    /// 调用结构化 JSON 生成槽位（含内嵌引号防截断约束与残片自动降级）。
    pub async fn call_json(
        &self,
        slot: &str,
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        max_tokens: Option<u32>,
    ) -> AppResult<Value> {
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
        let json_sys = format!(
            "{system_prompt}\n\n【JSON 语法硬约束】：顶层必须返回单个完整 JSON Object `{{...}}`（严禁只返回数组 `[...]` 或残缺片段）；JSON 字符串值内部引用台词、地名、法器名时一律使用『』或中文弯引号“”，严禁在字符串值内部出现未转义的英文直双引号 `\"`！"
        );
        let mut errors = Vec::new();
        for spec in &chain {
            match self.chat_one(spec, slot, step, &json_sys, user_prompt, true, max_tokens).await {
                Ok(raw) => match extract_json_payload(&raw) {
                    Ok(val) if val.as_object().is_some_and(|m| m.len() >= 2 || m.values().any(Value::is_array)) => return Ok(val),
                    Ok(_) => errors.push(format!("{}: 返回了非完整顶层 Object 残片", spec.model)),
                    Err(e) => errors.push(format!("{}: {}", spec.model, e.message)),
                },
                Err(e) => errors.push(e),
            }
        }
        Err(AppError::llm(format!("槽位 [{slot}] JSON 调用失败: {}", errors.join(" | "))))
    }

    /// 调用零输出 Token 的 Decision 门控端点（区分 Google `/decisions` 与 Qwen `/systemone`，失败显式标 `degraded: true`）。
    pub async fn decide(&self, step: &str, context_text: &str, questions: &Value) -> Value {
        let Ok(chain) = resolve_slot_chain(&self.workspace_root, "decision") else {
            return json!({"degraded": true, "provider": "none", "model": "degraded", "answers": {}});
        };
        let mut errors = Vec::new();
        for spec in &chain {
            if spec.provider == "openai" {
                continue;
            }
            let Ok(client) = build_http_client(spec.timeout_sec) else {
                continue;
            };
            let t0 = Instant::now();
            let req = if spec.provider == "google" {
                let root = spec
                    .base_url
                    .trim_end_matches('/')
                    .strip_suffix("/openai")
                    .unwrap_or(spec.base_url.trim_end_matches('/'));
                client
                    .post(format!("{root}/decisions"))
                    .header("x-goog-api-key", &spec.api_key)
                    .json(&json!({"model": spec.model, "input": context_text, "questions": questions}))
            } else if spec.provider == "qwen" {
                client
                    .post(format!("{}/systemone", spec.base_url.trim_end_matches('/')))
                    .bearer_auth(&spec.api_key)
                    .json(&json!({"model": spec.model, "state": context_text, "questions": questions}))
            } else {
                continue;
            };
            match req.send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(val) = resp.json::<Value>().await {
                        if val.get("answers").and_then(Value::as_object).is_some() {
                            self.log_telemetry(&json!({
                                "step": step,
                                "slot": "decision",
                                "provider": spec.provider,
                                "model": spec.model,
                                "elapsed_sec": (t0.elapsed().as_secs_f64() * 1000.0).round() / 1000.0
                            }));
                            return json!({
                                "degraded": false,
                                "provider": spec.provider,
                                "model": spec.model,
                                "answers": val["answers"],
                                "usage": val.get("usage").cloned().unwrap_or_else(|| json!({}))
                            });
                        }
                    }
                    errors.push(format!("{}: 缺少 answers 字段", spec.model));
                }
                Ok(resp) => errors.push(format!("HTTP {} ({})", resp.status().as_u16(), spec.model)),
                Err(e) => errors.push(format!("{} 网络异常: {e}", spec.model)),
            }
        }
        json!({"degraded": true, "provider": "none", "model": "degraded", "answers": {}, "errors": errors})
    }
}
