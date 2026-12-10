//! 统一 OpenAI 兼容与分职能多协议模型配置 —— 0600 凭据隔离，兼容 `.env` 与 `prototype/.env`。
//!
//! 关键安全与合并语义：
//! 1. 写入 `desktop_settings.json` 时按 JSON Object 字段级合并，绝不覆盖有声工坊或全局代理配置；
//! 2. `resolve_slot_chain` 优先采用 `role_config` 中用户按职能指定的协议/模型/思考开关，缺省回退 `.env` 槽位链；
//! 3. `asset_review` 槽位若未单独配置，自动优雅复用 `fast` 槽位。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::novel::writing_rules::check_slot_quality_warnings;
use crate::response::{AppError, AppResult};
use crate::security::model_registry::resolve_registry_chain_for_role;
use crate::security::path_policy::SECRET_SETTINGS_FILE;
use crate::security::role_config::{
    default_base_for_protocol, default_thinking_for_role, infer_provider_from_model,
    resolve_role_override,
};

/// 单个上游模型端点的完整调用参数（仅在 Rust 内部流转，禁止序列化到前端）。
#[derive(Debug, Clone)]
pub struct EndpointSpec {
    pub provider: String, pub protocol: String, pub model: String, pub display_label: String,
    pub base_url: String, pub api_key: String, pub thinking: String, pub temperature: f64,
    pub max_tokens_override: Option<u32>, pub timeout_sec: u64, pub extra_body: HashMap<String, Value>,
}

/// 前端提交保存的设置载荷（空字符串或掩码前缀保持既有密钥不变）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct StudioSettingsInput {
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub slot_reasoning: String,
    pub slot_prose: String,
    pub slot_fast: String,
    pub slot_decision: String,
    pub qwen_base_url: String,
    pub qwen_api_key: String,
    pub google_base_url: String,
    pub google_api_key: String,
    pub openai_base_url: String,
    pub openai_api_key: String,
    pub minimax_base_url: String,
    pub minimax_api_key: String,
}

/// 返回给前端展示的脱敏配置快照（不含任何明文密钥）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedSettingsView {
    pub workspace_root: String,
    pub projects_dir: String,
    pub ai_canvas_app_path: String,
    pub llm_base_url: String,
    pub llm_key_configured: bool,
    pub slot_reasoning: String,
    pub slot_prose: String,
    pub slot_fast: String,
    pub slot_decision: String,
    pub qwen_base_url: String,
    pub qwen_key_configured: bool,
    pub google_base_url: String,
    pub google_key_configured: bool,
    pub openai_base_url: String,
    pub openai_key_configured: bool,
    pub minimax_base_url: String,
    pub minimax_key_configured: bool,
    pub quality_warnings: Vec<String>,
}

/// 自动定位 NovelWriter 工作区根目录（优先环境变量，其次向上查找 `projects/`）。
pub fn discover_workspace_root() -> PathBuf {
    if let Ok(explicit) = env::var("NOVELWRITER_WORKSPACE") {
        let p = PathBuf::from(explicit.trim());
        if p.exists() {
            return p;
        }
    }
    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            if ancestor.join("projects").is_dir()
                && (ancestor.join("pyproject.toml").is_file() || ancestor.join("AGENTS.md").is_file())
            {
                return ancestor.to_path_buf();
            }
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let fallback = PathBuf::from(home).join("Documents").join("NovelWriter");
        if fallback.exists() {
            return fallback;
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub(crate) fn load_env_map(workspace_root: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for candidate in [workspace_root.join("prototype").join(".env"), workspace_root.join(".env")] {
        if candidate.is_file() {
            if let Ok(iter) = dotenvy::from_path_iter(&candidate) {
                for item in iter.flatten() {
                    map.insert(item.0, item.1);
                }
            }
        }
    }
    for (k, v) in env::vars() {
        if !v.trim().is_empty() {
            map.insert(k, v);
        }
    }
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    if let Ok(raw) = fs::read_to_string(&settings_file) {
        if let Ok(saved) = serde_json::from_str::<StudioSettingsInput>(&raw) {
            let pairs = [
                ("LLM_BASE_URL", saved.llm_base_url),
                ("LLM_API_KEY", saved.llm_api_key),
                ("SLOT_REASONING", saved.slot_reasoning),
                ("SLOT_PROSE", saved.slot_prose),
                ("SLOT_FAST", saved.slot_fast),
                ("SLOT_DECISION", saved.slot_decision),
                ("QWEN_BASEURL", saved.qwen_base_url),
                ("QWEN_API_KEY", saved.qwen_api_key),
                ("GOOGLE_BASEURL", saved.google_base_url),
                ("GOOGLE_API_KEY", saved.google_api_key),
                ("OPENAI_BASEURL", saved.openai_base_url),
                ("OPENAI_API_KEY", saved.openai_api_key),
                ("MINIMAX_BASE_URL", saved.minimax_base_url),
                ("MINIMAX_API_KEY", saved.minimax_api_key),
            ];
            for (k, v) in pairs {
                let t = v.trim();
                let is_legacy_slot = matches!(k, "SLOT_REASONING" | "SLOT_PROSE" | "SLOT_FAST" | "SLOT_DECISION");
                let env_has_slot = is_legacy_slot && map.get(k).is_some_and(|e| !e.trim().is_empty());
                if !t.is_empty() && !t.starts_with("••••") && !env_has_slot {
                    map.insert(k.to_string(), t.to_string());
                }
            }
        }
    }
    map
}

/// 返回主 OpenAI 兼容网关的 `(base_url, api_key)`（供 `/models` 探测与统一槽位调用）。
pub fn resolve_primary_llm_creds(workspace_root: &Path) -> (String, String) {
    let map = load_env_map(workspace_root);
    let url = map
        .get("LLM_BASE_URL")
        .or_else(|| map.get("LLM_BASEURL"))
        .or_else(|| map.get("OPENAI_BASE_URL"))
        .or_else(|| map.get("OPENAI_BASEURL"))
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .unwrap_or_default();
    let key = map
        .get("LLM_API_KEY")
        .or_else(|| map.get("OPENAI_API_KEY"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    (url, key)
}

/// 读取供前端安全展示的脱敏设置快照。
pub fn read_masked_settings(workspace_root: &Path) -> MaskedSettingsView {
    let env_map = load_env_map(workspace_root);
    let get_or = |keys: &[&str], fallback: &str| -> String {
        for k in keys {
            if let Some(v) = env_map.get(*k) {
                if !v.trim().is_empty() {
                    return v.trim().to_string();
                }
            }
        }
        fallback.to_string()
    };

    let slot_reasoning = get_or(&["SLOT_REASONING", "SLOT_REASONING_MODEL"], "gpt-4.1");
    let slot_prose = get_or(&["SLOT_PROSE", "SLOT_PROSE_MODEL"], "gpt-4.1");
    let quality_warnings = check_slot_quality_warnings(Some(workspace_root), &slot_reasoning, &slot_prose);
    MaskedSettingsView {
        workspace_root: workspace_root.to_string_lossy().into_owned(),
        projects_dir: crate::security::path_policy::resolve_projects_root(workspace_root)
            .to_string_lossy()
            .into_owned(),
        ai_canvas_app_path: crate::security::path_policy::resolve_ai_canvas_app_path(workspace_root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        llm_base_url: get_or(&["LLM_BASE_URL", "LLM_BASEURL"], "https://api.openai.com/v1"),
        llm_key_configured: !get_or(&["LLM_API_KEY"], "").is_empty(),
        slot_reasoning,
        slot_prose,
        slot_fast: get_or(&["SLOT_FAST", "SLOT_FAST_MODEL"], "gpt-4.1-mini"),
        slot_decision: get_or(&["SLOT_DECISION"], ""),
        qwen_base_url: get_or(&["QWEN_BASEURL", "QWEN_BASE_URL"], ""),
        qwen_key_configured: !get_or(&["QWEN_API_KEY"], "").is_empty(),
        google_base_url: get_or(&["GOOGLE_BASEURL", "GOOGLE_BASE_URL"], ""),
        google_key_configured: !get_or(&["GOOGLE_API_KEY"], "").is_empty(),
        openai_base_url: get_or(&["OPENAI_BASEURL", "OPENAI_BASE_URL"], ""),
        openai_key_configured: !get_or(&["OPENAI_API_KEY"], "").is_empty(),
        minimax_base_url: get_or(&["MINIMAX_BASE_URL"], "https://api.minimax.io"),
        minimax_key_configured: !get_or(&["MINIMAX_API_KEY"], "").is_empty(),
        quality_warnings,
    }
}

/// 原子合并持久化用户在界面填写的模型槽位与 API 密钥（保留有声与代理配置，权限锁定 `0600`）。
pub fn save_studio_settings(workspace_root: &Path, incoming: StudioSettingsInput) -> AppResult<MaskedSettingsView> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let mut obj: Map<String, Value> = fs::read_to_string(&settings_file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let set_plain = |m: &mut Map<String, Value>, k: &str, v: &str| {
        if !v.trim().is_empty() {
            m.insert(k.to_string(), Value::String(v.trim().to_string()));
        }
    };
    let set_secret = |m: &mut Map<String, Value>, k: &str, v: &str| {
        let t = v.trim();
        if !t.is_empty() && !t.starts_with("••••") {
            m.insert(k.to_string(), Value::String(t.to_string()));
        }
    };

    let set_slot = |m: &mut Map<String, Value>, k: &str, v: &str| {
        let t = v.trim();
        if t.is_empty() { m.remove(k); } else { m.insert(k.to_string(), Value::String(t.to_string())); }
    };
    set_plain(&mut obj, "llmBaseUrl", &incoming.llm_base_url);
    set_secret(&mut obj, "llmApiKey", &incoming.llm_api_key);
    set_slot(&mut obj, "slotReasoning", &incoming.slot_reasoning);
    set_slot(&mut obj, "slotProse", &incoming.slot_prose);
    set_slot(&mut obj, "slotFast", &incoming.slot_fast);
    set_slot(&mut obj, "slotDecision", &incoming.slot_decision);
    set_plain(&mut obj, "qwenBaseUrl", &incoming.qwen_base_url);
    set_secret(&mut obj, "qwenApiKey", &incoming.qwen_api_key);
    set_plain(&mut obj, "googleBaseUrl", &incoming.google_base_url);
    set_secret(&mut obj, "googleApiKey", &incoming.google_api_key);
    set_plain(&mut obj, "openaiBaseUrl", &incoming.openai_base_url);
    set_secret(&mut obj, "openaiApiKey", &incoming.openai_api_key);
    set_plain(&mut obj, "minimaxBaseUrl", &incoming.minimax_base_url);
    set_secret(&mut obj, "minimaxApiKey", &incoming.minimax_api_key);

    let serialized = serde_json::to_string_pretty(&Value::Object(obj))
        .map_err(|e| AppError::io(format!("序列化配置失败: {e}")))?;
    let tmp = settings_file.with_extension("json.tmp");
    fs::write(&tmp, serialized.as_bytes()).map_err(|e| AppError::io(format!("写入凭据暂存文件失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &settings_file).map_err(|e| AppError::io(format!("原子发布凭据配置失败: {e}")))?;
    Ok(read_masked_settings(workspace_root))
}

/// 提取 MiniMax 语音合成试听所需的 `(base_url, api_key)`。
pub fn get_minimax_creds(workspace_root: &Path) -> Option<(String, String)> {
    let map = load_env_map(workspace_root);
    let key = map.get("MINIMAX_API_KEY")?.trim().to_string();
    if key.is_empty() { return None; }
    let base = map.get("MINIMAX_BASE_URL").map(|s| s.trim().trim_end_matches('/').to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "https://api.minimax.io".to_string());
    Some((base, key))
}

fn vendor_creds(map: &HashMap<String, String>, prov: &str) -> (String, String) {
    let u = prov.to_ascii_uppercase();
    let url = map.get(&format!("{u}_BASEURL")).or_else(|| map.get(&format!("{u}_BASE_URL"))).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_default();
    let key = map.get(&format!("{u}_API_KEY")).map(|s| s.trim().to_string()).unwrap_or_default();
    (url, key)
}

/// 按槽位名（`reasoning` / `prose` / `fast` / `asset_review` / `decision`）解析主备回退调用链。
pub fn resolve_slot_chain(workspace_root: &Path, slot: &str) -> AppResult<Vec<EndpointSpec>> {
    let slot_l = slot.trim().to_ascii_lowercase();
    let slot_u = slot_l.to_ascii_uppercase();
    let map = load_env_map(workspace_root);
    let default_temp = match slot_u.as_str() { "PROSE" => 0.85, "FAST" | "ASSET_REVIEW" => 0.4, "DECISION" => 0.0, _ => 0.7 };
    let temperature = map.get(&format!("SLOT_{slot_u}_TEMPERATURE")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(default_temp);
    let timeout_sec = map.get(&format!("SLOT_{slot_u}_TIMEOUT_SEC")).and_then(|s| s.parse::<f64>().ok()).map(|v| v.max(15.0) as u64).unwrap_or(if slot_u == "DECISION" { 45 } else { 180 });
    let extra_body: HashMap<String, Value> = map.get(&format!("SLOT_{slot_u}_EXTRA_BODY_JSON")).and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or_default();
    let uni_url = map.get("LLM_BASE_URL").or_else(|| map.get("LLM_BASEURL")).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_default();
    let uni_key = map.get("LLM_API_KEY").map(|s| s.trim().to_string()).unwrap_or_default();

    let mut chain = resolve_registry_chain_for_role(workspace_root, &slot_l, temperature, timeout_sec);
    let role_override = resolve_role_override(workspace_root, &slot_l);
    let effective_thinking = role_override.as_ref().map(|o| o.thinking.clone()).unwrap_or_else(|| default_thinking_for_role(&slot_l).to_string());

    if chain.is_empty() {
        if let Some(ov) = role_override.as_ref().filter(|o| !o.model.is_empty()) {
            let prov = infer_provider_from_model(&ov.model).to_string();
            let (v_url, v_key) = vendor_creds(&map, &prov);
            let base_url = if !ov.base_url.is_empty() { ov.base_url.clone() } else if !v_url.is_empty() && !v_key.is_empty() { v_url } else if !uni_url.is_empty() { uni_url.clone() } else { default_base_for_protocol(&ov.protocol).to_string() };
            let api_key = if !ov.api_key.is_empty() { ov.api_key.clone() } else if !v_key.is_empty() { v_key } else { uni_key.clone() };
            if !base_url.is_empty() && !api_key.is_empty() {
                chain.push(EndpointSpec { provider: prov, protocol: ov.protocol.clone(), model: ov.model.clone(), display_label: ov.model.clone(), base_url, api_key, thinking: ov.thinking.clone(), temperature, max_tokens_override: None, timeout_sec, extra_body: extra_body.clone() });
            }
        }
    }

    let fb = if slot_u == "ASSET_REVIEW" && chain.is_empty() { "FAST" } else { slot_u.as_str() };
    let default_spec = match fb { "PROSE" | "REASONING" => "gpt-4.1", "FAST" => "gpt-4.1-mini", "DECISION" => "", _ => "gpt-4.1" };
    let raw_spec = map.get(&format!("SLOT_{fb}")).or_else(|| map.get(&format!("SLOT_{fb}_MODEL"))).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| default_spec.to_string());

    if chain.is_empty() {
        for item in raw_spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (has_prefix, prov, model) = if let Some((p, m)) = item.split_once(':') { (true, p.trim().to_ascii_lowercase(), m.trim().to_string()) } else { (false, infer_provider_from_model(item).to_string(), item.to_string()) };
            let (v_url, v_key) = vendor_creds(&map, &prov);
            let (mut base_url, mut api_key) = if !has_prefix && !uni_url.is_empty() && !uni_key.is_empty() { (uni_url.clone(), uni_key.clone()) } else { (v_url, v_key) };
            if base_url.is_empty() { base_url = map.get(&format!("SLOT_{fb}_BASE_URL")).or_else(|| map.get("SLOT_DEFAULT_BASE_URL")).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_else(|| uni_url.clone()); }
            if api_key.is_empty() { api_key = map.get(&format!("SLOT_{fb}_API_KEY")).or_else(|| map.get("SLOT_DEFAULT_API_KEY")).map(|s| s.trim().to_string()).unwrap_or_else(|| uni_key.clone()); }
            let protocol = role_override.as_ref().filter(|o| o.model.is_empty()).map(|o| o.protocol.clone()).unwrap_or_else(|| "openai_chat".to_string());
            if !base_url.is_empty() && !api_key.is_empty() && !model.is_empty() && !chain.iter().any(|c| c.model == model && c.base_url == base_url) {
                chain.push(EndpointSpec { provider: prov, protocol, display_label: model.clone(), model, base_url, api_key, thinking: effective_thinking.clone(), temperature, max_tokens_override: None, timeout_sec, extra_body: extra_body.clone() });
            }
        }
    }
    if chain.is_empty() {
        return Err(AppError::creds(format!("槽位 [{slot_u}] 未检测到可用 API 密钥（spec={raw_spec}），请在右上角「设置 → 模型中心」或 .env 中配置。")));
    }
    Ok(chain)
}

/// 解析某职能当前实际生效的模型链摘要、来源、首跳网关与密钥状态（供设置面板直连展示实况）。
pub fn describe_effective_role(workspace_root: &Path, role: &str) -> (String, String, String, bool) {
    let key = role.trim().to_ascii_lowercase();
    let has_registry = !resolve_registry_chain_for_role(workspace_root, &key, 0.7, 180).is_empty();
    let has_ui_override = resolve_role_override(workspace_root, &key).is_some_and(|o| !o.model.is_empty());
    match resolve_slot_chain(workspace_root, &key) {
        Ok(chain) if !chain.is_empty() => {
            let label = chain.iter().map(|s| s.display_label.clone()).collect::<Vec<_>>().join(" → ");
            let base = chain[0].base_url.clone();
            let source = if has_registry { "模型中心" } else if has_ui_override { "旧版覆盖" } else if key == "asset_review" { "复用③高速槽" } else if workspace_root.join(".env").is_file() { ".env" } else if workspace_root.join("prototype").join(".env").is_file() { "prototype/.env" } else { "默认网关" };
            (label, source.to_string(), base, true)
        }
        _ => (String::new(), "未配置密钥".to_string(), String::new(), false),
    }
}
