//! 有声读物工坊凭据配置（0600 隔离存储，覆盖 4 大 TTS 引擎 + 可选盲听 QA）。
//!
//! 统一复用全局网络代理（`role_config::build_routed_http_client`），支持：
//! 1. Fish Audio（Base URL + Key + 预设或自定义 Model ID）
//! 2. 豆包 Seed-TTS 3.0（Base URL + Key + Model ID，国内直连绕过代理）
//! 3. 阿里百炼 Qwen TTS（Base URL + Key + Model ID）
//! 4. 通用自定义 OpenAI `/v1/audio/speech` 兼容 TTS（Base URL + Key + Model + 默认音色）
//! 5. 可选盲听 Audio QA（可彻底关闭，或自由指定 Gemini 原生 / OpenAI 音频兼容模型）

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::response::{AppError, AppResult};
use crate::security::path_policy::SECRET_SETTINGS_FILE;
use crate::security::role_config::resolve_global_proxy;

/// 前端提交保存的有声工坊设置载荷（所有密钥留空或掩码前缀保持原值不变）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioSettingsInput {
    pub volcengine_base_url: String,
    pub volcengine_api_key: String,
    pub volcengine_model: String,
    pub fish_audio_base_url: String,
    pub fish_audio_api_key: String,
    pub fish_audio_model: String,
    pub fish_audio_proxy: String,
    pub qwen_tts_base_url: String,
    pub qwen_tts_api_key: String,
    pub qwen_tts_model: String,
    pub custom_tts_base_url: String,
    pub custom_tts_api_key: String,
    pub custom_tts_model: String,
    pub custom_tts_voice: String,
    pub audio_bgm_dir: String,
    pub audio_sfx_dir: String,
    pub audio_qa_enabled: bool,
    pub audio_qa_protocol: String,
    pub audio_qa_base_url: String,
    pub audio_qa_api_key: String,
    pub audio_qa_model: String,
}

/// 返回前端展示的脱敏有声设置视图（不含任何明文密钥）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedAudioSettings {
    pub volcengine_base_url: String,
    pub volcengine_key_configured: bool,
    pub volcengine_model: String,
    pub fish_audio_base_url: String,
    pub fish_audio_key_configured: bool,
    pub fish_audio_model: String,
    pub fish_audio_proxy: String,
    pub qwen_tts_base_url: String,
    pub qwen_tts_key_configured: bool,
    pub qwen_tts_model: String,
    pub custom_tts_base_url: String,
    pub custom_tts_key_configured: bool,
    pub custom_tts_model: String,
    pub custom_tts_voice: String,
    pub audio_bgm_dir: String,
    pub audio_sfx_dir: String,
    pub audio_qa_enabled: bool,
    pub audio_qa_protocol: String,
    pub audio_qa_base_url: String,
    pub audio_qa_key_configured: bool,
    pub audio_qa_model: String,
    pub global_proxy_active: bool,
}

/// 仅在 Rust 内部流转的完整有声工坊凭据（严禁序列化至前端）。
#[derive(Debug, Clone)]
pub struct ResolvedAudioCreds {
    pub workspace_root: PathBuf,
    pub volcengine_base_url: String,
    pub volcengine_api_key: String,
    pub volcengine_model: String,
    pub fish_audio_base_url: String,
    pub fish_audio_api_key: String,
    pub fish_audio_model: String,
    pub fish_audio_proxy: String,
    pub qwen_tts_base_url: String,
    pub qwen_tts_api_key: String,
    pub qwen_tts_model: String,
    pub custom_tts_base_url: String,
    pub custom_tts_api_key: String,
    pub custom_tts_model: String,
    pub custom_tts_voice: String,
    pub bgm_library_dir: PathBuf,
    pub sfx_library_dir: PathBuf,
    pub audio_qa_enabled: bool,
    pub audio_qa_protocol: String,
    pub audio_qa_base_url: String,
    pub audio_qa_api_key: String,
    pub audio_qa_model: String,
}

fn load_audio_env_map(workspace_root: &Path) -> (HashMap<String, String>, Map<String, Value>) {
    let mut map = HashMap::new();
    for candidate in [
        workspace_root.join("prototype").join(".env"),
        workspace_root.join(".env"),
        workspace_root.join(".env.tts"),
    ] {
        if candidate.is_file() {
            if let Ok(iter) = dotenvy::from_path_iter(&candidate) {
                for (k, v) in iter.flatten() {
                    if !v.trim().is_empty() {
                        map.insert(k, v.trim().to_string());
                    }
                }
            }
        }
    }
    for (k, v) in env::vars() {
        if !v.trim().is_empty() {
            map.insert(k, v.trim().to_string());
        }
    }
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let obj = fs::read_to_string(&settings_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let mappings = [
        ("volcengineBaseUrl", "VOLCENGINE_BASE_URL"),
        ("volcengineApiKey", "VOLCENGINE_API_KEY"),
        ("volcengineModel", "VOLCENGINE_TTS_MODEL"),
        ("fishAudioBaseUrl", "FISH_AUDIO_BASE_URL"),
        ("fishAudioApiKey", "FISH_AUDIO_API_KEY"),
        ("fishAudioModel", "FISH_AUDIO_MODEL"),
        ("fishAudioProxy", "FISH_AUDIO_PROXY"),
        ("qwenTtsBaseUrl", "DASHSCOPE_BASE_URL"),
        ("qwenTtsApiKey", "DASHSCOPE_API_KEY"),
        ("qwenTtsModel", "DASHSCOPE_TTS_MODEL"),
        ("customTtsBaseUrl", "CUSTOM_TTS_BASE_URL"),
        ("customTtsApiKey", "CUSTOM_TTS_API_KEY"),
        ("customTtsModel", "CUSTOM_TTS_MODEL"),
        ("customTtsVoice", "CUSTOM_TTS_VOICE"),
        ("audioBgmDir", "AUDIO_BGM_LIBRARY_DIR"),
        ("audioSfxDir", "AUDIO_SFX_LIBRARY_DIR"),
        ("audioQaProtocol", "AUDIO_QA_PROTOCOL"),
        ("audioQaBaseUrl", "AUDIO_QA_BASE_URL"),
        ("audioQaApiKey", "AUDIO_QA_API_KEY"),
        ("audioQaModel", "AUDIO_QA_MODEL"),
        ("googleApiKey", "GOOGLE_API_KEY"),
    ];
    for (js_k, env_k) in mappings {
        if let Some(val) = obj.get(js_k).and_then(Value::as_str) {
            let t = val.trim();
            if !t.is_empty() && !t.starts_with("••••") {
                map.insert(env_k.to_string(), t.to_string());
            }
        }
    }
    (map, obj)
}

fn first_non_empty(map: &HashMap<String, String>, keys: &[&str], fallback: &str) -> String {
    for k in keys {
        if let Some(v) = map.get(*k) {
            let t = v.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    fallback.to_string()
}

/// 解析 Rust 内部使用的完整有声工坊凭据与目录。
pub fn resolve_audio_creds(workspace_root: &Path) -> ResolvedAudioCreds {
    let (map, obj) = load_audio_env_map(workspace_root);
    let bgm_library_dir = match first_non_empty(&map, &["AUDIO_BGM_LIBRARY_DIR"], "").as_str() {
        "" => workspace_root.join("bgm_library"),
        raw => { let p = PathBuf::from(raw); if p.is_absolute() { p } else { workspace_root.join(p) } }
    };
    let sfx_library_dir = match first_non_empty(&map, &["AUDIO_SFX_LIBRARY_DIR"], "").as_str() {
        "" => {
            let local_sfx = workspace_root.join("sfx_library");
            if local_sfx.is_dir() { local_sfx } else {
                env::var_os("HOME").map(|h| PathBuf::from(h).join("Music").join("百万剪辑狮的音效库")).filter(|p| p.is_dir()).unwrap_or(local_sfx)
            }
        }
        raw => { let p = PathBuf::from(raw); if p.is_absolute() { p } else { workspace_root.join(p) } }
    };

    let raw_volc_base = first_non_empty(&map, &["VOLCENGINE_BASE_URL"], "https://voice.cn-beijing.volces.com/api/v3/text-to-speech");
    let volcengine_base_url = raw_volc_base.replace("/{voice_id}/streaming", "").trim_end_matches('/').to_string();
    let raw_volc_model = first_non_empty(&map, &["VOLCENGINE_TTS_MODEL"], "doubao-seed-tts-3.0");
    let volcengine_model = if raw_volc_model == "doubao-seed-tts-3-0" { "doubao-seed-tts-3.0".to_string() } else { raw_volc_model };

    let qa_protocol = first_non_empty(&map, &["AUDIO_QA_PROTOCOL"], "gemini").to_ascii_lowercase();
    let qa_key = first_non_empty(&map, &["AUDIO_QA_API_KEY", "GOOGLE_API_KEY", "LLM_API_KEY"], "");
    let qa_enabled = obj
        .get("audioQaEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(!qa_key.is_empty());

    ResolvedAudioCreds {
        workspace_root: workspace_root.to_path_buf(),
        volcengine_base_url,
        volcengine_api_key: first_non_empty(&map, &["VOLCENGINE_API_KEY"], ""),
        volcengine_model,
        fish_audio_base_url: first_non_empty(&map, &["FISH_AUDIO_BASE_URL"], "https://api.fish.audio")
            .trim_end_matches('/')
            .to_string(),
        fish_audio_api_key: first_non_empty(&map, &["FISH_AUDIO_API_KEY"], ""),
        fish_audio_model: first_non_empty(&map, &["FISH_AUDIO_MODEL"], "s3-pro-free"),
        fish_audio_proxy: first_non_empty(&map, &["FISH_AUDIO_PROXY"], ""),
        qwen_tts_base_url: first_non_empty(
            &map,
            &["DASHSCOPE_BASE_URL", "QWEN_BASEURL", "QWEN_BASE_URL"],
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
        )
        .trim_end_matches('/')
        .to_string(),
        qwen_tts_api_key: first_non_empty(&map, &["DASHSCOPE_API_KEY", "QWEN_API_KEY"], ""),
        qwen_tts_model: first_non_empty(&map, &["DASHSCOPE_TTS_MODEL"], "qwen-audio-3.1-tts-plus"),
        custom_tts_base_url: first_non_empty(&map, &["CUSTOM_TTS_BASE_URL", "LOCAL_TTS_BASE_URL"], "")
            .trim_end_matches('/')
            .to_string(),
        custom_tts_api_key: first_non_empty(&map, &["CUSTOM_TTS_API_KEY"], ""),
        custom_tts_model: first_non_empty(&map, &["CUSTOM_TTS_MODEL", "LOCAL_TTS_MODEL"], "gpt-4o-mini-tts"),
        custom_tts_voice: first_non_empty(&map, &["CUSTOM_TTS_VOICE"], "alloy"),
        bgm_library_dir,
        sfx_library_dir,
        audio_qa_enabled: qa_enabled,
        audio_qa_protocol: if qa_protocol == "openai_chat" { "openai_chat".into() } else { "gemini".into() },
        audio_qa_base_url: first_non_empty(
            &map,
            &["AUDIO_QA_BASE_URL"],
            if qa_protocol == "openai_chat" {
                "https://dashscope.aliyuncs.com/compatible-mode/v1"
            } else {
                "https://generativelanguage.googleapis.com/v1beta"
            },
        )
        .trim_end_matches('/')
        .to_string(),
        audio_qa_api_key: qa_key,
        audio_qa_model: first_non_empty(&map, &["AUDIO_QA_MODEL"], "gemini-3.5-flash-lite"),
    }
}

/// 返回前端可安全渲染的脱敏配置快照。
pub fn read_masked_audio_settings(workspace_root: &Path) -> MaskedAudioSettings {
    let creds = resolve_audio_creds(workspace_root);
    let (global_proxy, _) = resolve_global_proxy(workspace_root);
    MaskedAudioSettings {
        volcengine_base_url: creds.volcengine_base_url,
        volcengine_key_configured: !creds.volcengine_api_key.is_empty(),
        volcengine_model: creds.volcengine_model,
        fish_audio_base_url: creds.fish_audio_base_url,
        fish_audio_key_configured: !creds.fish_audio_api_key.is_empty(),
        fish_audio_model: creds.fish_audio_model,
        fish_audio_proxy: creds.fish_audio_proxy,
        qwen_tts_base_url: creds.qwen_tts_base_url,
        qwen_tts_key_configured: !creds.qwen_tts_api_key.is_empty(),
        qwen_tts_model: creds.qwen_tts_model,
        custom_tts_base_url: creds.custom_tts_base_url,
        custom_tts_key_configured: !creds.custom_tts_api_key.is_empty(),
        custom_tts_model: creds.custom_tts_model,
        custom_tts_voice: creds.custom_tts_voice,
        audio_bgm_dir: creds.bgm_library_dir.to_string_lossy().into_owned(),
        audio_sfx_dir: creds.sfx_library_dir.to_string_lossy().into_owned(),
        audio_qa_enabled: creds.audio_qa_enabled,
        audio_qa_protocol: creds.audio_qa_protocol,
        audio_qa_base_url: creds.audio_qa_base_url,
        audio_qa_key_configured: !creds.audio_qa_api_key.is_empty(),
        audio_qa_model: creds.audio_qa_model,
        global_proxy_active: !global_proxy.is_empty(),
    }
}

/// 原子合并保存有声工坊设置到 `desktop_settings.json`（保留既有 LLM 与代理配置，权限锁定 `0600`）。
pub fn save_audio_settings(
    workspace_root: &Path,
    incoming: AudioSettingsInput,
) -> AppResult<MaskedAudioSettings> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let mut obj: Map<String, Value> = fs::read_to_string(&settings_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let set_secret = |map: &mut Map<String, Value>, key: &str, val: &str| {
        let t = val.trim();
        if !t.is_empty() && !t.starts_with("••••") {
            map.insert(key.to_string(), Value::String(t.to_string()));
        }
    };
    let set_str = |map: &mut Map<String, Value>, key: &str, val: &str| {
        map.insert(key.to_string(), Value::String(val.trim().to_string()));
    };

    set_str(&mut obj, "volcengineBaseUrl", &incoming.volcengine_base_url);
    set_secret(&mut obj, "volcengineApiKey", &incoming.volcengine_api_key);
    set_str(&mut obj, "volcengineModel", &incoming.volcengine_model);
    set_str(&mut obj, "fishAudioBaseUrl", &incoming.fish_audio_base_url);
    set_secret(&mut obj, "fishAudioApiKey", &incoming.fish_audio_api_key);
    set_str(&mut obj, "fishAudioModel", &incoming.fish_audio_model);
    set_str(&mut obj, "fishAudioProxy", &incoming.fish_audio_proxy);
    set_str(&mut obj, "qwenTtsBaseUrl", &incoming.qwen_tts_base_url);
    set_secret(&mut obj, "qwenTtsApiKey", &incoming.qwen_tts_api_key);
    set_str(&mut obj, "qwenTtsModel", &incoming.qwen_tts_model);
    set_str(&mut obj, "customTtsBaseUrl", &incoming.custom_tts_base_url);
    set_secret(&mut obj, "customTtsApiKey", &incoming.custom_tts_api_key);
    set_str(&mut obj, "customTtsModel", &incoming.custom_tts_model);
    set_str(&mut obj, "customTtsVoice", &incoming.custom_tts_voice);
    set_str(&mut obj, "audioBgmDir", &incoming.audio_bgm_dir);
    set_str(&mut obj, "audioSfxDir", &incoming.audio_sfx_dir);
    obj.insert("audioQaEnabled".into(), Value::Bool(incoming.audio_qa_enabled));
    set_str(&mut obj, "audioQaProtocol", &incoming.audio_qa_protocol);
    set_str(&mut obj, "audioQaBaseUrl", &incoming.audio_qa_base_url);
    set_secret(&mut obj, "audioQaApiKey", &incoming.audio_qa_api_key);
    set_str(&mut obj, "audioQaModel", &incoming.audio_qa_model);

    let serialized = serde_json::to_string_pretty(&Value::Object(obj))
        .map_err(|e| AppError::io(format!("序列化有声设置失败: {e}")))?;
    let tmp = settings_file.with_extension("json.tmp");
    fs::write(&tmp, serialized.as_bytes()).map_err(|e| AppError::io(format!("写入有声凭据暂存失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &settings_file).map_err(|e| AppError::io(format!("原子发布有声凭据失败: {e}")))?;
    Ok(read_masked_audio_settings(workspace_root))
}
