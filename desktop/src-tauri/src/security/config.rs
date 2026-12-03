//! 统一 OpenAI 兼容模型配置与本地凭据隔离 —— API Key 仅驻留 Rust 侧，Renderer 只读脱敏状态。
//!
//! 关键安全不变量（对齐 AI-Canvas-tauri `secret_store.rs`）：
//! 1. 优先支持标准 OpenAI 兼容三元组（`LLM_BASE_URL` + `LLM_API_KEY` + 槽位模型名），同时 100% 兼容多厂商分流；
//! 2. 写入 `desktop_settings.json` 时原子替换并收紧为 `0600` 权限，前端永不接触明文密钥；
//! 3. 自动兼容工作区 `.env` 与 `prototype/.env`，与 Python CLI 零配置互通。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::novel::writing_rules::check_slot_quality_warnings;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::SECRET_SETTINGS_FILE;

/// 单个上游模型端点的完整调用参数（仅在 Rust 内部流转，禁止序列化到前端）。
#[derive(Debug, Clone)]
pub struct EndpointSpec {
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub temperature: f64,
    pub timeout_sec: u64,
    pub extra_body: HashMap<String, Value>,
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

fn load_env_map(workspace_root: &Path) -> HashMap<String, String> {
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
                if !t.is_empty() && !t.starts_with("••••") {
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
        projects_dir: workspace_root.join("projects").to_string_lossy().into_owned(),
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

/// 原子持久化用户在界面填写的模型槽位与 API 密钥（Unix 权限锁定为 `0600`）。
pub fn save_studio_settings(workspace_root: &Path, incoming: StudioSettingsInput) -> AppResult<MaskedSettingsView> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let mut merged = fs::read_to_string(&settings_file)
        .ok()
        .and_then(|s| serde_json::from_str::<StudioSettingsInput>(&s).ok())
        .unwrap_or_default();

    let update_secret = |dst: &mut String, src: &str| {
        let t = src.trim();
        if !t.is_empty() && !t.starts_with("••••") {
            *dst = t.to_string();
        }
    };
    let update_plain = |dst: &mut String, src: &str| {
        let t = src.trim();
        if !t.is_empty() {
            *dst = t.to_string();
        }
    };
    update_plain(&mut merged.llm_base_url, &incoming.llm_base_url);
    update_secret(&mut merged.llm_api_key, &incoming.llm_api_key);
    update_plain(&mut merged.slot_reasoning, &incoming.slot_reasoning);
    update_plain(&mut merged.slot_prose, &incoming.slot_prose);
    update_plain(&mut merged.slot_fast, &incoming.slot_fast);
    merged.slot_decision = incoming.slot_decision.trim().to_string();
    update_plain(&mut merged.qwen_base_url, &incoming.qwen_base_url);
    update_secret(&mut merged.qwen_api_key, &incoming.qwen_api_key);
    update_plain(&mut merged.google_base_url, &incoming.google_base_url);
    update_secret(&mut merged.google_api_key, &incoming.google_api_key);
    update_plain(&mut merged.openai_base_url, &incoming.openai_base_url);
    update_secret(&mut merged.openai_api_key, &incoming.openai_api_key);
    update_plain(&mut merged.minimax_base_url, &incoming.minimax_base_url);
    update_secret(&mut merged.minimax_api_key, &incoming.minimax_api_key);

    let serialized = serde_json::to_string_pretty(&merged).map_err(|e| AppError::io(format!("序列化配置失败: {e}")))?;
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
    if key.is_empty() {
        return None;
    }
    let base = map
        .get("MINIMAX_BASE_URL")
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.minimax.io".to_string());
    Some((base, key))
}

/// 按槽位名（`reasoning` / `prose` / `fast` / `decision`）解析主备回退调用链。
pub fn resolve_slot_chain(workspace_root: &Path, slot: &str) -> AppResult<Vec<EndpointSpec>> {
    let map = load_env_map(workspace_root);
    let slot_u = slot.to_ascii_uppercase();
    let default_temp = match slot_u.as_str() {
        "PROSE" => 0.85,
        "FAST" => 0.4,
        "DECISION" => 0.0,
        _ => 0.7,
    };
    let temperature = map.get(&format!("SLOT_{slot_u}_TEMPERATURE")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(default_temp);
    let timeout_sec = map.get(&format!("SLOT_{slot_u}_TIMEOUT_SEC")).and_then(|s| s.parse::<f64>().ok()).map(|v| v.max(15.0) as u64).unwrap_or(if slot_u == "DECISION" { 45 } else { 180 });
    let extra_body: HashMap<String, Value> = map.get(&format!("SLOT_{slot_u}_EXTRA_BODY_JSON")).and_then(|raw| serde_json::from_str(raw).ok()).unwrap_or_default();

    let default_spec = match slot_u.as_str() {
        "PROSE" | "REASONING" => "gpt-4.1",
        "FAST" => "gpt-4.1-mini",
        "DECISION" => "",
        _ => "gpt-4.1",
    };
    let raw_spec = map
        .get(&format!("SLOT_{slot_u}"))
        .or_else(|| map.get(&format!("SLOT_{slot_u}_MODEL")))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_spec.to_string());

    let uni_url = map.get("LLM_BASE_URL").or_else(|| map.get("LLM_BASEURL")).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_default();
    let uni_key = map.get("LLM_API_KEY").map(|s| s.trim().to_string()).unwrap_or_default();
    let mut chain = Vec::new();
    for item in raw_spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (has_prefix, prov, model) = if let Some((p, m)) = item.split_once(':') {
            (true, p.trim().to_ascii_lowercase(), m.trim().to_string())
        } else {
            let low = item.to_ascii_lowercase();
            let p = if low.contains("gemini") { "google" } else if low.starts_with("gpt-") || low.starts_with("o1") || low.starts_with("o3") || low.starts_with("o4") { "openai" } else if low.contains("deepseek") { "deepseek" } else if low.contains("qwen") { "qwen" } else { "llm" };
            (false, p.to_string(), item.to_string())
        };
        let prov_u = prov.to_ascii_uppercase();
        let vendor_url = map.get(&format!("{prov_u}_BASEURL")).or_else(|| map.get(&format!("{prov_u}_BASE_URL"))).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_default();
        let vendor_key = map.get(&format!("{prov_u}_API_KEY")).map(|s| s.trim().to_string()).unwrap_or_default();
        let (mut base_url, mut api_key) = if !has_prefix && !uni_url.is_empty() && !uni_key.is_empty() {
            (uni_url.clone(), uni_key.clone())
        } else {
            (vendor_url, vendor_key)
        };
        if base_url.is_empty() {
            base_url = map.get(&format!("SLOT_{slot_u}_BASE_URL")).or_else(|| map.get("SLOT_DEFAULT_BASE_URL")).map(|s| s.trim().trim_end_matches('/').to_string()).unwrap_or_else(|| uni_url.clone());
        }
        if api_key.is_empty() {
            api_key = map.get(&format!("SLOT_{slot_u}_API_KEY")).or_else(|| map.get("SLOT_DEFAULT_API_KEY")).map(|s| s.trim().to_string()).unwrap_or_else(|| uni_key.clone());
        }
        if !base_url.is_empty() && !api_key.is_empty() && !model.is_empty() {
            chain.push(EndpointSpec { provider: prov, model, base_url, api_key, temperature, timeout_sec, extra_body: extra_body.clone() });
        }
    }

    if chain.is_empty() {
        return Err(AppError::creds(format!(
            "槽位 [{slot_u}] 未检测到可用 API 密钥（spec={raw_spec}），请在右上角「模型与密钥」或 .env 中配置 Base URL 与 API Key。"
        )));
    }
    Ok(chain)
}
