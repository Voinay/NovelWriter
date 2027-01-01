//! 模型和协议共同决定可用思考强度。前后端共享静态规则，不按模型别名猜测能力。
use super::config::EndpointSpec;
use super::model_registry::{ApiProviderInput, ModelProfile, RoleBinding, REUSE_PROSE_SENTINEL};
use crate::response::{AppError, AppResult};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Profile {
    models: String,
    levels: Vec<String>,
    protocols: Vec<String>,
}

fn profile(protocol: &str, model: &str) -> Option<&'static Profile> {
    static INDEX: OnceLock<Vec<(Regex, Profile)>> = OnceLock::new();
    let id = model.trim().rsplit('/').next()?.to_ascii_lowercase();
    INDEX
        .get_or_init(|| {
            let data = include_str!("../../../src/thinkingProfiles.json");
            serde_json::from_str::<Vec<Profile>>(data)
                .expect("thinking profiles")
                .into_iter()
                .map(|p| {
                    let expr = format!(
                        "^(?:{})(?:-preview)?(?:-[0-9]{{4}}(?:-?[0-9]{{2}}-?[0-9]{{2}})?)?$",
                        p.models
                    );
                    (Regex::new(&expr).expect("thinking model expression"), p)
                })
                .collect()
        })
        .iter()
        .find_map(|(re, p)| {
            (p.protocols.iter().any(|v| v == protocol) && re.is_match(&id)).then_some(p)
        })
}

/// 固定强度独立于旧版的开、关、自动。内部的导演档位不允许从配置注入。
pub(crate) fn explicit(level: &str) -> bool {
    matches!(
        level,
        "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
    )
}

/// 保留旧开关配置，拒绝与实际协议或模型不匹配的显式强度。
pub(crate) fn validate(protocol: &str, model: &str, level: &str) -> AppResult<()> {
    if explicit(level)
        && !profile(protocol, model).is_some_and(|p| p.levels.iter().any(|v| v == level))
    {
        return Err(AppError::invalid(format!(
            "模型 {model}（{protocol}）没有 {level} 档，请重新选择思考强度。"
        )));
    }
    Ok(())
}

/// 保存前检查主用与复用主笔的真实模型。备用模型不支持覆盖档时，按其自身设置执行。
pub(super) fn check_registry(
    providers: &[ApiProviderInput],
    models: &[ModelProfile],
    roles: &mut HashMap<String, RoleBinding>,
) -> AppResult<()> {
    let check = |m: &ModelProfile, level: &str| {
        let protocol = providers
            .iter()
            .find(|p| p.id == m.provider_id)
            .map(|p| p.protocol.as_str())
            .unwrap_or("");
        validate(protocol, &m.model_id, level)
    };
    for m in models {
        check(m, &m.thinking)?;
    }
    let prose = roles.get("prose").map(|b| b.primary_model_id.clone());
    for (role, b) in roles {
        if !explicit(&b.thinking_override) {
            continue;
        }
        let id = &b.primary_model_id;
        let reuse = id == REUSE_PROSE_SENTINEL
            || (id.is_empty() && matches!(role.as_str(), "reasoning" | "fast" | "asset_review"));
        let target = if reuse { prose.as_ref() } else { Some(id) };
        if let Some(m) = models.iter().find(|m| Some(&m.id) == target) {
            check(m, &b.thinking_override)?;
        } else {
            // 解绑或删除角色模型时不把旧强度遗留给未来的新模型，也不能阻塞删除。
            b.thinking_override = "inherit".into();
        }
    }
    Ok(())
}

/// 构造本次实际传输参数。显式档优先于旧协议开关，模型中心未指定档位时保留兼容路径。
pub(crate) fn apply(spec: &EndpointSpec, payload: &mut Map<String, Value>) {
    let level = spec.thinking.as_str();
    let fixed = explicit(level);
    let id = spec
        .model
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match spec.protocol.as_str() {
        "openai_responses" => {
            let effort = match level {
                "off" => "none",
                "production_high" => "high",
                "director_low" => "low",
                "on" => "medium",
                s if fixed => s,
                _ => return,
            };
            payload.insert("reasoning".into(), json!({"effort":effort}));
        }
        "openai_chat" if fixed => {
            if id.starts_with("deepseek-") {
                payload.remove("enable_thinking");
                payload.insert("thinking".into(), json!({"type":"enabled"}));
            } else if id.starts_with("qwen4-") {
                payload.insert("enable_thinking".into(), json!(true));
            }
            payload.insert("reasoning_effort".into(), json!(level));
        }
        "openai_chat"
            if level == "off"
                && !payload.contains_key("thinking")
                && !payload.contains_key("enable_thinking") =>
        {
            if id.starts_with("deepseek-v4") {
                payload.insert("thinking".into(), json!({"type":"disabled"}));
            } else if spec.provider == "qwen" || spec.provider == "deepseek" {
                payload.insert("enable_thinking".into(), json!(false));
            } else if spec.provider == "google"
                || profile(&spec.protocol, &id).is_some_and(|p| p.levels.iter().any(|v| v == "off"))
            {
                payload.insert("reasoning_effort".into(), json!("none"));
            }
        }
        "openai_chat"
            if level == "on"
                && !payload.contains_key("enable_thinking")
                && spec.provider == "qwen" =>
        {
            payload.insert("enable_thinking".into(), json!(true));
        }
        "gemini" if fixed => {
            payload.insert(
                "thinkingConfig".into(),
                json!({"thinkingLevel":level.to_ascii_uppercase()}),
            );
        }
        "gemini" if matches!(level, "off" | "on") => {
            payload.insert(
                "thinkingConfig".into(),
                json!({"thinkingBudget":if level=="off" {0} else {2048}}),
            );
        }
        "anthropic" if fixed => {
            payload.insert("thinking".into(), json!({"type":"adaptive"}));
            payload.insert("output_config".into(), json!({"effort":level}));
        }
        "anthropic" if level == "on" => {
            payload.insert(
                "thinking".into(),
                json!({"type":"enabled","budget_tokens":2048}),
            );
        }
        "anthropic" => {
            payload.insert("temperature".into(), json!(spec.temperature));
        }
        _ => {}
    }
}

/// 短片旧配置曾把所有 Responses 模型默认设为 off。仅在能力表明确不支持时，
/// 预先选择该表最低档，随请求记录。未知模型、显式强度与小说旧流程保持原样。
pub(crate) fn resolve_film_legacy_switch(spec: &mut EndpointSpec) {
    if spec.protocol == "openai_responses" && spec.thinking == "off" {
        if let Some(p) = profile(&spec.protocol, &spec.model) {
            if !p.levels.iter().any(|s| s == "off") {
                if let Some(lowest) = p.levels.iter().find(|s| explicit(s)) {
                    spec.thinking.clone_from(lowest);
                }
            }
        }
    }
}
