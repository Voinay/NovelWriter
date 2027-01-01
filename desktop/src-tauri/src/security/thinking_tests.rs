//! 验证思考设置、协议映射和 400/422 行为。只使用临时工作区与内存网关。
use super::config::EndpointSpec;
use super::model_registry::*;
use super::thinking::*;
use crate::novel::llm_negotiate::{run_with_effort_guard, HttpStepOutcome};
use serde_json::{json, Map};

fn spec(model: &str, protocol: &str, level: &str) -> EndpointSpec {
    EndpointSpec {
        model: model.into(),
        protocol: protocol.into(),
        thinking: level.into(),
        provider: super::role_config::infer_provider_from_model(model).into(),
        display_label: String::new(),
        api_key: String::new(),
        base_url: String::new(),
        temperature: 0.5,
        max_tokens_override: None,
        timeout_sec: 30,
        extra_body: Default::default(),
    }
}

#[test]
fn explicit_levels_follow_model_and_wire_format() {
    for (id, proto, tier, ptr, expected) in [
        (
            "gpt-6.2-sol",
            "openai_responses",
            "high",
            "/reasoning/effort",
            "high",
        ),
        (
            "gemini-4-neon",
            "openai_responses",
            "high",
            "/reasoning/effort",
            "high",
        ),
        (
            "models/gemini-4-neon",
            "gemini",
            "xhigh",
            "/thinkingConfig/thinkingLevel",
            "XHIGH",
        ),
        (
            "deepseek-v4.1-flash-1214",
            "openai_chat",
            "max",
            "/reasoning_effort",
            "max",
        ),
        (
            "qwen4-max",
            "openai_chat",
            "xhigh",
            "/reasoning_effort",
            "xhigh",
        ),
        (
            "qwen4-max",
            "openai_responses",
            "low",
            "/reasoning/effort",
            "low",
        ),
        (
            "claude-opus-4-6",
            "anthropic",
            "max",
            "/output_config/effort",
            "max",
        ),
        (
            "local-model",
            "openai_responses",
            "on",
            "/reasoning/effort",
            "medium",
        ),
    ] {
        validate(proto, id, tier).unwrap();
        let mut body = Map::new();
        apply(&spec(id, proto, tier), &mut body);
        assert_eq!(
            serde_json::Value::Object(body).pointer(ptr).unwrap(),
            expected
        );
    }
    for (id, proto, tier) in [
        ("qwen4-max", "openai_responses", "max"),
        ("deepseek-v4.1-flash", "openai_chat", "medium"),
        ("gemini-4-neon", "gemini", "max"),
        ("gemini-4-neon", "anthropic", "high"),
        ("any-gpt-6.2-sol", "openai_responses", "high"),
        ("gpt-6.2-sol", "gemini", "low"),
    ] {
        assert!(validate(proto, id, tier).is_err());
    }
}

#[test]
fn editing_roles_roundtrips_explicit_levels_without_breaking_reuse_or_backup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut input:ModelRegistryInput=serde_json::from_value(json!({
        "providers":[{"id":"p","protocol":"openai_responses","apiKey":"fake-local"}],
        "models":[{"id":"a","providerId":"p","modelId":"gpt-6.2-sol","thinking":"low"},
            {"id":"b","providerId":"p","modelId":"qwen4-max","thinking":"high"}],
        "bindings":{"prose":{"primaryModelId":"a"},"reasoning":{"primaryModelId":REUSE_PROSE_SENTINEL,
            "thinkingOverride":"max","fallbackModelId":"b"}}
    })).unwrap();
    let v = save_model_registry(root, input.clone()).unwrap();
    assert_eq!(v.bindings["reasoning"].thinking_override, "max");
    let chain = resolve_registry_chain_for_role(root, "reasoning", 0.5, 30);
    assert_eq!(chain[0].thinking, "max");
    assert_eq!(chain[1].thinking, "high");
    assert_eq!(
        resolve_registry_chain_for_role(root, "prose", 0.5, 30)[0].thinking,
        "low"
    );
    input.models[0].model_id = "qwen4-max".into();
    assert!(save_model_registry(root, input.clone()).is_err());
    assert_eq!(
        resolve_registry_chain_for_role(root, "reasoning", 0.5, 30)[0].thinking,
        "max"
    );
    input
        .bindings
        .get_mut("reasoning")
        .unwrap()
        .thinking_override = "inherit".into();
    save_model_registry(root, input.clone()).unwrap();
    assert_eq!(
        resolve_registry_chain_for_role(root, "reasoning", 0.5, 30)[0].thinking,
        "low"
    );
    input
        .bindings
        .get_mut("reasoning")
        .unwrap()
        .thinking_override = "high".into();
    input
        .bindings
        .get_mut("prose")
        .unwrap()
        .primary_model_id
        .clear();
    input.models.remove(0);
    let detached = save_model_registry(root, input).unwrap();
    assert_eq!(detached.bindings["reasoning"].thinking_override, "inherit");
}

#[tokio::test]
async fn a_fixed_effort_cannot_be_lowered_or_dropped() {
    for (protocol, field) in [
        ("openai_responses", "reasoning.effort"),
        ("openai_chat", "reasoning_effort"),
    ] {
        let mut payload = Map::new();
        apply(&spec("gpt-6.2-sol", protocol, "high"), &mut payload);
        let resp=run_with_effort_guard(protocol,"test",true,payload,|body|async move{
            assert_eq!(body.get("reasoning_effort").or_else(||body.get("reasoning")?.get("effort")),Some(&json!("high")));
            HttpStepOutcome::HttpError{status:400,body:json!({"error":{"param":field,"message":"Unsupported value. Supported values: 'low'"}}).to_string()}
        }).await;
        assert_eq!(resp.attempts.len(), 1);
        assert!(resp.attempts[0].param_changes.is_empty());
        assert!(resp.result.err().unwrap().contains("停止自动降档"));
    }
}

#[test]
fn film_resolves_legacy_off_before_the_first_request_only_when_known() {
    for (model, level, expected) in [
        ("gpt-6.2-sol","off","low"), ("gemini-4-neon","high","high"),
        ("qwen4-max","off","off"), ("test/other","off","off"),
        ("gpt-6.2-sol","auto","auto"),
    ] {
        let mut route = spec(model, "openai_responses", level);
        resolve_film_legacy_switch(&mut route);
        assert_eq!(route.thinking, expected);
        let mut body = Map::new();
        apply(&route, &mut body);
        if model == "gpt-6.2-sol" && level == "off" {
            assert_eq!(body["reasoning"]["effort"], "low");
        }
    }
}
