//! 本机回环验证决策主备使用各自的协议、输入字段和凭据，不接触用户配置。

use super::{config::resolve_slot_chain, role_config::infer_provider_from_model};
use crate::novel::llm::LLMClient;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

#[test]
fn bare_decision_ids_do_not_capture_other_providers() {
    for id in ["decision-model", "DECISION-MODEL-PREVIEW"] {
        assert_eq!(infer_provider_from_model(id), "qwen");
    }
    assert_eq!(infer_provider_from_model("gemini-decision-2"), "google");
    assert_eq!(infer_provider_from_model("custom-decision-model"), "llm");
}

#[tokio::test]
async fn google_error_reaches_bare_qwen_decision_fallback() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let config = json!({"modelRegistry": {
        "providers":[
            {"id":"g","baseUrl":format!("{base}/v1beta/openai"),"apiKey":"google-test","protocol":"openai_chat"},
            {"id":"q","baseUrl":format!("{base}/compatible-mode/v1"),"apiKey":"qwen-test","protocol":"openai_responses"}
        ],
        "models":[
            {"id":"primary","providerId":"g","modelId":"gemini-decision-2"},
            {"id":"backup","providerId":"q","modelId":"decision-model"}
        ],
        "bindings":{"decision":{"primaryModelId":"primary","fallbackModelId":"backup"}}
    }});
    std::fs::write(
        root.path().join("desktop_settings.json"),
        config.to_string(),
    )
    .unwrap();
    let chain = resolve_slot_chain(root.path(), "decision").unwrap();
    assert_eq!(
        chain
            .iter()
            .map(|x| x.provider.as_str())
            .collect::<Vec<_>>(),
        ["google", "qwen"]
    );
    let server = std::thread::spawn(move || {
        for primary in [true, false] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let headers = headers.to_ascii_lowercase();
            let n = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap();
            let mut bytes = vec![0; n.parse().unwrap()];
            reader.read_exact(&mut bytes).unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(req["questions"]["ok"]["type"], "noul");
            let (status, response) = if primary {
                assert!(headers.starts_with("post /v1beta/decisions "));
                assert!(headers.contains("x-goog-api-key: google-test"));
                assert_eq!(req["input"], "test");
                ("503 Unavailable", "{}")
            } else {
                assert!(headers.starts_with("post /compatible-mode/v1/systemone "));
                assert!(headers.contains("authorization: bearer qwen-test"));
                assert!(!headers.contains("google-test"));
                assert_eq!(req["state"], "test");
                assert_eq!(req["model"], "decision-model");
                ("200 OK", r#"{"answers":{"ok":{"noul":0.9}}}"#)
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        }
    });
    let client = LLMClient::new(root.path(), None);
    let result = client
        .decide("local", "test", &json!({"ok":{"type":"noul"}}))
        .await;
    assert_eq!(result["provider"], "qwen");
    assert_eq!(result["answers"]["ok"]["noul"], 0.9);
    server.join().unwrap();
}
