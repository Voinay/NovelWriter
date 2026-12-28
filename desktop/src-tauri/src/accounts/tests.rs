//! 隔离检查真实 CLI 的握手。不得打开浏览器、提交稿件、注销或读取其他应用的登录文件。
use super::*;

#[tokio::test]
#[ignore = "本机可选联调，要求已安装官方 codex 与 agy，显式运行 --include-ignored"]
async fn installed_handshake() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("isolated");
    let nonce = std::env::var("NW_VERIFY_ID").unwrap_or_default();
    tokio::time::timeout(std::time::Duration::from_secs(35), async {
        let mut rpc = process::open(&path, Provider::Chatgpt, false).unwrap();
        codex::initialize(&mut rpc).await.unwrap();
        assert!(!codex::signed_in(&mut rpc).await.unwrap());
        let list = codex::catalog(&mut rpc).await.unwrap();
        println!("PROBE ChatGPT isolated signed-out restrictions verified, models={} {nonce}", list.len());
        codex::prepare(&mut rpc, &list[0].id).await.unwrap();
        println!("PROBE Codex ephemeral read-only thread without turn {nonce}");
        let mut agy = process::open(&path, Provider::Google, false).unwrap();
        match google::discover(&mut agy, Login::Check).await {
            Ok(models) => {
                let mut fresh = process::open(&path, Provider::Google, false).unwrap();
                let (id, _) = google::prepare(&mut fresh, &models[0].id).await.unwrap();
                assert!(!id.is_empty());
                println!("PROBE Google ACP session models={} selected without prompt {nonce}", models.len());
            }
            Err(e) if e.code == "missing_credentials" => println!("PROBE Google ACP login required {nonce}"),
            Err(e) => panic!("Google ACP {e:?}"),
        }
    })
    .await
    .unwrap();
}

use crate::novel::llm::LLMClient;
use crate::security::path_policy::SECRET_SETTINGS_FILE;
use serde_json::json;
use std::{
    fs,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn runtime(root: &Path) -> Arc<Runtime> {
    let mut runtime = Runtime::new(root.to_owned());
    runtime.open = fixtures::open;
    Arc::new(runtime)
}

fn nonce() -> String {
    std::env::var("NW_VERIFY_ID").unwrap_or_else(|_| "local-test".into())
}

async fn gateway(root: &Path) -> Arc<AtomicUsize> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let settings = json!({"modelRegistry":{
        "providers":[{"id":"old","name":"old","protocol":"openai_chat","baseUrl":url,"apiKey":"fixture-only"}],
        "models":[{"id":"m","providerId":"old","modelId":"gpt-4.1"},{"id":"d","providerId":"old","modelId":"gemini-decision-test"}],
        "bindings":{"prose":{"primaryModelId":"m"},"decision":{"primaryModelId":"d"}}
    }});
    fs::write(root.join(SECRET_SETTINGS_FILE), settings.to_string()).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let requests = count.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            requests.fetch_add(1, Ordering::Relaxed);
            let mut bytes = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let size = socket.read(&mut chunk).await.unwrap();
                assert!(size > 0 && bytes.len() < 16_384);
                bytes.extend_from_slice(&chunk[..size]);
                let request = String::from_utf8_lossy(&bytes);
                if request.contains(&nonce()) {
                    assert!(request.contains("fixture-only") && request.contains("/chat/completions"));
                    break;
                }
            }
            let body =
                json!({"choices":[{"message":{"content":format!("API {}",nonce())},"finish_reason":"stop"}]})
                    .to_string();
            let response=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    count
}

async fn select(service: &Runtime, provider: Provider) {
    let model = match provider {
        Provider::Chatgpt => "test-gpt",
        Provider::Google => "test-google",
    };
    let view = service.handle(Request::Connect { provider }).await.unwrap();
    let body = serde_json::to_string(&view).unwrap();
    assert!(body.contains(model) && !body.contains("private@") && !body.contains("SECRET-MARKER"));
    assert!(service.handle(Request::Select { provider, model: "forged".into() }).await.is_err());
    service.handle(Request::Select { provider, model: model.into() }).await.unwrap();
}

#[tokio::test]
async fn account_writing_routes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let api = gateway(root).await;
    let previous = fs::read(root.join(SECRET_SETTINGS_FILE)).unwrap();
    let accounts = root.join("accounts");
    let logs = root.join("log");
    let marker = nonce();
    let prompt = format!("MARK={marker}");
    for provider in [Provider::Chatgpt, Provider::Google] {
        let service = runtime(&accounts);
        select(&service, provider).await;
        let mut client = LLMClient::new(root, Some(logs.clone()));
        let restored = runtime(&accounts);
        client.accounts = Some(restored.clone());
        assert_eq!(restored.selected().unwrap().unwrap().provider, provider);
        let ac = if provider == Provider::Chatgpt { 2 } else { 3 };
        println!("AC-{ac} {provider:?} authorized, selected, restored {marker}");
        for slot in ["prose", "reasoning", "fast", "asset_review"] {
            let text = client.call_text(slot, "test", "SYSTEM-TEXT", &prompt, None).await.unwrap();
            assert_eq!(text, format!("正文 {provider:?} {marker}"), "AC-4 必须走选择的账号");
            let data = client.call_json(slot, "test", "SYSTEM-TEXT", &prompt, None).await.unwrap();
            assert_eq!(data, json!({"provider":provider,"nonce":marker}));
            println!("AC-4 {slot} {text} JSON={data}");
        }
        let vote = client.decide("test", &prompt, &json!([])).await;
        assert_eq!(vote["degraded"], true);
        assert_eq!(api.load(Ordering::Relaxed), 0);
        println!("AC-4 {provider:?} decision.degraded={}", vote["degraded"]);
        for (mode, expected) in [
            ("expired", "授权"),
            ("missing", "未找到"),
            ("quota", "额度"),
            ("tool", "阻止"),
            ("other", "响应"),
            ("lost", "模型"),
            if provider == Provider::Chatgpt { ("unsafe", "阻止") } else { ("permission", "阻止") },
        ] {
            fs::write(accounts.join("case"), mode).unwrap();
            let err = client.call_text("prose", "test", "SYSTEM-TEXT", &prompt, None).await.unwrap_err();
            assert!(err.message.contains(expected) && !err.message.contains("SECRET-MARKER"), "{mode} {:?}", err);
            assert_eq!(api.load(Ordering::Relaxed), 0);
            println!(
                "AC-{} {provider:?} {mode} {} API=0 {marker}",
                if matches!(mode, "tool" | "other" | "permission" | "unsafe") { 6 } else { 5 },
                err.message
            );
        }
        fs::write(accounts.join("case"), "reuse").unwrap();
        restored.handle(Request::Disconnect { provider }).await.unwrap();
        let err = client.call_json("reasoning", "test", "SYSTEM-TEXT", &prompt, None).await.unwrap_err();
        assert!(err.message.contains("已断开"));
        assert_eq!(api.load(Ordering::Relaxed), 0);
        select(&restored, provider).await;
        println!("AC-5 {provider:?} disconnect blocked JSON, reconnected, API=0 {marker}");
    }
    let mut client = LLMClient::new(root, Some(logs.clone()));
    let service = runtime(&accounts);
    client.accounts = Some(service.clone());
    service.handle(Request::UseApi).await.unwrap();
    let text = client.call_text("prose", "test", "SYSTEM-TEXT", &prompt, None).await.unwrap();
    assert_eq!(text, format!("API {marker}"));
    assert_eq!(api.load(Ordering::Relaxed), 1);
    assert_eq!(fs::read(root.join(SECRET_SETTINGS_FILE)).unwrap(), previous);
    for path in [logs.join("runtime.log"), logs.join("telemetry.jsonl"), accounts.join("selection.json")] {
        let data = fs::read_to_string(path).unwrap();
        for secret in ["SECRET-MARKER", "fixture-only", "private@example", "SYSTEM-TEXT"] {
            assert!(!data.contains(secret));
        }
    }
    println!("AC-6 no credentials or prompts in view, preferences or logs {marker}");
    println!("AC-7 manual API restore, original settings identical, requests=1, response={text}");
}

#[tokio::test]
async fn login_cancellation_and_validation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("accounts");
    process::private_dir(&root).unwrap();
    let service = runtime(&root);
    for provider in [Provider::Chatgpt, Provider::Google] {
        fs::write(root.join("case"), "hang").unwrap();
        let job = service.handle(Request::Connect { provider });
        tokio::pin!(job);
        tokio::select! {biased; _=&mut job=>panic!("early result"),_=tokio::task::yield_now()=>{}}
        assert!(service.handle(Request::Connect { provider }).await.is_err());
        service.handle(Request::Cancel { provider }).await.unwrap();
        assert!(job.await.is_err());
        assert!(service.selected().unwrap().is_none());
        println!("AC-5 {provider:?} cancelled pending login, duplicate rejected {}", nonce());
    }
    fs::write(root.join("case"), "wrong-login").unwrap();
    assert!(service.handle(Request::Connect { provider: Provider::Chatgpt }).await.is_err());
    assert!(serde_json::from_value::<Request>(json!({"action":"connect","provider":"chatgpt","path":"bad.exe"}))
        .is_err());
    fs::write(root.join("selection.json"), "{").unwrap();
    assert!(service.selected().is_err());
    println!("AC-6 mismatched login, arbitrary path, malformed selection rejected {}", nonce());
}

#[tokio::test]
async fn google_login_without_status_and_refresh_while_writing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("accounts");
    process::private_dir(&root).unwrap();
    let service = runtime(&root);
    let provider = Provider::Google;
    fs::write(root.join("case"), "legacy").unwrap();
    select(&service, provider).await;
    let choice = service.selected().unwrap().unwrap();
    service.handle(Request::Reauthorize { provider }).await.unwrap();
    fs::write(root.join("case"), "hang").unwrap();
    let refresh = service.handle(Request::Refresh { provider });
    tokio::pin!(refresh);
    tokio::select! {biased; _=&mut refresh=>panic!("early result"),_=tokio::task::yield_now()=>{}}
    assert_eq!(service.selected().unwrap().unwrap().model, choice.model);
    let task = service.generate(&choice, "test");
    tokio::pin!(task);
    tokio::select! {biased; _=&mut task=>panic!("early result"),_=tokio::task::yield_now()=>{}}
    service.handle(Request::Disconnect { provider }).await.unwrap();
    assert!(refresh.await.is_err());
    assert!(task.await.is_err());
    assert!(service.selected().is_err());
    println!("AC-3 legacy ACP login and reauthorization without auth/status {}", nonce());
    println!("AC-5 refresh keeps selection; disconnect interrupts active task and refresh {}", nonce());
}

#[tokio::test]
async fn rejects_unbounded_input_and_streams() {
    let temp = tempfile::tempdir().unwrap();
    let service = runtime(&temp.path().join("accounts"));
    select(&service, Provider::Google).await;
    let choice = service.selected().unwrap().unwrap();
    assert!(service.generate(&choice, &"x".repeat(1024 * 1024 + 1)).await.is_err());
    for payload in [vec![b'x'; 2 * 1024 * 1024], b"{\"id\":7,\"result\":{}}\n".to_vec(), b"null\n".to_vec()] {
        let mut rpc = rpc::Rpc::new(
            temp.path().to_owned(),
            std::io::Cursor::new(payload),
            tokio::io::sink(),
            None,
            |_| panic!(),
        );
        assert!(rpc.call("initialize", json!({})).await.is_err());
    }
    println!("AC-6 large prompt, oversized frame, wrong RPC id and null rejected {}", nonce());
}

#[tokio::test]
async fn account_draft_validates_and_pins_original_route_for_repairs() {
    use crate::novel::llm::JsonPolicy;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let api = gateway(root).await;
    let service = runtime(&root.join("accounts"));
    let mut client = LLMClient::new(root, None);
    client.accounts = Some(service.clone());
    let prompt = format!("MARK={}", nonce());
    assert!(selected_model(&service).is_none());
    for provider in [Provider::Chatgpt, Provider::Google] {
        select(&service, provider).await;
        let key = selected_model(&service).unwrap();
        assert_eq!(key[0][1], json!(provider));
        assert!(client.checked_json("reasoning", "check", "SYSTEM-TEXT", &prompt, 100,
            |_| Err("业务校验失败".into())).await.is_err());
        let policy = JsonPolicy::Director(|v| {
            v["validated"] = json!(true);
            Ok(())
        }, false);
        let (value, route, max) = client.json_draft("reasoning", "director", "SYSTEM-TEXT",
            &prompt, Some(100), policy).await.unwrap();
        assert_eq!(value["validated"], true);
        let patch = "SYSTEM-TEXT PATCH-FIXTURE";
        let reply = client.request_patch(&route, "repair", patch, &prompt, max).await.unwrap().unwrap();
        assert_eq!(reply["edits"][0]["value"], nonce());
        service.handle(Request::UseApi).await.unwrap();
        assert!(selected_model(&service).is_none());
        assert!(client.request_patch(&route, "repair", patch, &prompt, max).await.is_err());
    }
    assert_eq!(api.load(Ordering::Relaxed), 0);
}
