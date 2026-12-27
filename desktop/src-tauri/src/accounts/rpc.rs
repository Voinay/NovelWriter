//! 有界 JSON Lines 协议。拒绝宿主请求、工具事件及无关回复，不向前端回显原始错误。

use super::process::Running;
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};
use std::{collections::VecDeque, path::PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

const FRAME: usize = 2 * 1024 * 1024;
pub(super) const OUTPUT: usize = 1024 * 1024;

pub(super) fn invalid() -> AppError {
    AppError::llm("账号程序返回了无效或不匹配的响应，请更新程序并刷新模型。")
}

pub(super) fn denied() -> AppError {
    AppError::llm("已阻止工具或权限请求。账号写作只允许生成文本。")
}

pub(super) fn signed_out() -> AppError {
    AppError::creds("账号未登录或授权已失效，请在模型中心重新授权。")
}

pub(super) fn classify(error: &Value) -> AppError {
    let msg = error.to_string().to_ascii_lowercase();
    if error["code"] == -32000
        || [
            "unauthenticated",
            "authentication required",
            "unauthorized",
            "token_expired",
            "401",
            "login required",
            "not authenticated",
        ]
        .iter()
        .any(|s| msg.contains(s))
    {
        return signed_out();
    }
    if [
        "quota",
        "usage limit",
        "usagelimit",
        "rate_limit",
        "ratelimit",
        "rate limit",
        "resource_exhausted",
        "429",
    ]
    .iter()
    .any(|s| msg.contains(s))
    {
        return AppError::llm("账号额度不足或请求过于频繁，请检查套餐或稍后重试。");
    }
    if msg.contains("model") {
        return super::model_error();
    }
    AppError::llm("账号程序未能处理请求，请检查网络或重新授权。")
}

fn closed() -> AppError {
    AppError::io("账号程序已退出，请检查版本和登录状态。")
}

pub(super) struct Rpc {
    pub cwd: PathBuf,
    pub open_url: fn(&str) -> AppResult<()>,
    out: BufReader<Box<dyn AsyncRead + Unpin + Send>>,
    input: Box<dyn AsyncWrite + Unpin + Send>,
    _running: Option<Running>,
    id: u64,
    total: usize,
    events: VecDeque<Value>,
}

impl Rpc {
    pub fn new(
        cwd: PathBuf,
        out: impl AsyncRead + Unpin + Send + 'static,
        input: impl AsyncWrite + Unpin + Send + 'static,
        guard: Option<Running>,
        open_url: fn(&str) -> AppResult<()>,
    ) -> Self {
        Self {
            cwd,
            open_url,
            out: BufReader::new(Box::new(out)),
            input: Box::new(input),
            _running: guard,
            id: 0,
            total: 0,
            events: VecDeque::new(),
        }
    }

    pub async fn send(&mut self, value: Value) -> AppResult<()> {
        let mut data = serde_json::to_vec(&value).map_err(|_| invalid())?;
        if data.len() >= FRAME {
            return Err(AppError::invalid("写作输入过长，请拆分稿件后重试。"));
        }
        data.push(b'\n');
        self.input.write_all(&data).await.map_err(|_| closed())?;
        self.input.flush().await.map_err(|_| closed())
    }

    async fn next(&mut self) -> AppResult<Value> {
        let mut bytes = Vec::new();
        let size =
            (&mut self.out).take(FRAME as u64).read_until(b'\n', &mut bytes).await.map_err(|_| closed())?;
        if size == 0 {
            return Err(closed());
        }
        self.total += size;
        if bytes.last() != Some(&b'\n') || self.total > 16 * FRAME {
            return Err(invalid());
        }
        let msg: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !msg.is_object() {
            return Err(invalid());
        }
        if let Some(method) = msg["method"].as_str() {
            // Never acknowledge or execute a server-initiated request.
            if msg.get("id").is_some() {
                return Err(denied());
            }
            let p = &msg["params"];
            match method {
                "session/update"
                    if matches!(
                        p["update"]["sessionUpdate"].as_str(),
                        Some("tool_call" | "tool_call_update")
                    ) =>
                {
                    return Err(denied())
                }
                "item/started" | "item/completed" => check_item(&p["item"])?,
                "item/agentMessage/delta"
                | "item/reasoning/summaryTextDelta"
                | "item/reasoning/textDelta"
                | "item/reasoning/summaryPartAdded" => {}
                name if name.starts_with("item/") => return Err(denied()),
                "error" if p["willRetry"] != true => return Err(classify(&p["error"])),
                _ => {}
            }
        }
        Ok(msg)
    }

    pub async fn call(&mut self, method: &str, params: Value) -> AppResult<Value> {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params})).await?;
        loop {
            let msg = self.next().await?;
            if let Some(id) = msg.get("id") {
                if id.as_u64() != Some(self.id) {
                    return Err(invalid());
                }
                if let Some(err) = msg.get("error") {
                    return Err(classify(err));
                }
                return msg.get("result").cloned().ok_or_else(invalid);
            }
            match msg["method"].as_str() {
                Some("session/update" | "item/completed" | "turn/completed" | "account/login/completed") => {
                    if self.events.len() >= 8192 {
                        return Err(invalid());
                    }
                    self.events.push_back(msg);
                }
                Some(_) => {}
                None => return Err(invalid()),
            }
        }
    }

    pub async fn event(&mut self) -> AppResult<Value> {
        if let Some(msg) = self.events.pop_front() {
            return Ok(msg);
        }
        let msg = self.next().await?;
        if !msg["method"].is_string() {
            return Err(invalid());
        }
        Ok(msg)
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Value> + '_ {
        self.events.drain(..)
    }
}

pub(super) fn check_item(item: &Value) -> AppResult<()> {
    match item["type"].as_str() {
        Some("agentMessage" | "userMessage" | "reasoning" | "contextCompaction") => Ok(()),
        _ => Err(denied()),
    }
}
