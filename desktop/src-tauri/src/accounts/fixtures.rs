//! 测试用官方程序替身。双向管道实际解析请求，只有合法的目标模型与会话才回送输入标记。

use super::*;
use serde_json::{json, Value};
use std::{fs, path::Path};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

pub(super) fn open(root: &Path, provider: Provider, login: bool) -> AppResult<rpc::Rpc> {
    let mode = fs::read_to_string(root.join("case")).unwrap_or_default();
    if mode == "missing" {
        return Err(AppError::not_found("未找到账号程序"));
    }
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(client);
    tokio::spawn(serve(server, provider, login, mode));
    Ok(rpc::Rpc::new(root.to_owned(), read, write, None, |url| {
        assert!(url.starts_with("https://auth.openai.com/oauth/authorize?"));
        Ok(())
    }))
}

fn config() -> Value {
    let mut c = json!({
        "model_provider":"openai","sandbox_mode":"read-only","approval_policy":"never",
        "forced_login_method":"chatgpt","cli_auth_credentials_store":"file","web_search":"disabled",
        "agents":{"enabled":false},"allow_login_shell":false,"project_doc_max_bytes":0,"notify":[],
        "skills":{"include_instructions":false,"bundled":{"enabled":false}},
        "features":{"skip_host_skill_discovery":true}
    });
    for key in process::OFF {
        c["features"][key] = false.into();
    }
    json!({"config":c})
}

fn options(id: &str) -> Value {
    json!({"sessionId":"session-1","configOptions":[{"type":"select","id":"model","category":"model","currentValue":id,
        "options":[{"group":"Google","options":[{"value":"test-google","name":"Google text"}]}]}]})
}

fn reply(prompt: &str, provider: Provider) -> String {
    let nonce = prompt.split("MARK=").nth(1).unwrap().split_whitespace().next().unwrap();
    assert!(prompt.contains("SYSTEM-TEXT"));
    if prompt.contains("PATCH-FIXTURE") {
        json!({"edits":[{"path":"/field","value":nonce}]}).to_string()
    } else if prompt.contains("JSON 语法硬约束") {
        json!({"provider":provider,"nonce":nonce}).to_string()
    } else {
        format!("正文 {provider:?} {nonce}")
    }
}

async fn serve(server: DuplexStream, provider: Provider, login: bool, mode: String) {
    let (r, mut w) = tokio::io::split(server);
    let mut lines = BufReader::new(r).lines();
    let mut authorized = mode != "expired" && (!login || mode == "reuse");
    let mut chosen = false;
    while let Ok(Some(line)) = lines.next_line().await {
        let req: Value = serde_json::from_str(&line).unwrap();
        let p = &req["params"];
        let id = &req["id"];
        let method = req["method"].as_str().unwrap();
        let mut events = Vec::new();
        if method == "session/new" && !authorized && mode == "legacy" {
            let event = json!({"id":id,"error":{"code":-32000,"message":"Authentication required"}});
            w.write_all(format!("{event}\n").as_bytes()).await.unwrap();
            continue;
        }
        let result = match method {
            "initialize" => {
                if mode == "hang" {
                    let _ = lines.next_line().await;
                    return;
                }
                if provider == Provider::Google {
                    assert_eq!(p["clientCapabilities"], json!({}));
                }
                json!({"protocolVersion":1,"authMethods":[{"id":"oauth-personal"}],
                    "agentCapabilities":if mode=="legacy"{json!({"auth":{"logout":{}}})}else{json!({"auth":{"status":{}},"sessionCapabilities":{"options":{}}})}})
            }
            "initialized" => continue,
            "config/read" => config(),
            "account/read" if authorized => json!({"account":{"type":"chatgpt","email":"private@example.test"}}),
            "account/read" => json!({"account":null}),
            "auth/status" => json!({"state":if authorized{"authenticated"}else{"unauthenticated"}}),
            "account/login/start" => {
                assert!(login && p["type"] == "chatgpt");
                authorized = true;
                events.push(json!({"method":"account/login/completed","params":{"loginId":if mode=="wrong-login"{"B"}else{"A"},"success":true}}));
                json!({"type":"chatgpt","loginId":"A","authUrl":"https://auth.openai.com/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&state=SECRET-MARKER"})
            }
            "authenticate" => {
                assert!(login && p["methodId"] == "oauth-personal" && mode != "reuse");
                authorized = true;
                json!({})
            }
            "model/list" => {
                assert!(authorized);
                json!({"data":[{"model":if mode=="lost"{"different"}else{"test-gpt"},"displayName":"ChatGPT text"},{"model":"secret","hidden":true}]})
            }
            "session/options" => {
                assert!(authorized);
                options("test-google")
            }
            "session/new" => {
                assert!(authorized && p["mcpServers"] == json!([]));
                options("old")
            }
            "session/set_config_option" => {
                assert_eq!(p, &json!({"sessionId":"session-1","configId":"model","value":"test-google"}));
                chosen = true;
                options(if mode == "lost" { "unavailable" } else { "test-google" })
            }
            "thread/start" => {
                assert!(
                    authorized
                        && p["ephemeral"] == true
                        && p["sandbox"] == "read-only"
                        && p["approvalPolicy"] == "never"
                        && p["model"] == "test-gpt"
                );
                json!({"thread":{"id":"thread-1","ephemeral":true},"model":"test-gpt","cwd":p["cwd"],
                    "modelProvider":"openai","instructionSources":[],"approvalPolicy":"never","sandbox":{"type":"readOnly","networkAccess":mode=="unsafe"}})
            }
            "turn/start" => {
                assert_eq!(p["model"], "test-gpt");
                assert_eq!(p["threadId"], "thread-1");
                let item = json!({"type":if mode=="tool"{"commandExecution"}else{"agentMessage"},
                    "text":reply(p["input"][0]["text"].as_str().unwrap(),provider),"phase":"final_answer"});
                events.push(json!({"method":"item/completed","params":{"threadId":"thread-1","turnId":"turn-1","item":item}}));
                events.push(json!({"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":if mode=="other"{"turn-2"}else{"turn-1"},"status":"completed"}}}));
                json!({"turn":{"id":"turn-1"}})
            }
            "session/prompt" => {
                assert!(chosen && p["sessionId"] == "session-1");
                if mode == "permission" {
                    events.push(json!({"method":"session/request_permission","id":701,"params":{}}));
                }
                let answer = reply(p["prompt"][0]["text"].as_str().unwrap(), provider);
                for chunk in ["", answer.as_str()] {
                    events.push(json!({"method":"session/update","params":{"sessionId":if mode=="other"{"other"}else{"session-1"},"update":{
                        "sessionUpdate":if mode=="tool"{"tool_call"}else{"agent_message_chunk"},
                        "content":{"type":"text","text":chunk}}}}));
                }
                json!({"stopReason":"end_turn"})
            }
            _ => panic!("unexpected method: {method}"),
        };
        let response = if mode == "quota" && matches!(method, "turn/start" | "session/prompt") {
            events.clear();
            json!({"id":id,"error":{"code":429,"message":"quota SECRET-MARKER"}})
        } else {
            json!({"id":id,"result":result})
        };
        if method == "session/prompt" {
            events.push(response);
        } else {
            events.insert(0, response);
        }
        for event in events {
            if w.write_all(format!("{event}\n").as_bytes()).await.is_err() {
                return;
            }
        }
    }
}
