//! HappyShrimp Mock 网关端到端测试：令牌交换、40102 刷新重试、会员拦截、报价-生成-轮询-下载与退出。

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;

use crate::happyshrimp::api::{fetch_membership_limits, quote_generation, submit_generation};
use crate::happyshrimp::client::HappyShrimpClient;
use crate::happyshrimp::secret_store::{MemorySecretStore, SecretStore};
use crate::happyshrimp::tasks::{download_song_to_project, list_history, poll_generation};
use crate::happyshrimp::{HappyShrimpMusicInput, HappyShrimpRegion, SiteConfig};

#[derive(Default)]
struct MockState {
    tier: String,
    credits: f64,
    price: f64,
    profile_app_id: String,
    fail_once_with_40102: bool,
    fail_refresh_with_40101: bool,
    create_fails_unknown: bool,
    download_processing_once: bool,
    download_returns_http_url: bool,
    create_calls: usize,
    refresh_calls: usize,
    logout_calls: usize,
    last_create_body: Option<Value>,
}

async fn start_mock_gateway(state: Arc<Mutex<MockState>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let base_for_loop = base.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let st = Arc::clone(&state);
            let origin = base_for_loop.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]);
                let (head, body_str) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let mut lines = head.lines();
                let first = lines.next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let mut headers = HashMap::new();
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
                let body_val: Value = serde_json::from_str(body_str).unwrap_or(Value::Null);
                let (status, ct, payload) = handle_mock(&st, &origin, method, path, &headers, &body_val);
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\neagleeye-traceid: trace-mock-01\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&payload).await;
            });
        }
    });
    base
}

fn json_ok(data: Value) -> (u16, &'static str, Vec<u8>) {
    (200, "application/json", json!({ "success": true, "data": data }).to_string().into_bytes())
}

fn json_err(status: u16, code: &str, msg: &str) -> (u16, &'static str, Vec<u8>) {
    (status, "application/json", json!({ "success": false, "errorCode": code, "errorMessage": msg }).to_string().into_bytes())
}

fn handle_mock(
    state: &Arc<Mutex<MockState>>,
    origin: &str,
    method: &str,
    path: &str,
    headers: &HashMap<String, String>,
    body: &Value,
) -> (u16, &'static str, Vec<u8>) {
    let mut s = state.lock().unwrap();
    if path == "/cdn/song1.mp3" {
        return (200, "audio/mpeg", b"ID3\x03\x00\x00\x00\x00\x00\x00mock-mp3-data".to_vec());
    }
    match (method, path) {
        ("POST", "/api/v1/auth/cli/token") => {
            assert_eq!(headers.get("x-app-id").map(String::as_str), Some("shrimp_cn"));
            assert_eq!(body.get("appVersion").and_then(Value::as_str), Some("0.1.0"));
            json_ok(json!({
                "accessToken": "tok-1", "refreshToken": "ref-1",
                "accessExpiresIn": 3600, "refreshExpiresIn": 86400
            }))
        }
        ("POST", "/api/v1/auth/token/refresh") => {
            s.refresh_calls += 1;
            assert!(headers.get("authorization").is_none(), "refresh must not send Authorization");
            assert!(headers.get("x-refresh-token").is_some());
            if s.fail_refresh_with_40101 {
                return json_err(401, "40101", "refresh token invalid");
            }
            json_ok(json!({
                "accessToken": "tok-2", "refreshToken": "ref-2",
                "accessExpiresIn": 3600, "refreshExpiresIn": 86400
            }))
        }
        ("POST", "/api/v1/auth/logout") => {
            s.logout_calls += 1;
            json_ok(json!({ "ok": true }))
        }
        ("GET", "/api/v1/user/profile") => {
            json_ok(json!({ "id": 9007199254740999u64, "appId": s.profile_app_id, "nickname": "小虾测试员" }))
        }
        ("POST", "/api/v1/generation/membership-limits") => {
            if s.fail_once_with_40102 {
                s.fail_once_with_40102 = false;
                return json_err(401, "40102", "access token expired");
            }
            json_ok(json!({ "tier": s.tier, "maxConcurrentGenerations": 2 }))
        }
        ("POST", "/api/v1/credits/query") => json_ok(json!(s.credits)),
        ("POST", "/api/v1/generation/versions") => json_ok(json!({
            "versions": [{
                "versionId": "ver-20", "status": "ONLINE",
                "displayName": "HappyShrimp V2.0", "extra": { "modelVersion": "happyshrimp-2.0" }
            }]
        })),
        ("POST", "/api/v1/generation/price") => json_ok(json!({
            "price": s.price, "originalPrice": s.price, "unitPrice": s.price,
            "batchSize": body.get("batchSize").and_then(Value::as_u64).unwrap_or(1),
            "modelVersion": "happyshrimp-2.0", "generationMode": "T2M"
        })),
        ("POST", "/api/v1/cli/generation/create") => {
            s.create_calls += 1;
            s.last_create_body = Some(body.clone());
            if s.create_fails_unknown {
                return json_err(500, "GENERATION_SUBMIT_ERROR", "upstream timeout");
            }
            json_ok(json!({ "generationId": "gen-100", "songIds": ["song-1"], "status": "PENDING", "batchSize": 1 }))
        }
        ("POST", "/api/v1/cli/generation/batch-get") => json_ok(json!({
            "generations": [{
                "generationId": "gen-100", "status": "COMPLETED", "batchSize": 1, "allSettled": true,
                "songs": [{ "bizId": "song-1", "title": "雨夜吉他", "status": "COMPLETED", "durationMs": 45000 }]
            }]
        })),
        ("POST", "/api/v1/generation/list-mine") => json_ok(json!({
            "items": [{ "generationId": "gen-100", "status": "COMPLETED", "batchSize": 1, "title": "雨夜吉他", "songIds": ["song-1"] }],
            "nextCursor": null
        })),
        ("POST", "/api/v1/song/download") => {
            if s.download_processing_once {
                s.download_processing_once = false;
                return json_ok(json!({ "status": "PROCESSING" }));
            }
            let url = if s.download_returns_http_url {
                format!("{origin}/cdn/song1.mp3")
            } else {
                "http://insecure.example.com/song1.mp3".into()
            };
            json_ok(json!({ "status": "READY", "url": url }))
        }
        _ => json_err(404, "NOT_FOUND", path),
    }
}

fn mock_client(base: String, store: Arc<dyn SecretStore>, root: &std::path::Path) -> HappyShrimpClient {
    let site = SiteConfig {
        region: HappyShrimpRegion::Cn,
        app_id: "shrimp_cn".into(),
        web_origin: "https://www.happyshrimp.cn".into(),
        web_login_url: "https://www.happyshrimp.cn/cli/auth".into(),
        api_base_url: base,
    };
    HappyShrimpClient::new(site, store, root.to_path_buf(), Arc::new(AsyncMutex::new(())))
}

#[tokio::test]
async fn mock_e2e_auth_refresh_membership_quote_generate_poll_download() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("projects").join("demo_book")).unwrap();
    let state = Arc::new(Mutex::new(MockState {
        tier: "STANDARD".into(),
        credits: 50.0,
        price: 10.0,
        profile_app_id: "shrimp_cn".into(),
        fail_once_with_40102: true,
        download_processing_once: true,
        download_returns_http_url: true,
        ..Default::default()
    }));
    let base = start_mock_gateway(Arc::clone(&state)).await;
    let store = Arc::new(MemorySecretStore::new());
    let mut client = mock_client(base, store.clone(), tmp.path());

    // 1) 授权码换令牌 + user/profile 校验（大整数 ID 精确转字符串）
    let profile = client.exchange_code("code-43", "verifier-43").await.unwrap();
    assert_eq!(profile.id, "9007199254740999");
    assert_eq!(profile.nickname, "小虾测试员");

    // 2) 业务请求遇 40102 自动刷新一次并重试成功
    let limits = fetch_membership_limits(&client).await.unwrap();
    assert!(limits.cli_generation_allowed);
    assert_eq!(state.lock().unwrap().refresh_calls, 1);

    // 3) 免费报价 + 客户端上限拦截 + 正式生成
    let input = HappyShrimpMusicInput {
        region: HappyShrimpRegion::Cn,
        prompt: "温暖钢琴与木吉他".into(),
        instrumental: false,
        batch_size: Some(1),
        vocal_gender: Some("female".into()),
        title: Some("雨夜吉他".into()),
        ..Default::default()
    };
    let quote = quote_generation(&client, &input).await.unwrap();
    assert_eq!(quote.price, 10.0);
    assert!(quote.sufficient_credits);

    for check in [("other", "ver-20"), ("9007199254740999", "changed")] {
        let err = super::api::submit_confirmed(&client, &input, 10.0, Some(check)).await.unwrap_err();
        assert!(err.message.contains("CONFIRMATION_REQUIRED"));
    }
    state.lock().unwrap().credits = f64::NAN;
    let unknown = quote_generation(&client, &input).await.unwrap();
    assert!(!unknown.sufficient_credits && unknown.balance.is_none());
    assert!(submit_generation(&client, &input, 10.0).await.is_err());
    state.lock().unwrap().credits = 50.0;

    // 超出确认上限应拦截，不调用 create
    let cap_err = submit_generation(&client, &input, 5.0).await.unwrap_err();
    assert!(cap_err.message.contains("CONFIRMATION_REQUIRED"));
    assert_eq!(state.lock().unwrap().create_calls, 0);

    // 确认上限一致后提交生成，核验 vocalGender="f" 与 extParams.versionId
    let gen = super::api::submit_confirmed(&client, &input, 10.0, Some((&profile.id, &quote.version_id))).await.unwrap();
    assert_eq!(gen.generation_id, "gen-100");
    assert_eq!(state.lock().unwrap().create_calls, 1);
    let sent = state.lock().unwrap().last_create_body.clone().unwrap();
    assert_eq!(sent.pointer("/extParams/versionId").and_then(Value::as_str), Some("ver-20"));
    assert!(sent.get("title").is_none() && sent.get("style").is_none());
    assert_eq!(sent.get("vocalGender").and_then(Value::as_str), Some("f"));

    // 4) 轮询任务 & 历史查询
    let polled = poll_generation(&client, "gen-100").await.unwrap();
    assert_eq!(polled.status, "COMPLETED");
    assert_eq!(polled.songs[0].song_id, "song-1");
    let hist = list_history(&client, 10, None).await.unwrap();
    assert_eq!(hist.items.len(), 1);

    // 5) 默认策略拒绝非 HTTPS 下载链接；开启测试回环许可后验证 PROCESSING -> READY 轮询落盘
    state.lock().unwrap().download_returns_http_url = false;
    let sec_err = download_song_to_project(&client, tmp.path(), "demo_book", "bgm_1", "雨夜吉他", "song-1", "MP3", 10)
        .await
        .unwrap_err();
    assert!(sec_err.message.contains("非 HTTPS"));

    state.lock().unwrap().download_returns_http_url = true;
    state.lock().unwrap().download_processing_once = true;
    client.allow_loopback_http_download = true;
    let saved = download_song_to_project(&client, tmp.path(), "demo_book", "bgm_1", "雨夜吉他", "song-1", "MP3", 15)
        .await
        .unwrap();
    assert_eq!(saved.rel_path, "drama/music/bgm_1.mp3");
    assert!(tmp.path().join("projects/demo_book/drama/music/bgm_1.mp3").is_file());

    // 6) 退出登录调用 auth/logout 并清空本地安全存储
    client.logout(true).await.unwrap();
    assert_eq!(state.lock().unwrap().logout_calls, 1);
    assert!(store.read_region(HappyShrimpRegion::Cn).unwrap().is_none());
}

#[tokio::test]
async fn mock_edge_cases_free_tier_wrong_appid_unknown_submit_and_refresh_fail() {
    let tmp = tempfile::tempdir().unwrap();
    let state = Arc::new(Mutex::new(MockState {
        tier: "FREE".into(),
        credits: 5.0,
        price: 10.0,
        profile_app_id: "shrimp".into(), // 与国内站 shrimp_cn 不匹配
        ..Default::default()
    }));
    let base = start_mock_gateway(Arc::clone(&state)).await;
    let store = Arc::new(MemorySecretStore::new());
    let client = mock_client(base, store.clone(), tmp.path());

    // 1) appId 不匹配必须拒绝且不保存令牌
    let err = client.exchange_code("c", "v").await.unwrap_err();
    assert!(err.message.contains("ACCOUNT_UNAVAILABLE"));
    assert!(store.read_region(HappyShrimpRegion::Cn).unwrap().is_none());

    // 2) FREE 账号不可报价/生成
    state.lock().unwrap().profile_app_id = "shrimp_cn".into();
    client.exchange_code("c", "v").await.unwrap();
    let input = HappyShrimpMusicInput {
        region: HappyShrimpRegion::Cn,
        prompt: "test".into(),
        instrumental: true,
        ..Default::default()
    };
    let free_err = quote_generation(&client, &input).await.unwrap_err();
    assert!(free_err.message.contains("MEMBERSHIP_REQUIRED"));

    // 3) 积分不足预检拦截（不调 create）
    state.lock().unwrap().tier = "PRO".into();
    let bal_err = submit_generation(&client, &input, 20.0).await.unwrap_err();
    assert!(bal_err.message.contains("INSUFFICIENT_CREDITS"));
    assert_eq!(state.lock().unwrap().create_calls, 0);

    // 4) create 返回异常时只提交一次，报 SUBMIT_OUTCOME_UNKNOWN 绝不静默重试
    state.lock().unwrap().credits = 100.0;
    state.lock().unwrap().create_fails_unknown = true;
    let unk_err = submit_generation(&client, &input, 20.0).await.unwrap_err();
    assert!(unk_err.message.contains("SUBMIT_OUTCOME_UNKNOWN"));
    assert_eq!(state.lock().unwrap().create_calls, 1);

    // 5) 刷新失败（40101）清空本地登录态并提示重新登录
    state.lock().unwrap().fail_once_with_40102 = true;
    state.lock().unwrap().fail_refresh_with_40101 = true;
    let auth_err = fetch_membership_limits(&client).await.unwrap_err();
    assert!(auth_err.message.contains("AUTH_REQUIRED"));
    assert!(store.read_region(HappyShrimpRegion::Cn).unwrap().is_none());
}
