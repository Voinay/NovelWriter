//! `.env` 双向同步（导入模型中心 / 同步回写 `.env`）与本地 `.env` 安全打开助手。
//!
//! 关键边界：
//! 1. `import_env_into_registry`：读取 `.env` 增量更新接入源密钥、模型条目与职能绑定；
//! 2. `sync_registry_to_env`：将模型中心当前生效的网关与槽位原地更新到 `.env`，完整保留其他变量与注释，权限强制 `0600`。

use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::response::{AppError, AppResult};
use crate::security::config::load_env_map;
use crate::security::model_registry::{
    load_stored_registry, read_masked_model_registry, read_root_settings,
    resolve_registry_chain_for_role, write_root_settings, ApiProviderInput,
    MaskedModelRegistryView, ModelProfile,
};
use crate::security::role_config::infer_provider_from_model;

/// 返回当前生效的 `.env` 路径（优先 `workspace_root/.env`，次选 `prototype/.env`）。
pub fn resolve_workspace_env_path(workspace_root: &Path) -> PathBuf {
    let root_env = workspace_root.join(".env");
    if root_env.is_file() {
        return root_env;
    }
    let proto_env = workspace_root.join("prototype").join(".env");
    if proto_env.is_file() {
        return proto_env;
    }
    root_env
}

fn write_env_with_mode(path: &Path, content: &str) -> AppResult<()> {
    fs::write(path, content.as_bytes()).map_err(|e| AppError::io(format!("写入 .env 失败: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// 在系统文本编辑器直接打开 `.env`（或 Finder/资源管理器定位），若尚不存在则自动生成 `0600` 模板。
pub fn open_workspace_env_file(workspace_root: &Path, open_directly: bool) -> AppResult<String> {
    let env_path = resolve_workspace_env_path(workspace_root);
    if !env_path.is_file() {
        let template = "# NovelWriter 工作区环境变量配置（支持与「设置 → 模型中心」双向同步）\n\
# LLM_BASE_URL=https://api.openai.com/v1\n\
# LLM_API_KEY=\n\
# SLOT_PROSE=\n\
# SLOT_REASONING=\n\
# SLOT_FAST=\n\
# SLOT_DECISION=\n";
        write_env_with_mode(&env_path, template)?;
    }
    let abs = env_path.canonicalize().unwrap_or(env_path);
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        if open_directly { cmd.arg("-t").arg(&abs); } else { cmd.arg("-R").arg(&abs); }
        let _ = cmd.spawn().map_err(|e| AppError::io(format!("无法打开 .env: {e}")))?;
    }
    #[cfg(target_os = "windows")]
    {
        if open_directly {
            let _ = Command::new("notepad.exe").arg(&abs).spawn();
        } else {
            let _ = Command::new("explorer.exe").arg(format!("/select,{}", abs.display())).spawn();
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if open_directly { abs.clone() } else { abs.parent().map(Path::to_path_buf).unwrap_or_else(|| abs.clone()) };
        let _ = Command::new("xdg-open").arg(&target).spawn();
    }
    Ok(abs.to_string_lossy().into_owned())
}

/// 从工作区 `.env` / `prototype/.env` 增量同步导入连接、模型与槽位绑定进入模型中心。
pub fn import_env_into_registry(workspace_root: &Path) -> AppResult<MaskedModelRegistryView> {
    let map = load_env_map(workspace_root);
    let mut reg = load_stored_registry(workspace_root);
    let mut upsert_prov = |id: &str, name: &str, proto: &str, url: &str, key: &str| -> Option<String> {
        let (u, k) = (url.trim().trim_end_matches('/'), key.trim());
        if u.is_empty() || k.is_empty() { return None; }
        if let Some(ex) = reg.providers.iter_mut().find(|p| p.base_url == u) {
            ex.api_key = k.into();
            return Some(ex.id.clone());
        }
        reg.providers.push(ApiProviderInput {
            id: id.into(), name: name.into(), protocol: proto.into(),
            base_url: u.into(), api_key: k.into(), fetched_models: Vec::new(),
        });
        Some(id.into())
    };

    let mut prov_by_tag: HashMap<&str, String> = HashMap::new();
    for (tag, id, name, u_keys, k_key) in [
        ("llm", "prov-env-default", ".env 默认网关", &["LLM_BASE_URL", "LLM_BASEURL"][..], "LLM_API_KEY"),
        ("openai", "prov-env-openai", ".env OpenAI 兼容", &["OPENAI_BASEURL", "OPENAI_BASE_URL"][..], "OPENAI_API_KEY"),
        ("qwen", "prov-env-qwen", ".env 百炼/Qwen", &["QWEN_BASEURL", "QWEN_BASE_URL"][..], "QWEN_API_KEY"),
        ("google", "prov-env-google", ".env Google/Gemini", &["GOOGLE_BASEURL", "GOOGLE_BASE_URL"][..], "GOOGLE_API_KEY"),
    ] {
        let url = u_keys.iter().find_map(|k| map.get(*k)).map(String::as_str).unwrap_or("");
        let key = map.get(k_key).map(String::as_str).unwrap_or("");
        if let Some(pid) = upsert_prov(id, name, "openai_chat", url, key) { prov_by_tag.insert(tag, pid); }
    }

    for (role, env_keys, default_think) in [
        ("prose", &["SLOT_PROSE", "SLOT_PROSE_MODEL"][..], "off"),
        ("reasoning", &["SLOT_REASONING", "SLOT_REASONING_MODEL"][..], "auto"),
        ("fast", &["SLOT_FAST", "SLOT_FAST_MODEL"][..], "off"),
        ("decision", &["SLOT_DECISION", "SLOT_DECISION_MODEL"][..], "off"),
    ] {
        let raw = env_keys.iter().find_map(|k| map.get(*k)).map(|s| s.trim()).unwrap_or("");
        let items: Vec<&str> = raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if items.is_empty() { continue; }
        let mut bound_ids = Vec::new();
        for (idx, item) in items.iter().take(2).enumerate() {
            let (tag, mid) = item.split_once(':').map(|(p, m)| (p.trim(), m.trim())).unwrap_or((infer_provider_from_model(item), *item));
            let Some(pid) = prov_by_tag.get(tag).or_else(|| prov_by_tag.get("llm")).or_else(|| prov_by_tag.values().next()).cloned() else { continue };
            let entry_id = if let Some(ex) = reg.models.iter().find(|m| m.provider_id == pid && m.model_id == mid) {
                ex.id.clone()
            } else {
                let nid = format!("model-env-{role}-{idx}");
                reg.models.push(ModelProfile {
                    id: nid.clone(), provider_id: pid, model_id: mid.into(), alias: String::new(),
                    thinking: default_think.into(), max_tokens: None, temperature: None, timeout_sec: None,
                });
                nid
            };
            bound_ids.push(entry_id);
        }
        if let Some(primary) = bound_ids.first() {
            let entry = reg.bindings.entry(role.into()).or_default();
            entry.primary_model_id = primary.clone();
            if let Some(fb) = bound_ids.get(1) { entry.fallback_model_id = fb.clone(); }
        }
    }

    let mut root_obj = read_root_settings(workspace_root);
    root_obj.insert("modelRegistry".into(), json!(reg));
    write_root_settings(workspace_root, &root_obj)?;
    Ok(read_masked_model_registry(workspace_root))
}

/// 将模型中心当前生效的主网关与 4 个核心槽位原地同步写入工作区 `.env`（保留其他键值与注释）。
pub fn sync_registry_to_env(workspace_root: &Path) -> AppResult<String> {
    let reg = load_stored_registry(workspace_root);
    let mut updates: Vec<(String, String)> = Vec::new();

    let prose_chain = resolve_registry_chain_for_role(workspace_root, "prose", 0.7, 180);
    if let Some(first) = prose_chain.first() {
        updates.push(("LLM_BASE_URL".into(), first.base_url.clone()));
        updates.push(("LLM_API_KEY".into(), first.api_key.clone()));
    } else if let Some(p) = reg.providers.iter().find(|p| !p.base_url.trim().is_empty() && !p.api_key.trim().is_empty()) {
        updates.push(("LLM_BASE_URL".into(), p.base_url.trim().trim_end_matches('/').to_string()));
        updates.push(("LLM_API_KEY".into(), p.api_key.trim().to_string()));
    }

    for (role, env_key) in [
        ("prose", "SLOT_PROSE"),
        ("reasoning", "SLOT_REASONING"),
        ("fast", "SLOT_FAST"),
        ("decision", "SLOT_DECISION"),
    ] {
        let chain = resolve_registry_chain_for_role(workspace_root, role, 0.7, 180);
        if !chain.is_empty() {
            let joined = chain.iter().map(|e| e.model.as_str()).collect::<Vec<_>>().join(",");
            updates.push((env_key.into(), joined));
        }
    }

    if updates.is_empty() {
        return Err(AppError::invalid("模型中心尚无可同步的有效连接或槽位绑定"));
    }

    let env_path = resolve_workspace_env_path(workspace_root);
    let existing = fs::read_to_string(&env_path).unwrap_or_default();
    let mut remaining: HashMap<String, String> = updates.iter().cloned().collect();
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        let matched_key = if !trimmed.is_empty() && !trimmed.starts_with('#') {
            trimmed.split_once('=').map(|(k, _)| k.trim().to_string()).filter(|k| remaining.contains_key(k))
        } else {
            None
        };
        if let Some(k) = matched_key {
            if let Some(v) = remaining.remove(&k) {
                out_lines.push(format!("{k}={v}"));
            }
        } else {
            out_lines.push(line.to_string());
        }
    }

    let missing: Vec<(String, String)> = updates.into_iter().filter(|(k, _)| remaining.contains_key(k)).collect();
    if !missing.is_empty() {
        if !out_lines.is_empty() && !out_lines.last().is_some_and(|l| l.is_empty()) {
            out_lines.push(String::new());
        }
        out_lines.push("# Synced from NovelWriter Model Center".into());
        for (k, v) in missing {
            out_lines.push(format!("{k}={v}"));
        }
    }

    let final_text = format!("{}\n", out_lines.join("\n"));
    write_env_with_mode(&env_path, &final_text)?;
    let abs = env_path.canonicalize().unwrap_or(env_path);
    Ok(abs.to_string_lossy().into_owned())
}
