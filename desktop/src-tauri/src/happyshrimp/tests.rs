//! HappyShrimp 认证协议单元测试：PKCE、回环回调（成功/取消/超时/state 不匹配/重复回调）与安全存储脱敏。

use base64::Engine;
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicBool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::Duration;

use crate::happyshrimp::pkce_loopback::{
    build_authorize_url, evaluate_callback_request, generate_pkce_params, is_valid_auth_code,
    CallbackDecision, LoopbackAuthServer,
};
use crate::happyshrimp::secret_store::{MemorySecretStore, RegionCredential, SecretStore};
use crate::happyshrimp::{normalize_model_version, HappyShrimpRegion};

const VALID_CODE_43: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklm0123";

async fn send_http_get(port: u16, target: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp).await;
    resp
}

fn parse_port(redirect_uri: &str) -> u16 {
    redirect_uri
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .strip_suffix("/callback")
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn pkce_params_and_authorize_url_match_spec() {
    let pkce = generate_pkce_params();
    assert_eq!(pkce.code_verifier.len(), 43);
    assert_eq!(pkce.code_challenge.len(), 43);
    assert!(is_valid_auth_code(&pkce.code_verifier));
    assert!(pkce.state.len() <= 1024 && !pkce.state.chars().any(char::is_control));

    let expected_challenge =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.code_verifier.as_bytes()));
    assert_eq!(pkce.code_challenge, expected_challenge);

    let cn_url = build_authorize_url(
        &HappyShrimpRegion::Cn.site(),
        &pkce,
        "http://127.0.0.1:45678/callback",
    );
    assert!(cn_url.starts_with("https://www.happyshrimp.cn/cli/auth?code_challenge="));
    assert!(cn_url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A45678%2Fcallback"));
    assert!(cn_url.contains(&format!("&state={}", pkce.state)));

    let global_url = build_authorize_url(
        &HappyShrimpRegion::Global.site(),
        &pkce,
        "http://127.0.0.1:45678/callback",
    );
    assert!(global_url.starts_with("https://www.happyshrimp.ai/cli/auth?"));
}

#[test]
fn model_version_normalization_and_secret_debug_redaction() {
    assert_eq!(normalize_model_version("happyshrimp-2.0").as_deref(), Some("happyshrimp-2.0"));
    assert_eq!(normalize_model_version("V2.0").as_deref(), Some("happyshrimp-2.0"));
    assert_eq!(normalize_model_version("HappyShrimp V1.1").as_deref(), Some("happyshrimp-1.1"));
    assert_eq!(normalize_model_version("bad-model"), None);

    let cred = RegionCredential {
        app_id: "shrimp_cn".into(),
        access_token: "secret-access-xyz".into(),
        refresh_token: "secret-refresh-abc".into(),
        access_expires_at_ms: 1000,
        refresh_expires_at_ms: 2000,
        user_id: "u1".into(),
        nickname: "tester".into(),
    };
    let dbg = format!("{cred:?}");
    assert!(!dbg.contains("secret-access-xyz"));
    assert!(!dbg.contains("secret-refresh-abc"));
    assert!(dbg.contains("<redacted>"));

    let store = MemorySecretStore::new();
    let d1 = store.device_id().unwrap();
    let d2 = store.device_id().unwrap();
    assert_eq!(d1, d2);
    store.write_region(HappyShrimpRegion::Cn, cred).unwrap();
    assert!(store.read_region(HappyShrimpRegion::Cn).unwrap().is_some());
    store.clear_region(HappyShrimpRegion::Cn).unwrap();
    assert!(store.read_region(HappyShrimpRegion::Cn).unwrap().is_none());
}

#[test]
fn callback_evaluator_blocks_duplicate_code_and_invalid_state() {
    let consumed = AtomicBool::new(false);
    let wrong_state = format!("GET /callback?code={VALID_CODE_43}&state=wrong HTTP/1.1\r\n\r\n");
    match evaluate_callback_request(&wrong_state, "expected-state", &consumed) {
        CallbackDecision::Ignored { http_response } => assert!(http_response.starts_with("HTTP/1.1 403")),
        other => panic!("expected 403 Ignored, got {other:?}"),
    }

    let ok_req = format!("GET /callback?code={VALID_CODE_43}&state=expected-state HTTP/1.1\r\n\r\n");
    match evaluate_callback_request(&ok_req, "expected-state", &consumed) {
        CallbackDecision::Accepted { http_response, code } => {
            assert!(http_response.starts_with("HTTP/1.1 200"));
            assert_eq!(code, VALID_CODE_43);
        }
        other => panic!("expected 200 Accepted, got {other:?}"),
    }

    // 二次重放同一回调必须被拒绝（409 Conflict）
    match evaluate_callback_request(&ok_req, "expected-state", &consumed) {
        CallbackDecision::Ignored { http_response } => assert!(http_response.starts_with("HTTP/1.1 409")),
        other => panic!("expected 409 Ignored on replay, got {other:?}"),
    }
}

#[tokio::test]
async fn loopback_server_handles_state_mismatch_then_valid_callback() {
    let server = LoopbackAuthServer::bind("my-state-123".into()).await.unwrap();
    let port = parse_port(&server.redirect_uri);
    assert!(port >= 1024);
    let (_tx, rx) = watch::channel(false);

    let handle = tokio::spawn(async move {
        server.wait_for_code(Duration::from_secs(5), rx).await
    });

    // 1) 错误 state 收到 403，但不中断监听
    let bad = send_http_get(port, &format!("/callback?code={VALID_CODE_43}&state=bad")).await;
    assert!(bad.starts_with("HTTP/1.1 403"));

    // 2) 非法路径收到 404，不中断监听
    let not_found = send_http_get(port, "/other?state=my-state-123").await;
    assert!(not_found.starts_with("HTTP/1.1 404"));

    // 3) 正确回调返回 200 HTML 并解析出授权码
    let ok = send_http_get(port, &format!("/callback?code={VALID_CODE_43}&state=my-state-123")).await;
    assert!(ok.starts_with("HTTP/1.1 200"));
    assert!(ok.contains("授权成功"));

    let code = handle.await.unwrap().unwrap();
    assert_eq!(code, VALID_CODE_43);
}

#[tokio::test]
async fn loopback_server_handles_user_reject_cancel_and_timeout() {
    // 1) 官网返回 ?error=access_denied
    let s1 = LoopbackAuthServer::bind("st1".into()).await.unwrap();
    let p1 = parse_port(&s1.redirect_uri);
    let (_tx1, rx1) = watch::channel(false);
    let h1 = tokio::spawn(async move { s1.wait_for_code(Duration::from_secs(5), rx1).await });
    let resp = send_http_get(p1, "/callback?error=access_denied&state=st1").await;
    assert!(resp.starts_with("HTTP/1.1 400"));
    let err1 = h1.await.unwrap().unwrap_err();
    assert!(err1.message.contains("AUTH_CODE_REJECTED"));

    // 2) 用户点击客户端取消登录
    let s2 = LoopbackAuthServer::bind("st2".into()).await.unwrap();
    let (tx2, rx2) = watch::channel(false);
    let h2 = tokio::spawn(async move { s2.wait_for_code(Duration::from_secs(5), rx2).await });
    tokio::time::sleep(Duration::from_millis(30)).await;
    tx2.send(true).unwrap();
    let err2 = h2.await.unwrap().unwrap_err();
    assert!(err2.message.contains("LOGIN_CANCELLED"));

    // 3) 超时返回 LOGIN_TIMEOUT
    let s3 = LoopbackAuthServer::bind("st3".into()).await.unwrap();
    let (_tx3, rx3) = watch::channel(false);
    let err3 = s3.wait_for_code(Duration::from_millis(80), rx3).await.unwrap_err();
    assert!(err3.message.contains("LOGIN_TIMEOUT"));
}
