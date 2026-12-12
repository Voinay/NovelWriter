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
    ensure_trusted_window, projects_root_for_setting, SECRET_SETTINGS_FILE,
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
pub async fn save_audiobook_voice_cmd(
    window: WebviewWindow,
    voice: SavedAudiobookVoice,
) -> IpcResponse<Vec<SavedAudiobookVoice>> {
    super::file_worker::project_write(window, move |root, _| {
        upsert_saved_voice(root, voice)
    }).await
}

/// 从跨项目收藏音色库移除指定条目。
#[tauri::command]
pub async fn delete_audiobook_voice_cmd(
    window: WebviewWindow,
    provider: String,
    voice_id: String,
) -> IpcResponse<Vec<SavedAudiobookVoice>> {
    super::file_worker::project_write(window, move |root, _| {
        delete_saved_voice(root, &provider, &voice_id)
    }).await
}

/// 一键导入外部生成的 BGM 或主题曲音频文件到 `bgm_library/`，返回最新目录视图与保存路径。
#[tauri::command]
pub async fn import_audiobook_bgm_cmd(
    window: WebviewWindow,
    file_name: String,
    mood_tag: String,
    data_base64: String,
) -> IpcResponse<(String, AudiobookCatalogView)> {
    super::file_worker::project_write(window, move |root, _| {
        let creds = resolve_audio_creds(root);
        let saved_path =
            import_bgm_file_to_library(&creds.bgm_library_dir, &file_name, &mood_tag, &data_base64)?;
        let catalog = build_catalog_view(root);
        Ok((saved_path.to_string_lossy().into_owned(), catalog))
    }).await
}

/// 保存用户自定义的小说项目保存根目录（留空则恢复默认 `<workspace>/projects`）。
#[tauri::command]
pub async fn save_projects_dir_cmd(
    window: WebviewWindow,
    projects_dir: String,
) -> IpcResponse<MaskedSettingsView> {
    use tauri::Manager;
    super::file_worker::WRITE.command(window, move |root, window| {
        window.state::<StudioAppState>().audio.exclusive(|| {
            let _revision = super::file_worker::RootChange;
            let saved = save_path_setting(root, "projectsDir", projects_dir.trim());
            crate::audiobook::playback::revoke();
            saved?;
            Ok(read_masked_settings(root))
        })
    }).await
}

/// 在切换目录前验证目标，原配置不可读时绝不以空对象覆盖其他设置。
fn save_path_setting(root: &std::path::Path, key: &str, clean: &str) -> crate::response::AppResult<()> {
    let settings_file = root.join(SECRET_SETTINGS_FILE);
    let mut obj: Map<String, Value> = match fs::read(&settings_file) {
        Ok(raw) => serde_json::from_slice(&raw)
            .map_err(|_| AppError::io("设置格式异常，未更改路径"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(_) => return Err(AppError::io("无法读取现有设置，未更改路径")),
    };
    if key == "projectsDir" {
        let target = projects_root_for_setting(root, clean);
        fs::create_dir_all(&target)
            .and_then(|_| fs::read_dir(&target))
            .map_err(|e| AppError::io(format!("无法创建或读取所选项目目录（{}）", e.kind())))?;
    }
    if clean.is_empty() {
        obj.remove(key);
    } else {
        obj.insert(key.to_owned(), Value::String(clean.to_owned()));
    }
    crate::novel::storage::atomic_write_json(&settings_file, &Value::Object(obj))
}

/// 保存用户自定义的 AI Canvas 桌面应用路径（留空则恢复自动检测 `/Applications/AI Canvas.app`）。
#[tauri::command]
pub async fn save_ai_canvas_app_path_cmd(
    window: WebviewWindow,
    ai_canvas_app_path: String,
) -> IpcResponse<MaskedSettingsView> {
    super::file_worker::WRITE.command(window, move |root, _| {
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
        save_path_setting(root, "aiCanvasAppPath", clean)?;
        Ok(read_masked_settings(root))
    }).await
}

/// 即时试听本地音效库中的某一条物理音效（0 成本直接返回音频 Data URI）。
#[tauri::command]
pub async fn preview_audiobook_sfx_cmd(
    window: WebviewWindow,
    sfx_name: String,
) -> IpcResponse<String> {
    super::file_worker::AUDIO.tracked(window, "audio", move |root, _| {
        let creds = resolve_audio_creds(root);
        read_sfx_preview_data_uri(root, &creds.sfx_library_dir, &sfx_name)
    }).await
}

/// 导入自定义物理拟音至 `sfx_library/08_自定义拟音/` 并更新 manifest，返回 (音效名, 最新目录视图)。
#[tauri::command]
pub async fn import_audiobook_sfx_cmd(
    window: WebviewWindow,
    file_name: String,
    display_name: String,
    data_base64: String,
) -> IpcResponse<(String, AudiobookCatalogView)> {
    super::file_worker::project_write(window, move |root, _| {
        let creds = resolve_audio_creds(root);
        let name = import_sfx_file_to_library(&creds.sfx_library_dir, &file_name, &display_name, &data_base64)?;
        Ok((name, build_catalog_view(root)))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::novel::detail::list_projects;

    #[test]
    fn project_root_failure_preserves_settings_and_offline_shelf_reports_error() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("nw-root-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert!(list_projects(&root).unwrap().is_empty());
        let settings = root.join(SECRET_SETTINGS_FILE);
        fs::write(&settings, r#"{"extra":42,"projectsDir":"offline"}"#).unwrap();
        assert!(list_projects(&root).is_err());
        let before = fs::read(&settings).unwrap();
        fs::write(root.join("file"), "occupied").unwrap();
        assert!(save_path_setting(&root, "projectsDir", "file").is_err());
        assert_eq!(fs::read(&settings).unwrap(), before);
        save_path_setting(&root, "projectsDir", "library").unwrap();
        assert!(root.join("library").is_dir());
        let value: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
        assert_eq!(value["extra"], 42);
        assert_eq!(value["projectsDir"], "library");
        fs::write(&settings, "invalid").unwrap();
        assert!(save_path_setting(&root, "projectsDir", "").is_err());
        assert_eq!(fs::read_to_string(&settings).unwrap(), "invalid");
        fs::remove_dir_all(root).unwrap();
    }
}
