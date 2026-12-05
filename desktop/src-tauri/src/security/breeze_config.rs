//! 跨平台本地 Breeze-TTS-2 配置与结构指纹检测（0600 隔离存储，绝不打包模型，绝不写死目录名或量化精度）。
//!
//! 双模式支持：
//! 1. `local_cli`（macOS Apple Silicon 等本机 CLI）：按 `config.json` 架构指纹 + `*.safetensors` 校验任意本地目录；
//! 2. `http`（Windows CUDA / Linux / macOS 通用）：对接任意本地 HTTP TTS 服务，通过健康探针校验连通性。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::response::{AppError, AppResult};
use crate::security::path_policy::SECRET_SETTINGS_FILE;

/// 前端提交保存的本地 Breeze 配置（`breezeApiKey` 留空或掩码前缀保持原值不变）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BreezeSettingsInput {
    pub mode: String,
    pub model_dir: String,
    pub cli_path: String,
    pub server_url: String,
    pub api_key: String,
}

/// 返回前端展示的脱敏本地 Breeze 配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskedBreezeSettings {
    pub mode: String,
    pub model_dir: String,
    pub cli_path: String,
    pub server_url: String,
    pub api_key_configured: bool,
}

/// 仅在 Rust 内部流转的完整 Breeze 配置（严禁序列化至前端）。
#[derive(Debug, Clone)]
pub struct ResolvedBreezeConfig {
    pub workspace_root: PathBuf,
    pub mode: String,
    pub model_dir: String,
    pub cli_path: String,
    pub server_url: String,
    pub api_key: String,
}

/// 跨平台实时探测状态（用于决定是否开放本地 Breeze 按钮与界面状态灯）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreezeStatusView {
    pub ready: bool,
    pub active_mode: String,
    pub runtime_found: bool,
    pub runtime_path: String,
    pub model_dir_valid: bool,
    pub model_arch: String,
    pub model_dtype: String,
    pub server_reachable: bool,
    pub summary: String,
}

/// 展开路径开头的 `~/` 为当前用户主目录。
pub fn expand_user_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn read_settings_obj(workspace_root: &Path) -> Map<String, Value> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    fs::read_to_string(&settings_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn pick_str(obj: &Map<String, Value>, js_key: &str, env_key: &str, fallback: &str) -> String {
    if let Some(v) = obj.get(js_key).and_then(Value::as_str) {
        let t = v.trim();
        if !t.is_empty() && !t.starts_with("••••") {
            return t.to_string();
        }
    }
    if let Ok(v) = env::var(env_key) {
        let t = v.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    fallback.to_string()
}

/// 解析 Rust 内部使用的完整本地 Breeze 配置。
pub fn resolve_breeze_config(workspace_root: &Path) -> ResolvedBreezeConfig {
    let obj = read_settings_obj(workspace_root);
    let raw_mode = pick_str(
        &obj,
        "breezeMode",
        "BREEZE_MODE",
        if cfg!(target_os = "macos") { "local_cli" } else { "http" },
    )
    .to_ascii_lowercase();
    let mode = if raw_mode == "http" { "http".to_string() } else { "local_cli".to_string() };
    ResolvedBreezeConfig {
        workspace_root: workspace_root.to_path_buf(),
        mode,
        model_dir: pick_str(&obj, "breezeModelDir", "BREEZE_MODEL_DIR", ""),
        cli_path: pick_str(&obj, "breezeCliPath", "BREEZE_CLI_PATH", ""),
        server_url: pick_str(&obj, "breezeServerUrl", "BREEZE_SERVER_URL", "")
            .trim_end_matches('/')
            .to_string(),
        api_key: pick_str(&obj, "breezeApiKey", "BREEZE_API_KEY", ""),
    }
}

/// 返回前端可安全渲染的脱敏 Breeze 配置。
pub fn read_masked_breeze_settings(workspace_root: &Path) -> MaskedBreezeSettings {
    let cfg = resolve_breeze_config(workspace_root);
    MaskedBreezeSettings {
        mode: cfg.mode,
        model_dir: cfg.model_dir,
        cli_path: cfg.cli_path,
        server_url: cfg.server_url,
        api_key_configured: !cfg.api_key.is_empty(),
    }
}

/// 原子合并保存本地 Breeze 配置到 `desktop_settings.json`（保留其余所有配置，权限锁定 0600）。
pub fn save_breeze_settings(
    workspace_root: &Path,
    incoming: BreezeSettingsInput,
) -> AppResult<MaskedBreezeSettings> {
    let settings_file = workspace_root.join(SECRET_SETTINGS_FILE);
    let mut obj = read_settings_obj(workspace_root);
    let norm_mode = if incoming.mode.trim().eq_ignore_ascii_case("http") { "http" } else { "local_cli" };
    obj.insert("breezeMode".into(), Value::String(norm_mode.to_string()));
    obj.insert("breezeModelDir".into(), Value::String(incoming.model_dir.trim().to_string()));
    obj.insert("breezeCliPath".into(), Value::String(incoming.cli_path.trim().to_string()));
    obj.insert(
        "breezeServerUrl".into(),
        Value::String(incoming.server_url.trim().trim_end_matches('/').to_string()),
    );
    let key_trim = incoming.api_key.trim();
    if !key_trim.is_empty() && !key_trim.starts_with("••••") {
        obj.insert("breezeApiKey".into(), Value::String(key_trim.to_string()));
    }
    let serialized = serde_json::to_string_pretty(&Value::Object(obj))
        .map_err(|e| AppError::io(format!("序列化本地 Breeze 配置失败: {e}")))?;
    let tmp = settings_file.with_extension("json.tmp");
    fs::write(&tmp, serialized.as_bytes()).map_err(|e| AppError::io(format!("写入配置暂存失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &settings_file).map_err(|e| AppError::io(format!("原子发布配置失败: {e}")))?;
    Ok(read_masked_breeze_settings(workspace_root))
}

/// 查找本机 `speech` 运行时可执行文件（支持自定义路径与常见安装路径，跨平台兼容）。
pub fn find_breeze_cli(custom_path: &str) -> Option<PathBuf> {
    if !custom_path.trim().is_empty() {
        let p = expand_user_path(custom_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(target_os = "windows") { "speech.exe" } else { "speech" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !cfg!(target_os = "windows") {
        candidates.push(PathBuf::from("/opt/homebrew/bin/speech"));
        candidates.push(PathBuf::from("/usr/local/bin/speech"));
        if let Some(home) = env::var_os("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".local/bin/speech"));
            candidates.push(h.join(".local/opt/speech-swift/speech"));
        }
    }
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let full = dir.join(exe_name);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// 通过 `config.json` 架构字段与权重文件校验任意本地目录是否为有效的 Breeze-TTS-2 模型包。
pub fn inspect_breeze_model_dir(raw_dir: &str) -> (bool, String, String, String) {
    if raw_dir.trim().is_empty() {
        return (false, String::new(), String::new(), "尚未填写本地模型目录路径".into());
    }
    let dir = expand_user_path(raw_dir);
    if !dir.is_dir() {
        return (false, String::new(), String::new(), format!("目录不存在：{}", dir.display()));
    }
    let cfg_path = dir.join("config.json");
    let Ok(raw_cfg) = fs::read_to_string(&cfg_path) else {
        return (false, String::new(), String::new(), "所选目录缺少 config.json".into());
    };
    let Ok(cfg_json) = serde_json::from_str::<Value>(&raw_cfg) else {
        return (false, String::new(), String::new(), "config.json 格式损坏".into());
    };
    let arch = cfg_json
        .get("architectures")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_breeze = arch.to_ascii_lowercase().contains("breeze")
        || cfg_json
            .get("model_type")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase().contains("breeze"))
            .unwrap_or(false);
    if !is_breeze {
        return (
            false,
            arch.clone(),
            String::new(),
            format!("所选目录不是 Breeze-TTS-2 模型架构（检测到：{}）", if arch.is_empty() { "未知" } else { &arch }),
        );
    }
    let has_weights = fs::read_dir(&dir)
        .ok()
        .map(|rd| {
            rd.flatten().any(|e| {
                e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("safetensors"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if !has_weights {
        return (false, arch, String::new(), "目录中未检测到 .safetensors 模型权重文件".into());
    }
    let dtype = cfg_json
        .pointer("/quantization/bits")
        .and_then(Value::as_u64)
        .map(|b| format!("{b}-bit"))
        .or_else(|| cfg_json.pointer("/codec_config/dtype").and_then(Value::as_str).map(String::from))
        .unwrap_or_else(|| "已识别".to_string());
    (true, arch, dtype, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inspect_breeze_model_dir_uses_arch_not_folder_name() {
        let base = env::temp_dir().join(format!("nw_breeze_test_{}", std::process::id()));
        let arbitrary = base.join("my_custom_voice_folder");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&arbitrary).unwrap();
        fs::write(
            arbitrary.join("config.json"),
            r#"{"architectures":["BreezeForConditionalGeneration"],"quantization":{"bits":8}}"#,
        )
        .unwrap();
        fs::write(arbitrary.join("model.safetensors"), b"stub").unwrap();
        let (ok, arch, dtype, err) = inspect_breeze_model_dir(arbitrary.to_str().unwrap());
        assert!(ok, "expected valid breeze dir, got err: {err}");
        assert_eq!(arch, "BreezeForConditionalGeneration");
        assert_eq!(dtype, "8-bit");

        fs::write(arbitrary.join("config.json"), r#"{"architectures":["LlamaForCausalLM"]}"#).unwrap();
        let (ok2, _, _, _) = inspect_breeze_model_dir(arbitrary.to_str().unwrap());
        assert!(!ok2);
        let _ = fs::remove_dir_all(&base);
    }
}
