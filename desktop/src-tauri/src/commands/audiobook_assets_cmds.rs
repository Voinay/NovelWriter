//! 有声工坊资产与路径设置 IPC 命令：跨项目收藏音色、Fish ID 查名、导入 BGM/主题曲、项目保存目录设置。

use serde_json::{Map, Value};
use std::fs;
use tauri::{State, WebviewWindow};

use crate::audiobook::catalog::build_catalog_view;
use crate::audiobook::saved_voices::{
    delete_saved_voice, import_bgm_file_to_library, import_sfx_file_to_library,
    lookup_fish_voice_by_id, read_sfx_preview_data_uri, upsert_saved_voice, SavedAudiobookVoice,
};
use crate::audiobook::{AudiobookCatalogView, FishVoiceOption};
use crate::response::{AppError, IpcResponse};
use crate::security::audio_config::resolve_audio_creds;
use crate::security::config::{read_masked_settings, MaskedSettingsView};
use crate::security::path_policy::{
    ensure_trusted_window, resolve_projects_root, SECRET_SETTINGS_FILE,
};
use crate::StudioAppState;

/// 根据 Fish Audio 音色 ID 在线查询官方名称与简介（自动复用全局代理）。
#[tauri::command]
pub async fn lookup_fish_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    voice_id: String,
) -> Result<IpcResponse<FishVoiceOption>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let creds = resolve_audio_creds(&state.root());
    Ok(IpcResponse::from_result(
        lookup_fish_voice_by_id(&creds, &voice_id).await,
    ))
}

/// 收藏或更新一条跨项目永久复用的自定义音色（Fish / 豆包 / 百炼 / 自定义均支持）。
#[tauri::command]
pub fn save_audiobook_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    voice: SavedAudiobookVoice,
) -> IpcResponse<Vec<SavedAudiobookVoice>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| upsert_saved_voice(&state.root(), voice)),
    )
}

/// 从跨项目收藏音色库移除指定条目。
#[tauri::command]
pub fn delete_audiobook_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    provider: String,
    voice_id: String,
) -> IpcResponse<Vec<SavedAudiobookVoice>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window)
            .and_then(|_| delete_saved_voice(&state.root(), &provider, &voice_id)),
    )
}

/// 一键导入外部生成的 BGM 或主题曲音频文件到 `bgm_library/`，返回最新目录视图与保存路径。
#[tauri::command]
pub fn import_audiobook_bgm_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    file_name: String,
    mood_tag: String,
    data_base64: String,
) -> IpcResponse<(String, AudiobookCatalogView)> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let creds = resolve_audio_creds(&root);
        let saved_path =
            import_bgm_file_to_library(&creds.bgm_library_dir, &file_name, &mood_tag, &data_base64)?;
        let catalog = build_catalog_view(&root);
        Ok((saved_path.to_string_lossy().into_owned(), catalog))
    }))
}

/// 保存用户自定义的小说项目保存根目录（留空则恢复默认 `<workspace>/projects`）。
#[tauri::command]
pub fn save_projects_dir_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    projects_dir: String,
) -> IpcResponse<MaskedSettingsView> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let clean = projects_dir.trim();
        let settings_file = root.join(SECRET_SETTINGS_FILE);
        let mut obj: Map<String, Value> = fs::read_to_string(&settings_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();

        if clean.is_empty() {
            obj.remove("projectsDir");
        } else {
            obj.insert("projectsDir".to_string(), Value::String(clean.to_string()));
        }

        let serialized = serde_json::to_string_pretty(&Value::Object(obj))
            .map_err(|e| AppError::io(format!("序列化设置失败: {e}")))?;
        let tmp = settings_file.with_extension("json.tmp");
        fs::write(&tmp, serialized.as_bytes())
            .map_err(|e| AppError::io(format!("写入设置暂存失败: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &settings_file)
            .map_err(|e| AppError::io(format!("保存项目位置设置失败: {e}")))?;

        let resolved = resolve_projects_root(&root);
        fs::create_dir_all(&resolved)
            .map_err(|e| AppError::io(format!("无法创建所选项目保存目录 {}: {e}", resolved.display())))?;
        Ok(read_masked_settings(&root))
    }))
}

/// 保存用户自定义的 AI Canvas 桌面应用路径（留空则恢复自动检测 `/Applications/AI Canvas.app`）。
#[tauri::command]
pub fn save_ai_canvas_app_path_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    ai_canvas_app_path: String,
) -> IpcResponse<MaskedSettingsView> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let clean = ai_canvas_app_path.trim();
        if !clean.is_empty() {
            let expanded = if let Some(stripped) = clean.strip_prefix("~/") {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(stripped))
                    .unwrap_or_else(|| std::path::PathBuf::from(clean))
            } else {
                std::path::PathBuf::from(clean)
            };
            if !expanded.exists() {
                return Err(AppError::not_found(format!(
                    "所填 AI Canvas 路径不存在：{}（请指向 .app 或可执行文件）",
                    expanded.display()
                )));
            }
        }
        let settings_file = root.join(SECRET_SETTINGS_FILE);
        let mut obj: Map<String, Value> = fs::read_to_string(&settings_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();

        if clean.is_empty() {
            obj.remove("aiCanvasAppPath");
        } else {
            obj.insert("aiCanvasAppPath".to_string(), Value::String(clean.to_string()));
        }

        let serialized = serde_json::to_string_pretty(&Value::Object(obj))
            .map_err(|e| AppError::io(format!("序列化设置失败: {e}")))?;
        let tmp = settings_file.with_extension("json.tmp");
        fs::write(&tmp, serialized.as_bytes())
            .map_err(|e| AppError::io(format!("写入设置暂存失败: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp, &settings_file)
            .map_err(|e| AppError::io(format!("保存 AI Canvas 路径设置失败: {e}")))?;
        Ok(read_masked_settings(&root))
    }))
}

/// 即时试听本地音效库中的某一条物理音效（0 成本直接返回音频 Data URI）。
#[tauri::command]
pub fn preview_audiobook_sfx_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    sfx_name: String,
) -> IpcResponse<String> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let creds = resolve_audio_creds(&root);
        read_sfx_preview_data_uri(&root, &creds.sfx_library_dir, &sfx_name)
    }))
}

/// 导入自定义物理拟音至 `sfx_library/08_自定义拟音/` 并更新 manifest，返回 (音效名, 最新目录视图)。
#[tauri::command]
pub fn import_audiobook_sfx_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    file_name: String,
    display_name: String,
    data_base64: String,
) -> IpcResponse<(String, AudiobookCatalogView)> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        let root = state.root();
        let creds = resolve_audio_creds(&root);
        let name = import_sfx_file_to_library(&creds.sfx_library_dir, &file_name, &display_name, &data_base64)?;
        Ok((name, build_catalog_view(&root)))
    }))
}
