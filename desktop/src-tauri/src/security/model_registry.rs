//! 可复用多接入源与模型池注册表（API 服务商连接池 + 模型配置库 + 职能绑定）。
//!
//! 设计不变量：
//! 1. 所有 API Key 仅保存在 `0600` 权限的 `desktop_settings.json` 中，前端永不接收明文；
//! 2. 单个接入源（协议 + Base URL + API Key）可被任意多个模型条目复用，单个模型可被任意多个职能复用；
//! 3. 模型别名 `alias` 为可选项，留空时自动回退显示 `model_id`；
//! 4. 完整兼容历史 `roleConfigs` 与工作区 `.env` / `prototype/.env`。

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::response::{AppError, AppResult};
use crate::security::config::{describe_effective_role, EndpointSpec};
use crate::security::model_registry_env::resolve_workspace_env_path;
use crate::security::path_policy::SECRET_SETTINGS_FILE;
use crate::security::role_config::{
    default_base_for_protocol, infer_provider_from_model, normalize_protocol, normalize_thinking,
};

pub const MODEL_ROLE_IDS: &[&str] = &["prose", "reasoning", "fast", "asset_review", "decision"];
pub const REUSE_PROSE_SENTINEL: &str = "__reuse_prose__";

/// 前端提交的单个 API 接入源（密钥留空或 `••••` 前缀时保留已存密钥）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ApiProviderInput {
    pub id: String, pub name: String, pub protocol: String, pub base_url: String, pub api_key: String,
    #[serde(default)]
    pub fetched_models: Vec<String>,
}

/// 返回前端的脱敏接入源视图。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MaskedApiProviderView {
    pub id: String, pub name: String, pub protocol: String, pub base_url: String,
    pub key_configured: bool, pub key_masked: String, pub fetched_models: Vec<String>,
}

/// 可复用的单个模型配置条目（挂载于某接入源下，`alias` 留空则默认显示 `model_id`）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelProfile {
    pub id: String, pub provider_id: String, pub model_id: String, pub alias: String,
    pub thinking: String, pub max_tokens: Option<u32>, pub temperature: Option<f64>, pub timeout_sec: Option<u64>,
}

/// 单个职能的模型绑定（主模型 + 可选备用模型 + 职能级思考覆盖；支持 `__reuse_prose__` 复用主力模型）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleBinding {
    pub primary_model_id: String,
    pub fallback_model_id: String,
    pub thinking_override: String,
}

/// 前端保存模型中心的完整载荷。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelRegistryInput {
    pub providers: Vec<ApiProviderInput>,
    pub models: Vec<ModelProfile>,
    pub bindings: HashMap<String, RoleBinding>,
}

/// 单职能实际生效摘要（含最终解析链路、来源与就绪状态）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct EffectiveRoleStatus {
    pub effective_model: String, pub effective_source: String, pub effective_base_url: String, pub ready: bool,
}

/// 返回前端的模型中心脱敏视图。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MaskedModelRegistryView {
    pub providers: Vec<MaskedApiProviderView>,
    pub models: Vec<ModelProfile>,
    pub bindings: HashMap<String, RoleBinding>,
    pub effective_roles: HashMap<String, EffectiveRoleStatus>,
    pub env_file_path: String,
    pub env_file_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct StoredRegistry {
    pub providers: Vec<ApiProviderInput>,
    pub models: Vec<ModelProfile>,
    pub bindings: HashMap<String, RoleBinding>,
}

pub(crate) fn read_root_settings(workspace_root: &Path) -> Map<String, Value> {
    let path = workspace_root.join(SECRET_SETTINGS_FILE);
    fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

pub(crate) fn write_root_settings(workspace_root: &Path, obj: &Map<String, Value>) -> AppResult<()> {
    let path = workspace_root.join(SECRET_SETTINGS_FILE);
    let data = serde_json::to_string_pretty(&Value::Object(obj.clone())).map_err(|e| AppError::io(format!("序列化配置失败: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data.as_bytes()).map_err(|e| AppError::io(format!("写入暂存配置失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path).map_err(|e| AppError::io(format!("发布模型配置失败: {e}")))
}

pub(crate) fn load_stored_registry(workspace_root: &Path) -> StoredRegistry {
    read_root_settings(workspace_root).get("modelRegistry").and_then(|v| serde_json::from_value::<StoredRegistry>(v.clone()).ok()).unwrap_or_default()
}

fn mask_key(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() { return String::new(); }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() <= 8 { "••••••••".into() } else { format!("••••{}", chars[chars.len() - 4..].iter().collect::<String>()) }
}

/// 按接入源 ID 查找其 `(protocol, base_url, api_key)`（供 Rust 侧探测模型，不暴露密钥给前端）。
pub fn resolve_provider_creds_by_id(workspace_root: &Path, provider_id: &str) -> Option<(String, String, String)> {
    let p = load_stored_registry(workspace_root).providers.into_iter().find(|x| x.id == provider_id)?;
    let proto = normalize_protocol(&p.protocol);
    let b = p.base_url.trim().trim_end_matches('/');
    let base = if b.is_empty() { default_base_for_protocol(&proto).to_string() } else { b.to_string() };
    Some((proto, base, p.api_key.trim().to_string()))
}

fn build_endpoint(model: &ModelProfile, provider: &ApiProviderInput, role: &str, thinking_override: &str, backup: bool, default_temp: f64, default_timeout: u64) -> Option<EndpointSpec> {
    let (mid, key) = (model.model_id.trim(), provider.api_key.trim());
    if mid.is_empty() || key.is_empty() { return None; }
    let proto = normalize_protocol(&provider.protocol);
    let b = provider.base_url.trim().trim_end_matches('/');
    let base = if b.is_empty() { default_base_for_protocol(&proto).to_string() } else { b.to_string() };
    let label = if model.alias.trim().is_empty() { mid.to_string() } else { format!("{} ({mid})", model.alias.trim()) };
    let raw_think = match thinking_override.trim().to_ascii_lowercase().as_str() {
        "off" | "on" | "auto" => thinking_override.trim(),
        v if super::thinking::explicit(v) && (!backup || super::thinking::validate(&proto, mid, v).is_ok()) => thinking_override.trim(),
        _ => model.thinking.as_str(),
    };
    Some(EndpointSpec {
        provider: infer_provider_from_model(mid).to_string(),
        protocol: proto,
        model: mid.to_string(),
        display_label: label,
        base_url: base,
        api_key: key.to_string(),
        thinking: normalize_thinking(raw_think, role),
        temperature: model.temperature.unwrap_or(default_temp),
        max_tokens_override: model.max_tokens.filter(|v| *v >= 256),
        timeout_sec: model.timeout_sec.filter(|v| *v >= 15).unwrap_or(default_timeout),
        extra_body: HashMap::new(),
    })
}

/// 按职能解析模型中心绑定链（支持 `primary` + `fallback` 与 `__reuse_prose__` 复用主力模型）。
pub fn resolve_registry_chain_for_role(workspace_root: &Path, role: &str, default_temp: f64, default_timeout: u64) -> Vec<EndpointSpec> {
    let reg = load_stored_registry(workspace_root);
    if reg.providers.is_empty() || reg.models.is_empty() { return Vec::new(); }
    let prov_map: HashMap<&str, &ApiProviderInput> = reg.providers.iter().map(|p| (p.id.as_str(), p)).collect();
    let mod_map: HashMap<&str, &ModelProfile> = reg.models.iter().map(|m| (m.id.as_str(), m)).collect();
    let role_l = role.trim().to_ascii_lowercase();
    let binding = reg.bindings.get(&role_l);

    let prose_id = reg.bindings.get("prose").map(|b| b.primary_model_id.trim().to_string()).filter(|s| !s.is_empty() && s != REUSE_PROSE_SENTINEL);
    let resolve_id = |raw_id: &str, allow_auto_reuse: bool| -> Option<String> {
        let t = raw_id.trim();
        if t == REUSE_PROSE_SENTINEL || (allow_auto_reuse && t.is_empty() && matches!(role_l.as_str(), "reasoning" | "fast" | "asset_review")) {
            prose_id.clone()
        } else if !t.is_empty() {
            Some(t.to_string())
        } else {
            None
        }
    };

    let mut out = Vec::new();
    let primary_ref = binding.map(|b| b.primary_model_id.as_str()).unwrap_or("");
    let think_ov = binding.map(|b| b.thinking_override.as_str()).unwrap_or("inherit");
    let fallback = binding.map(|b| b.fallback_model_id.as_str()).unwrap_or("");
    for (backup, id_opt) in [(false, resolve_id(primary_ref, true)), (true, resolve_id(fallback, false))] {
        if let Some(mid) = id_opt {
            if let Some(ep) = mod_map.get(mid.as_str()).and_then(|m| prov_map.get(m.provider_id.as_str()).and_then(|p| build_endpoint(m, p, &role_l, think_ov, backup, default_temp, default_timeout))) {
                if !out.iter().any(|x: &EndpointSpec| x.model == ep.model && x.base_url == ep.base_url) { out.push(ep); }
            }
        }
    }
    out
}

/// 读取模型中心脱敏视图（含 5 大职能当前真实生效链与 `.env` 路径）。
pub fn read_masked_model_registry(workspace_root: &Path) -> MaskedModelRegistryView {
    let reg = load_stored_registry(workspace_root);
    let providers = reg.providers.into_iter().map(|p| MaskedApiProviderView {
        id: p.id, name: p.name, protocol: normalize_protocol(&p.protocol),
        base_url: p.base_url, key_configured: !p.api_key.trim().is_empty(),
        key_masked: mask_key(&p.api_key), fetched_models: p.fetched_models,
    }).collect();
    let mut bindings = HashMap::new();
    let mut effective_roles = HashMap::new();
    for &r in MODEL_ROLE_IDS {
        bindings.insert(r.to_string(), reg.bindings.get(r).cloned().unwrap_or_default());
        let (em, es, eb, ok) = describe_effective_role(workspace_root, r);
        effective_roles.insert(r.to_string(), EffectiveRoleStatus { effective_model: em, effective_source: es, effective_base_url: eb, ready: ok });
    }
    let env_p = resolve_workspace_env_path(workspace_root);
    MaskedModelRegistryView {
        providers, models: reg.models, bindings, effective_roles,
        env_file_exists: env_p.is_file(),
        env_file_path: env_p.to_string_lossy().into_owned(),
    }
}

/// 保存模型中心配置（保留未重新输入的既有 Provider API Key）。
pub fn save_model_registry(workspace_root: &Path, incoming: ModelRegistryInput) -> AppResult<MaskedModelRegistryView> {
    let prev_keys: HashMap<String, String> = load_stored_registry(workspace_root).providers.into_iter().map(|p| (p.id, p.api_key)).collect();
    let mut clean_providers = Vec::new();
    for (i, mut p) in incoming.providers.into_iter().enumerate() {
        p.id = p.id.trim().to_string();
        if p.id.is_empty() { p.id = format!("prov-{}", i + 1); }
        p.name = p.name.trim().to_string();
        if p.name.is_empty() { p.name = format!("接入源 {}", i + 1); }
        p.protocol = normalize_protocol(&p.protocol);
        p.base_url = p.base_url.trim().trim_end_matches('/').to_string();
        let raw_k = p.api_key.trim().to_string();
        p.api_key = if raw_k.is_empty() || raw_k.starts_with("••••") { prev_keys.get(&p.id).cloned().unwrap_or_default() } else { raw_k };
        clean_providers.push(p);
    }
    let valid_pids: HashSet<String> = clean_providers.iter().map(|p| p.id.clone()).collect();
    let mut clean_models = Vec::new();
    for (i, mut m) in incoming.models.into_iter().enumerate() {
        m.id = m.id.trim().to_string();
        if m.id.is_empty() { m.id = format!("model-{}", i + 1); }
        m.model_id = m.model_id.trim().to_string();
        m.alias = m.alias.trim().to_string();
        m.thinking = normalize_thinking(&m.thinking, "prose");
        if !m.model_id.is_empty() && valid_pids.contains(&m.provider_id) { clean_models.push(m); }
    }
    let mut clean_bindings = HashMap::new();
    for &r in MODEL_ROLE_IDS {
        let b = incoming.bindings.get(r).cloned().unwrap_or_default();
        let tov = match b.thinking_override.trim().to_ascii_lowercase().as_str() {
            v if matches!(v,"off"|"auto"|"on") || super::thinking::explicit(v) => v.to_string(),
            _ => "inherit".to_string(),
        };
        clean_bindings.insert(r.to_string(), RoleBinding { primary_model_id: b.primary_model_id.trim().to_string(), fallback_model_id: b.fallback_model_id.trim().to_string(), thinking_override: tov });
    }
    super::thinking::check_registry(&clean_providers, &clean_models, &mut clean_bindings)?;
    let mut root_obj = read_root_settings(workspace_root);
    root_obj.insert("modelRegistry".into(), json!(StoredRegistry { providers: clean_providers, models: clean_models, bindings: clean_bindings }));
    write_root_settings(workspace_root, &root_obj)?;
    Ok(read_masked_model_registry(workspace_root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_reuse_alias_and_key_preservation() {
        let dir = std::env::temp_dir().join(format!("nw-reg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let saved = save_model_registry(&dir, ModelRegistryInput {
            providers: vec![ApiProviderInput { id: "p1".into(), name: "中转A".into(), protocol: "openai_responses".into(), base_url: "https://relay.example.com/v1/".into(), api_key: "sk-secret-123456".into(), fetched_models: vec!["gpt-sol".into()] }],
            models: vec![
                ModelProfile { id: "m1".into(), provider_id: "p1".into(), model_id: "gpt-sol".into(), alias: "".into(), thinking: "off".into(), max_tokens: Some(8192), temperature: Some(0.6), timeout_sec: Some(120) },
                ModelProfile { id: "m2".into(), provider_id: "p1".into(), model_id: "judge-1".into(), alias: "盲审官".into(), thinking: "off".into(), max_tokens: Some(2048), temperature: Some(0.0), timeout_sec: Some(45) },
            ],
            bindings: HashMap::from([
                ("prose".into(), RoleBinding { primary_model_id: "m1".into(), fallback_model_id: String::new(), thinking_override: "off".into() }),
                ("reasoning".into(), RoleBinding { primary_model_id: REUSE_PROSE_SENTINEL.into(), fallback_model_id: "m2".into(), thinking_override: "on".into() }),
                ("decision".into(), RoleBinding { primary_model_id: "m2".into(), fallback_model_id: String::new(), thinking_override: "inherit".into() }),
            ]),
        }).unwrap();
        assert!(saved.providers[0].key_configured && saved.providers[0].key_masked.ends_with("3456"));
        let _ = save_model_registry(&dir, ModelRegistryInput {
            providers: vec![ApiProviderInput { id: "p1".into(), name: "中转A".into(), protocol: "openai_responses".into(), base_url: "https://relay.example.com/v1".into(), api_key: "••••3456".into(), fetched_models: vec![] }],
            models: saved.models.clone(), bindings: saved.bindings.clone(),
        }).unwrap();
        let chain = resolve_registry_chain_for_role(&dir, "reasoning", 0.7, 180);
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0].display_label, "gpt-sol");
        assert_eq!(chain[0].thinking, "on");
        assert_eq!(chain[0].max_tokens_override, Some(8192));
        assert_eq!(chain[0].temperature, 0.6);
        assert_eq!(chain[0].api_key, "sk-secret-123456");
        assert_eq!(chain[1].display_label, "盲审官 (judge-1)");
        let prose_chain = resolve_registry_chain_for_role(&dir, "prose", 0.85, 180);
        assert_eq!(prose_chain[0].thinking, "off");
        let _ = fs::remove_dir_all(&dir);
    }
}
