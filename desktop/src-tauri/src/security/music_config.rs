//! 云端（用户自由新增）与本地部署音乐引擎配置及连接/模型探测（0600 隔离存储）。
//!
//! 设计原则：
//! 1. 云端连接完全由用户自主增删（任意官服或中转 Base URL + API Key + 测试连接拉取模型或手填模型 ID）；
//! 2. 本地部署音乐独立分区（ACE-Step 1.5 / YuE / DiffRhythm / HeartMuLa / 自定义本地 HTTP 服务），绝不内嵌模型权重。

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

use crate::response::{AppError, AppResult};
use crate::security::path_policy::SECRET_SETTINGS_FILE;
use crate::security::role_config::build_routed_http_client;

/// 前端提交的单个云端音乐连接（`apiKey` 留空或掩码前缀时保持原值不变）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicCloudEndpointInput {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub cached_models: Vec<String>,
}

/// 返回前端展示的脱敏云端音乐连接。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedMusicCloudEndpoint {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key_configured: bool,
    pub model: String,
    pub cached_models: Vec<String>,
}

/// 仅驻留 Rust 内部的完整云端连接。
#[derive(Debug, Clone)]
pub struct ResolvedMusicCloudEndpoint {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

/// 前端提交的本地部署音乐引擎配置。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalMusicSettingsInput {
    pub enabled: bool,
    pub engine: String,
    pub server_url: String,
    pub api_key: String,
    pub model: String,
}

/// 返回前端展示的脱敏本地音乐配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedLocalMusicSettings {
    pub enabled: bool,
    pub engine: String,
    pub server_url: String,
    pub api_key_configured: bool,
    pub model: String,
}

/// 仅驻留 Rust 内部的完整本地音乐配置。
#[derive(Debug, Clone)]
pub struct ResolvedLocalMusicSettings {
    pub enabled: bool,
    pub engine: String,
    pub server_url: String,
    pub api_key: String,
    pub model: String,
}

/// 前端提交的完整音乐引擎配置包。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicSettingsInput {
    pub cloud_endpoints: Vec<MusicCloudEndpointInput>,
    pub local: LocalMusicSettingsInput,
}

/// 返回前端的完整脱敏音乐引擎配置视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedMusicSettings {
    pub cloud_endpoints: Vec<MaskedMusicCloudEndpoint>,
    pub local: MaskedLocalMusicSettings,
    pub google_ai_studio_key_configured: bool,
}

/// 连接测试与模型探测结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicEndpointProbeResult {
    pub reachable: bool,
    pub summary: String,
    pub models: Vec<String>,
}

fn read_root_obj(workspace_root: &Path) -> Map<String, Value> {
    fs::read_to_string(workspace_root.join(SECRET_SETTINGS_FILE))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_root_obj(workspace_root: &Path, obj: &Map<String, Value>) -> AppResult<()> {
    let file = workspace_root.join(SECRET_SETTINGS_FILE);
    let content = serde_json::to_string_pretty(&Value::Object(obj.clone()))
        .map_err(|e| AppError::io(format!("序列化音乐配置失败: {e}")))?;
    fs::write(&file, content).map_err(|e| AppError::io(format!("写入音乐配置失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn is_new_secret(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty() && !t.starts_with("••••")
}

/// 读取脱敏后的云端 + 本地音乐引擎配置。
pub fn load_masked_music_settings(workspace_root: &Path) -> MaskedMusicSettings {
    let root = read_root_obj(workspace_root);
    let cloud_endpoints = root
        .get("MUSIC_CLOUD_ENDPOINTS")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let id = v.get("id")?.as_str()?.trim().to_string();
                    if id.is_empty() { return None; }
                    Some(MaskedMusicCloudEndpoint {
                        id,
                        name: v.get("name").and_then(Value::as_str).unwrap_or("音乐连接").to_string(),
                        protocol: v.get("protocol").and_then(Value::as_str).unwrap_or("auto").to_string(),
                        base_url: v.get("base_url").and_then(Value::as_str).unwrap_or("").to_string(),
                        api_key_configured: !v.get("api_key").and_then(Value::as_str).unwrap_or("").trim().is_empty(),
                        model: v.get("model").and_then(Value::as_str).unwrap_or("").to_string(),
                        cached_models: v.get("cached_models").and_then(Value::as_array)
                            .map(|m| m.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let loc = root.get("MUSIC_LOCAL_ENGINE");
    let local = MaskedLocalMusicSettings {
        enabled: loc.and_then(|v| v.get("enabled")).and_then(Value::as_bool).unwrap_or(false),
        engine: loc.and_then(|v| v.get("engine")).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("ace_step").to_string(),
        server_url: loc.and_then(|v| v.get("server_url")).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("http://127.0.0.1:8001").to_string(),
        api_key_configured: !loc.and_then(|v| v.get("api_key")).and_then(Value::as_str).unwrap_or("").trim().is_empty(),
        model: loc.and_then(|v| v.get("model")).and_then(Value::as_str).unwrap_or("").to_string(),
    };
    let google_ai_studio_key_configured =
        crate::drama::music_lyria_pack::resolve_google_ai_studio_api_key(workspace_root).is_some();
    MaskedMusicSettings { cloud_endpoints, local, google_ai_studio_key_configured }
}

/// 保存音乐引擎配置（保留既有未覆盖密钥，写入 `0600` 凭据仓）。
pub fn save_music_settings(workspace_root: &Path, input: &MusicSettingsInput) -> AppResult<MaskedMusicSettings> {
    let mut root = read_root_obj(workspace_root);
    let existing_keys: std::collections::HashMap<String, String> = root
        .get("MUSIC_CLOUD_ENDPOINTS")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| Some((v.get("id")?.as_str()?.to_string(), v.get("api_key")?.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let saved_cloud: Vec<Value> = input
        .cloud_endpoints
        .iter()
        .enumerate()
        .map(|(idx, ep)| {
            let id = if ep.id.trim().is_empty() { format!("music-cloud-{}", idx + 1) } else { ep.id.trim().to_string() };
            let key = if is_new_secret(&ep.api_key) {
                ep.api_key.trim().to_string()
            } else {
                existing_keys.get(&id).cloned().unwrap_or_default()
            };
            json!({
                "id": id,
                "name": if ep.name.trim().is_empty() { format!("音乐连接 {}", idx + 1) } else { ep.name.trim().to_string() },
                "protocol": if ep.protocol.trim().is_empty() { "auto" } else { ep.protocol.trim() },
                "base_url": ep.base_url.trim().trim_end_matches('/'),
                "api_key": key,
                "model": ep.model.trim(),
                "cached_models": ep.cached_models,
            })
        })
        .collect();
    root.insert("MUSIC_CLOUD_ENDPOINTS".into(), Value::Array(saved_cloud));

    let prev_local_key = root
        .get("MUSIC_LOCAL_ENGINE")
        .and_then(|v| v.get("api_key"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let local_key = if is_new_secret(&input.local.api_key) {
        input.local.api_key.trim().to_string()
    } else {
        prev_local_key
    };
    root.insert(
        "MUSIC_LOCAL_ENGINE".into(),
        json!({
            "enabled": input.local.enabled,
            "engine": if input.local.engine.trim().is_empty() { "ace_step" } else { input.local.engine.trim() },
            "server_url": input.local.server_url.trim().trim_end_matches('/'),
            "api_key": local_key,
            "model": input.local.model.trim(),
        }),
    );

    write_root_obj(workspace_root, &root)?;
    Ok(load_masked_music_settings(workspace_root))
}

/// 按 ID 解析完整云端连接（含真实 API Key，仅 Rust 内部使用）。
pub fn resolve_cloud_music_endpoint(workspace_root: &Path, endpoint_id: &str) -> AppResult<ResolvedMusicCloudEndpoint> {
    let root = read_root_obj(workspace_root);
    let found = root
        .get("MUSIC_CLOUD_ENDPOINTS")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|v| v.get("id").and_then(Value::as_str) == Some(endpoint_id)));
    let Some(v) = found else {
        return Err(AppError::not_found(format!("未找到音乐连接 '{endpoint_id}'，请先在设置中保存")));
    };
    Ok(ResolvedMusicCloudEndpoint {
        id: endpoint_id.to_string(),
        name: v.get("name").and_then(Value::as_str).unwrap_or("音乐连接").to_string(),
        protocol: v.get("protocol").and_then(Value::as_str).unwrap_or("auto").to_string(),
        base_url: v.get("base_url").and_then(Value::as_str).unwrap_or("").trim().trim_end_matches('/').to_string(),
        api_key: v.get("api_key").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        model: v.get("model").and_then(Value::as_str).unwrap_or("").trim().to_string(),
    })
}

/// 解析完整本地音乐引擎配置。
pub fn resolve_local_music_config(workspace_root: &Path) -> ResolvedLocalMusicSettings {
    let root = read_root_obj(workspace_root);
    let loc = root.get("MUSIC_LOCAL_ENGINE");
    ResolvedLocalMusicSettings {
        enabled: loc.and_then(|v| v.get("enabled")).and_then(Value::as_bool).unwrap_or(false),
        engine: loc.and_then(|v| v.get("engine")).and_then(Value::as_str).unwrap_or("ace_step").to_string(),
        server_url: loc.and_then(|v| v.get("server_url")).and_then(Value::as_str).unwrap_or("http://127.0.0.1:8001").trim().trim_end_matches('/').to_string(),
        api_key: loc.and_then(|v| v.get("api_key")).and_then(Value::as_str).unwrap_or("").trim().to_string(),
        model: loc.and_then(|v| v.get("model")).and_then(Value::as_str).unwrap_or("").trim().to_string(),
    }
}

/// 测试音乐接口连通性并尝试自动拉取模型列表（兼容 `/models`、`/v1/models`、Gemini `/models` 及本地 `/health`）。
pub async fn probe_music_endpoint(
    workspace_root: &Path,
    endpoint_id: Option<&str>,
    base_url: &str,
    api_key_override: Option<&str>,
    is_local: bool,
) -> AppResult<MusicEndpointProbeResult> {
    let url = base_url.trim().trim_end_matches('/');
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(AppError::invalid("接口地址必须以 http:// 或 https:// 开头"));
    }
    let key = if let Some(ov) = api_key_override.map(str::trim).filter(|s| is_new_secret(s)) {
        ov.to_string()
    } else if is_local {
        resolve_local_music_config(workspace_root).api_key
    } else if let Some(eid) = endpoint_id.filter(|s| !s.trim().is_empty()) {
        resolve_cloud_music_endpoint(workspace_root, eid).map(|c| c.api_key).unwrap_or_default()
    } else {
        String::new()
    };

    let client = build_routed_http_client(workspace_root, url, 15, None)?;
    let candidates = if is_local {
        vec![format!("{url}/v1/models"), format!("{url}/models"), format!("{url}/health"), url.to_string()]
    } else if url.contains("generativelanguage.googleapis.com") {
        vec![format!("{url}/models")]
    } else if url.ends_with("/v1") {
        vec![format!("{url}/models"), format!("{url}/logical-models")]
    } else {
        vec![format!("{url}/v1/models"), format!("{url}/models"), format!("{url}/v1/logical-models")]
    };

    let mut last_status = 0u16;
    for ep in candidates {
        let mut req = client.get(&ep);
        if !key.is_empty() {
            if ep.contains("generativelanguage.googleapis.com") {
                req = req.header("x-goog-api-key", &key);
            } else {
                req = req.bearer_auth(&key);
            }
        }
        if let Ok(resp) = req.send().await {
            last_status = resp.status().as_u16();
            if resp.status().is_success() {
                let text = resp.text().await.unwrap_or_default();
                let mut models = Vec::new();
                if let Ok(body) = serde_json::from_str::<Value>(&text) {
                    for arr_key in ["data", "models", "items"] {
                        if let Some(arr) = body.get(arr_key).and_then(Value::as_array) {
                            for item in arr {
                                let raw_id = item.get("id").or_else(|| item.get("name")).and_then(Value::as_str).unwrap_or("").trim();
                                let clean = raw_id.strip_prefix("models/").unwrap_or(raw_id);
                                if !clean.is_empty() {
                                    models.push(clean.to_string());
                                }
                            }
                        }
                    }
                }
                models.sort();
                models.dedup();
                let summary = if models.is_empty() {
                    format!("连接成功（HTTP {last_status}），该接口未返回模型列表，可直接手填模型 ID")
                } else {
                    format!("连接成功，共拉取到 {} 个模型（可下拉选择或手填）", models.len())
                };
                return Ok(MusicEndpointProbeResult { reachable: true, summary, models });
            }
        }
    }

    let hint = if last_status == 401 || last_status == 403 {
        format!("服务器可达但鉴权失败（HTTP {last_status}），请检查 API Key")
    } else if last_status > 0 {
        format!("服务器返回 HTTP {last_status}（部分音乐官服不提供 /models 接口，可手填模型 ID 直接测试生成）")
    } else {
        "无法连接目标地址，请检查 URL、本地服务是否启动或代理设置".into()
    };
    Ok(MusicEndpointProbeResult {
        reachable: last_status > 0 && last_status < 500 && last_status != 401 && last_status != 403,
        summary: hint,
        models: Vec::new(),
    })
}
