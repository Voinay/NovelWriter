//! 只作用于剧本锁定后的导演 JSON 请求。显式设置、其他模型、非导演调用按原策略走。
use super::EndpointSpec;

/// 兼容协议按接入方式选择思考开关，不切换模型，不追加调用。
pub(super) fn prefer_output(spec: &mut EndpointSpec) -> bool {
    if spec.thinking != "auto"
        || !spec.extra_body.is_empty()
        || super::production_budget::supports_high(spec)
    {
        return false;
    }
    let model = spec.model.to_ascii_lowercase();
    let flash = model.contains("deepseek") && model.contains("flash");
    match spec.protocol.as_str() {
        "openai_responses" if flash => {}
        "openai_chat" if flash && spec.provider == "deepseek" => {
            spec.extra_body
                .insert("thinking".into(), serde_json::json!({"type":"disabled"}));
        }
        "openai_chat" if spec.provider == "qwen" && model.starts_with("qwen") => {}
        _ => return false,
    }
    spec.thinking = "off".into();
    true
}

#[cfg(test)]
#[test]
fn explicit_preferences_and_cap_survive() {
    use crate::novel::llm_protocols::resolve_effective_max_tokens;
    let mut endpoint = EndpointSpec {
        provider: "deepseek".into(),
        protocol: "openai_responses".into(),
        model: "deepseek-flash".into(),
        display_label: String::new(),
        base_url: String::new(),
        api_key: String::new(),
        thinking: "auto".into(),
        temperature: 0.5,
        max_tokens_override: Some(2048),
        timeout_sec: 60,
        extra_body: Default::default(),
    };
    assert_eq!(
        resolve_effective_max_tokens(&endpoint, Some(16384)).0,
        Some(2048)
    );
    assert!(prefer_output(&mut endpoint));
    assert_eq!(endpoint.thinking, "off");
    endpoint.thinking = "on".into();
    assert!(!prefer_output(&mut endpoint));
    endpoint.thinking = "auto".into();
    endpoint.protocol = "openai_chat".into();
    assert!(prefer_output(&mut endpoint));
    assert_eq!(endpoint.extra_body["thinking"]["type"], "disabled");
    endpoint.provider = "qwen".into();
    endpoint.model = "qwen-test".into();
    endpoint.thinking = "auto".into();
    assert!(!prefer_output(&mut endpoint));
    endpoint.extra_body.clear();
    assert!(prefer_output(&mut endpoint));
    endpoint.thinking = "auto".into();
    endpoint.provider = "openai".into();
    endpoint.model = "gpt-test".into();
    assert!(!prefer_output(&mut endpoint));
    assert!(!supports_low(std::slice::from_ref(&endpoint)));
    endpoint.model = "qwen4-max".into();
    endpoint.thinking = "off".into();
    assert!(!supports_low(std::slice::from_ref(&endpoint)));
    endpoint.protocol = "openai_responses".into();
    let mut chain = vec![endpoint.clone(), endpoint.clone()];
    retry_low(&mut chain).unwrap();
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].thinking, "director_low");
    assert_eq!(endpoint.thinking, "off");
    endpoint.thinking = "on".into();
    assert!(!supports_low(&[endpoint]));
}

/// 只向已验证可使用 Responses 低档思考的接入显示选项。保持其余模型和自定义请求体原样。
pub(crate) fn supports_low(chain: &[EndpointSpec]) -> bool {
    chain.first().is_some_and(|s| {
        s.protocol == "openai_responses"
            && s.model.eq_ignore_ascii_case("qwen4-max")
            && s.thinking == "off"
            && s.extra_body.is_empty()
    })
}

/// 用户单次显式选择，不改模型中心、不传给备用模型或后续提示词与终审。
pub(super) fn retry_low(chain: &mut Vec<EndpointSpec>) -> crate::response::AppResult<()> {
    if !supports_low(chain) {
        return Err(crate::response::AppError::invalid(
            "当前导演配置不支持此次低档思考，未调用模型",
        ));
    }
    chain.truncate(1);
    chain[0].thinking = "director_low".into();
    Ok(())
}
