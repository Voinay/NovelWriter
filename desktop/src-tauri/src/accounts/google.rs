//! Antigravity ACP v1。只使用 Google 登录，写作时新建会话并明确选择模型。

use super::{
    add_model, model_error,
    rpc::{invalid, signed_out, Rpc, OUTPUT},
    Login, Model,
};
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};

pub(super) async fn start(rpc: &mut Rpc, login: Login) -> AppResult<Value> {
    let init = rpc
        .call(
            "initialize",
            json!({
                "protocolVersion":1,"clientCapabilities":{},
                "clientInfo":{"name":"novelwriter","title":"NovelWriter","version":env!("CARGO_PKG_VERSION")}
            }),
        )
        .await?;
    let caps = &init["agentCapabilities"];
    if init["protocolVersion"] != 1 {
        return Err(AppError::invalid("请更新 Antigravity CLI，需要支持 ACP v1。"));
    }
    if !init["authMethods"].as_array().is_some_and(|a| a.iter().any(|x| x["id"] == "oauth-personal")) {
        return Err(AppError::creds("当前 agy 不支持 Google 浏览器授权，请更新官方程序。"));
    }
    if login == Login::Renew {
        authenticate(rpc).await?;
    }
    Ok(caps.clone())
}

async fn authenticate(rpc: &mut Rpc) -> AppResult<()> {
    rpc.call("authenticate", json!({"methodId":"oauth-personal"})).await?;
    Ok(())
}

async fn check(rpc: &mut Rpc, caps: &Value) -> AppResult<()> {
    // Some ACP versions only expose logout. In that case session/new is the auth check.
    if !caps["auth"]["status"].is_null() && rpc.call("auth/status", json!({})).await?["state"] != "authenticated"
    {
        return Err(signed_out());
    }
    Ok(())
}

fn option(setup: &Value) -> Option<&Value> {
    setup["configOptions"]
        .as_array()?
        .iter()
        .find(|o| o["type"] == "select" && (o["category"] == "model" || o["id"] == "model"))
}

fn models(setup: &Value) -> AppResult<Vec<Model>> {
    let mut result = Vec::new();
    if let Some(config) = option(setup) {
        for entry in config["options"].as_array().ok_or_else(model_error)? {
            let options =
                entry["options"].as_array().map(Vec::as_slice).unwrap_or_else(|| std::slice::from_ref(entry));
            for item in options {
                add_model(&mut result, item["value"].as_str().ok_or_else(model_error)?, item["name"].as_str())?;
            }
        }
    } else if let Some(legacy) = setup["models"]["availableModels"].as_array() {
        for item in legacy {
            add_model(&mut result, item["modelId"].as_str().ok_or_else(model_error)?, item["name"].as_str())?;
        }
    }
    if result.is_empty() {
        return Err(model_error());
    }
    Ok(result)
}

async fn new_session(rpc: &mut Rpc) -> AppResult<(String, Value)> {
    let res = rpc.call("session/new", json!({"cwd":rpc.cwd,"mcpServers":[]})).await?;
    let id =
        res["sessionId"].as_str().filter(|s| !s.is_empty() && s.len() <= 256).ok_or_else(invalid)?.to_string();
    Ok((id, res))
}

async fn close(rpc: &mut Rpc, caps: &Value, id: &str) {
    if !caps["sessionCapabilities"]["close"].is_null() {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            rpc.call("session/close", json!({"sessionId":id})),
        )
        .await;
    }
}

pub(super) async fn discover(rpc: &mut Rpc, login: Login) -> AppResult<Vec<Model>> {
    let caps = start(rpc, login).await?;
    match catalog(rpc, &caps).await {
        Err(e) if login == Login::Connect && e.code == "missing_credentials" => {
            authenticate(rpc).await?;
            catalog(rpc, &caps).await
        }
        other => other,
    }
}

async fn catalog(rpc: &mut Rpc, caps: &Value) -> AppResult<Vec<Model>> {
    check(rpc, caps).await?;
    if !caps["sessionCapabilities"]["options"].is_null() {
        let options = rpc.call("session/options", json!({"cwd":rpc.cwd})).await?;
        if option(&options).is_some() || options["models"].is_object() {
            return models(&options);
        }
    }
    let (id, setup) = new_session(rpc).await?;
    close(rpc, caps, &id).await;
    models(&setup)
}

pub(super) async fn prepare(rpc: &mut Rpc, model: &str) -> AppResult<(String, Value)> {
    let caps = start(rpc, Login::Check).await?;
    check(rpc, &caps).await?;
    let (id, setup) = new_session(rpc).await?;
    if !models(&setup)?.iter().any(|m| m.id == model) {
        return Err(model_error());
    }
    if let Some(config) = option(&setup) {
        let config_id = config["id"].as_str().ok_or_else(model_error)?;
        let updated = rpc
            .call("session/set_config_option", json!({"sessionId":id,"configId":config_id,"value":model}))
            .await?;
        if option(&updated).is_none_or(|o| o["currentValue"] != model) {
            return Err(model_error());
        }
    } else {
        rpc.call("session/set_model", json!({"sessionId":id,"modelId":model})).await?;
    }
    rpc.drain().for_each(drop);
    Ok((id, caps))
}

pub(super) async fn write(rpc: &mut Rpc, model: &str, prompt: &str) -> AppResult<String> {
    let (id, caps) = prepare(rpc, model).await?;
    let result =
        rpc.call("session/prompt", json!({"sessionId":id,"prompt":[{"type":"text","text":prompt}]})).await?;
    let mut reply = String::new();
    for msg in rpc.drain() {
        let params = &msg["params"];
        if msg["method"] != "session/update" || params["sessionId"] != id {
            return Err(invalid());
        }
        let update = &params["update"];
        if update["sessionUpdate"] == "agent_message_chunk" && update["content"]["type"] == "text" {
            reply.push_str(update["content"]["text"].as_str().ok_or_else(invalid)?);
            if reply.len() > OUTPUT {
                return Err(invalid());
            }
        }
    }
    close(rpc, &caps, &id).await;
    if result["stopReason"] != "end_turn" || reply.trim().is_empty() {
        return Err(AppError::llm("Google 未完整返回写作结果，请缩短输入或重试。"));
    }
    Ok(reply)
}
