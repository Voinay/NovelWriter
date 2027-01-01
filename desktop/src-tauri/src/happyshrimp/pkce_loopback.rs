//! HappyShrimp PKCE (S256) 参数生成、本机 `127.0.0.1:<port>/callback` 回环监听与系统浏览器拉起。
//!
//! 协议不变量（对齐官方 CLI 0.1.0）：
//! 1. 仅监听 `127.0.0.1` 的随机可用端口（1024–65535），`redirect_uri` 严格为 `http://127.0.0.1:<port>/callback`；
//! 2. `code_verifier` 为 32 随机字节的 base64url（43 位），`code_challenge = base64url(SHA-256(code_verifier))`；
//! 3. 严格校验单值 `state`、43 位 base64url `code`，仅接受一次成功回调；支持超时（默认 180 秒）与主动取消；
//! 4. 仅通过系统默认浏览器打开官网授权页，禁止内嵌 WebView / iframe。

use base64::Engine;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::{timeout, Duration};

use crate::happyshrimp::{hs_error, HappyShrimpErrorKind, SiteConfig};
use crate::response::{AppError, AppResult};

/// 默认浏览器登录等待超时时间（秒）。
pub const DEFAULT_LOGIN_TIMEOUT_SECS: u64 = 180;

/// 一组一次性 PKCE 与 CSRF State 参数。
#[derive(Debug, Clone)]
pub struct PkceParams {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

fn random_32_bytes() -> [u8; 32] {
    // 组合 3 个由 OS CSPRNG 生成的 UUID v4 再做 SHA-256，产出 256-bit 均匀分布随机字节。
    let mut hasher = Sha256::new();
    hasher.update(uuid::Uuid::new_v4().as_bytes());
    hasher.update(uuid::Uuid::new_v4().as_bytes());
    hasher.update(uuid::Uuid::new_v4().as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest[..32]);
    out
}

/// 生成 43 位 base64url `code_verifier`、对应 S256 `code_challenge` 与随机 `state`。
pub fn generate_pkce_params() -> PkceParams {
    let verifier_bytes = random_32_bytes();
    let code_verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge_digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(challenge_digest);
    let state = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_32_bytes());
    PkceParams {
        code_verifier,
        code_challenge,
        state,
    }
}

/// 严格按 RFC 3986 百分号编码查询参数值。
pub fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 3 / 2);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn url_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 拼接官网授权页链接（参数顺序与官方 CLI 0.1.0 保持一致）。
pub fn build_authorize_url(site: &SiteConfig, pkce: &PkceParams, redirect_uri: &str) -> String {
    format!(
        "{}?code_challenge={}&redirect_uri={}&state={}",
        site.web_login_url,
        url_encode(&pkce.code_challenge),
        url_encode(redirect_uri),
        url_encode(&pkce.state),
    )
}

/// 校验一次性授权码格式（43 位 base64url 字符）。
pub fn is_valid_auth_code(code: &str) -> bool {
    code.len() == 43
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// 单次回调请求处理结果。
#[derive(Debug)]
pub enum CallbackDecision {
    /// 已收到有效授权码，终止监听并返回 code。
    Accepted { http_response: String, code: String },
    /// 官网返回 error（如用户取消），终止监听并报错。
    Rejected { http_response: String, error: AppError },
    /// 无关路径、错误 state 或重复请求：返回错误响应，不终止有效监听。
    Ignored { http_response: String },
}

fn http_text(status: u16, reason: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn http_html(status: u16, reason: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// 评估单条到达本机回环端口的 HTTP 请求，确保 state 严格匹配且仅消费一次授权码。
pub fn evaluate_callback_request(
    raw_request: &str,
    expected_state: &str,
    consumed: &AtomicBool,
) -> CallbackDecision {
    let first_line = raw_request.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    if !method.eq_ignore_ascii_case("GET") {
        return CallbackDecision::Ignored {
            http_response: http_text(405, "Method Not Allowed", "Only GET is allowed."),
        };
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path != "/callback" {
        return CallbackDecision::Ignored {
            http_response: http_text(404, "Not Found", "The callback path was not found."),
        };
    }

    if consumed.load(Ordering::SeqCst) {
        return CallbackDecision::Ignored {
            http_response: http_text(409, "Conflict", "Authorization callback already consumed."),
        };
    }

    let mut states = Vec::new();
    let mut codes = Vec::new();
    let mut has_error = false;
    for pair in query.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = url_decode(k);
        let val = url_decode(v);
        match key.as_str() {
            "state" => states.push(val),
            "code" => codes.push(val),
            "error" => has_error = true,
            _ => {}
        }
    }

    if states.len() != 1 || states[0] != expected_state {
        return CallbackDecision::Ignored {
            http_response: http_text(403, "Forbidden", "Invalid login state."),
        };
    }

    if has_error {
        if consumed.swap(true, Ordering::SeqCst) {
            return CallbackDecision::Ignored {
                http_response: http_text(409, "Conflict", "Authorization callback already consumed."),
            };
        }
        return CallbackDecision::Rejected {
            http_response: http_html(
                400,
                "Bad Request",
                "<!doctype html><meta charset=\"utf-8\"><title>HappyShrimp 登录已取消</title><p>授权已取消，你可以关闭此窗口并返回 NovelWriter Studio。</p>",
            ),
            error: hs_error(
                HappyShrimpErrorKind::AuthCodeRejected,
                "你在官网取消了授权或授权被拒绝，请重试登录。",
            ),
        };
    }

    if codes.len() != 1 || !is_valid_auth_code(&codes[0]) {
        return CallbackDecision::Ignored {
            http_response: http_text(400, "Bad Request", "The authorization code is missing."),
        };
    }

    if consumed.swap(true, Ordering::SeqCst) {
        return CallbackDecision::Ignored {
            http_response: http_text(409, "Conflict", "Authorization callback already consumed."),
        };
    }

    CallbackDecision::Accepted {
        http_response: http_html(
            200,
            "OK",
            "<!doctype html><meta charset=\"utf-8\"><title>HappyShrimp 授权成功</title><body style=\"font-family:system-ui,sans-serif;max-width:460px;margin:64px auto;text-align:center\"><h2>授权成功</h2><p>已将授权码返回给 NovelWriter Studio，你现在可以关闭此浏览器标签页。</p></body>",
        ),
        code: codes.remove(0),
    }
}

/// 已绑定本机回环随机端口的授权回调服务器。
pub struct LoopbackAuthServer {
    listener: TcpListener,
    pub redirect_uri: String,
    expected_state: String,
    consumed: Arc<AtomicBool>,
}

impl LoopbackAuthServer {
    /// 绑定 `127.0.0.1` 随机可用端口（1024–65535），生成精确 `/callback` 回调地址。
    pub async fn bind(expected_state: String) -> AppResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| AppError::io(format!("无法启动本机登录回环监听 (127.0.0.1): {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| AppError::io(format!("无法读取回环端口: {e}")))?
            .port();
        if port < 1024 {
            return Err(AppError::io("分配到的本机端口不在允许范围 (1024–65535)"));
        }
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
            expected_state,
            consumed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 阻塞等待单次有效回调，支持超时与主动取消。
    pub async fn wait_for_code(
        self,
        timeout_duration: Duration,
        mut cancel_rx: watch::Receiver<bool>,
    ) -> AppResult<String> {
        let run = async {
            loop {
                tokio::select! {
                    changed = cancel_rx.changed() => {
                        if changed.is_err() || *cancel_rx.borrow() {
                            return Err(hs_error(
                                HappyShrimpErrorKind::LoginCancelled,
                                "已取消 HappyShrimp 登录授权。",
                            ));
                        }
                    }
                    accepted = self.listener.accept() => {
                        let (mut stream, _) = accepted.map_err(|e| AppError::io(format!("接收登录回调失败: {e}")))?;
                        let mut buf = vec![0u8; 8192];
                        let n = timeout(Duration::from_secs(5), stream.read(&mut buf))
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        match evaluate_callback_request(&req, &self.expected_state, &self.consumed) {
                            CallbackDecision::Accepted { http_response, code } => {
                                let _ = stream.write_all(http_response.as_bytes()).await;
                                let _ = stream.shutdown().await;
                                return Ok(code);
                            }
                            CallbackDecision::Rejected { http_response, error } => {
                                let _ = stream.write_all(http_response.as_bytes()).await;
                                let _ = stream.shutdown().await;
                                return Err(error);
                            }
                            CallbackDecision::Ignored { http_response } => {
                                let _ = stream.write_all(http_response.as_bytes()).await;
                                let _ = stream.shutdown().await;
                            }
                        }
                    }
                }
            }
        };

        match timeout(timeout_duration, run).await {
            Ok(result) => result,
            Err(_) => Err(hs_error(
                HappyShrimpErrorKind::LoginTimeout,
                "登录等待超时（180 秒），请在系统浏览器中完成登录后重试。",
            )),
        }
    }
}

/// 使用操作系统默认浏览器打开经严格前缀校验的 HTTPS 官网授权链接。
pub fn open_system_browser(url: &str) -> AppResult<()> {
    if !url.starts_with("https://www.happyshrimp.cn/") && !url.starts_with("https://www.happyshrimp.ai/") {
        return Err(AppError::invalid("拒绝打开非 HappyShrimp 官网授权地址"));
    }
    #[cfg(windows)]
    let opened = {
        use std::ptr::null;
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let target: Vec<u16> = url.encode_utf16().chain([0]).collect();
        // SAFETY: target is NUL-terminated UTF-16 URL string passed to default browser verb.
        unsafe {
            ShellExecuteW(std::ptr::null_mut(), null(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32
        }
    };
    #[cfg(unix)]
    let opened = std::process::Command::new(if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    })
    .arg(url)
    .stderr(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .spawn()
    .map(|mut child| {
        std::thread::spawn(move || {
            let _ = child.wait();
        })
    })
    .is_ok();
    if opened {
        Ok(())
    } else {
        Err(AppError::io("无法自动打开系统默认浏览器，请复制授权链接后手动在浏览器中打开。"))
    }
}
