//! 剧本分镜、三通道音色创建、视觉资产与双轨导出 IPC 命令集 —— 100% 返回 `IpcResponse<T>`。

use serde_json::Value;
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::drama::archivist::sync_project_archivist;
use crate::drama::asset_stylist::save_styled_assets_doc;
use crate::drama::custom_voices::{
    delete_custom_voice, list_custom_voices, preview_custom_voice_sample, save_custom_voice,
    CustomVoiceEntry, SaveCustomVoiceInput,
};
use crate::drama::music_director::save_music_pack_doc;
use crate::drama::shotlist_compiler::{
    compile_full_drama_pack, recompile_single_episode, save_drama_pack_doc, ScriptCompileConfig,
};
use crate::drama::video_prompt_dialects::adapt_episode_prompt_dialects;
use crate::drama::voice_actions::{
    design_voice_with_prompt, preview_character_voice, save_voice_cast_doc,
    upload_local_reference_audio, VoicePreviewResult,
};
use crate::drama::voice_catalog::{get_voice_catalogs, VoiceCatalogBundle};
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::general_export::{
    export_general_standard_pack, GeneralExportOptions, GeneralExportReceipt,
};
use crate::files::project_archive::{
    export_ai_canvas_bundle_for_desktop, launch_ai_canvas_app, reveal_or_open_export, ExportBundleReceipt,
};
use crate::files::project_archive::sync_delivery::{self, SyncReceipt, SyncTarget, SyncTicket};
use crate::novel::detail::ProjectDetail;
use crate::response::{AppError, IpcResponse};
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 获取字节豆包 `doubao-tts-2.0` 全方言库与 MiniMax `speech-2.8-hd` 音色清单。
#[tauri::command]
pub fn get_voice_catalogs_cmd(window: WebviewWindow) -> IpcResponse<VoiceCatalogBundle> {
    IpcResponse::from_result(ensure_trusted_window(&window).map(|_| get_voice_catalogs()))
}

/// 按用户可调规格编译剧本、分镜、音色、美术与配乐包。
#[tauri::command]
pub async fn compile_drama_pack_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    config: Option<ScriptCompileConfig>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(compile_full_drama_pack(Some(&app), &root, &slug, config).await))
}

/// 改完设定后仅局部重编指定单集剧本与分镜。
#[tauri::command]
pub async fn recompile_episode_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    episode_num: u32,
    config: Option<ScriptCompileConfig>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(recompile_single_episode(Some(&app), &root, &slug, episode_num, config).await))
}

/// 为已定稿单集一键补齐/适配全部 4 套视频模型原生方言并合并落盘 `prompt_variants`。
#[tauri::command]
pub async fn adapt_episode_prompt_dialects_cmd(
    app: AppHandle, window: WebviewWindow, state: State<'_, StudioAppState>,
    slug: String, episode_num: u32, target_dialects: Option<Vec<String>>, force_all: Option<bool>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) { return Ok(IpcResponse::err(e)); }
    let root = state.root();
    Ok(IpcResponse::from_result(adapt_episode_prompt_dialects(Some(&app), &root, &slug, episode_num, target_dialects, force_all.unwrap_or(false)).await))
}

/// 保存用户在界面修改的分集剧本与分镜块。
#[tauri::command]
pub fn save_drama_pack_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    drama_pack: Value,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_drama_pack_doc(&state.root(), &slug, drama_pack)))
}

/// 保存用户在界面修改的人物、场景、道具定妆设定。
#[tauri::command]
pub fn save_styled_assets_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    styled_assets: Value,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_styled_assets_doc(&state.root(), &slug, styled_assets)))
}

/// 保存用户在界面修改的双方向配乐与主题曲歌词。
#[tauri::command]
pub fn save_music_pack_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    music_pack: Value,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_music_pack_doc(&state.root(), &slug, music_pack)))
}

/// 保存用户在界面修改的角色音色与捏音色 Prompt 表。
#[tauri::command]
pub fn save_voice_cast_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    voice_cast: Value,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_voice_cast_doc(&state.root(), &slug, voice_cast)))
}

/// 使用捏音色 Prompt 在线创建全新角色音色（MiniMax Voice Design）。
#[tauri::command]
pub async fn design_character_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    design_prompt: String,
    preview_text: String,
) -> Result<IpcResponse<VoicePreviewResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        design_voice_with_prompt(&root, &slug, &character_name, &design_prompt, &preview_text).await,
    ))
}

/// 上传本地参考音频（`.mp3/.wav/.m4a`）绑定至指定角色。
#[tauri::command]
pub fn upload_reference_audio_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    file_name: String,
    base64_audio: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        upload_local_reference_audio(&state.root(), &slug, &character_name, &file_name, &base64_audio)
    }))
}

/// 播放本地参考音频或调用 MiniMax Speech 2.8 实时合成试听。
#[tauri::command]
pub async fn preview_character_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_name: String,
    play_local_ref: bool,
    custom_line: Option<String>,
) -> Result<IpcResponse<VoicePreviewResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        preview_character_voice(&root, &slug, &character_name, play_local_ref, custom_line.as_deref()).await,
    ))
}

/// 导出独立通用的创作交付目录包（不绑定任何特定下游软件）。
#[tauri::command]
pub fn export_general_pack_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    options: GeneralExportOptions,
) -> IpcResponse<GeneralExportReceipt> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        export_general_standard_pack(&state.root(), &slug, options)
    }))
}

/// 打包导出 AI-Canvas 深度融合 `.aicanvas` 与 `.aicassets` 归档包。
#[tauri::command]
pub fn export_bundle_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    options: Option<AiCanvasExportOptions>,
) -> IpcResponse<ExportBundleReceipt> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| {
            let data = window.path().data_dir().ok();
            export_ai_canvas_bundle_for_desktop(&state.root(), &slug, options, data.as_deref())
        }),
    )
}

/// 查询作品在同一用户的 AI Canvas 中是否已有唯一关联。
#[tauri::command]
pub async fn ai_canvas_sync_target_cmd(
    window: WebviewWindow,
    slug: String,
) -> IpcResponse<Option<SyncTarget>> {
    let result = async {
        ensure_trusted_window(&window)?;
        let data = window.path().data_dir().map_err(|_| AppError::io("无法定位本机同步目录"))?;
        let root = window.state::<StudioAppState>().root();
        tauri::async_runtime::spawn_blocking(move || sync_delivery::target(&root, &data, &slug)).await
            .map_err(|_| AppError::io("读取 AI Canvas 关联失败"))?
    }.await;
    IpcResponse::from_result(result)
}

/// 将当前已保存的作品交付给先前关联的 AI Canvas 项目。
#[tauri::command]
pub async fn ai_canvas_sync_start_cmd(
    window: WebviewWindow,
    slug: String,
    project_id: String,
    lineage_id: String,
    options: Option<AiCanvasExportOptions>,
) -> IpcResponse<SyncTicket> {
    let result = async {
        ensure_trusted_window(&window)?;
        let data = window.path().data_dir().map_err(|_| AppError::io("无法定位本机同步目录"))?;
        let root = window.state::<StudioAppState>().root();
        tauri::async_runtime::spawn_blocking(move || sync_delivery::start(&root, &data, &slug, &lineage_id, &project_id, options)).await
            .map_err(|_| AppError::io("发送 AI Canvas 同步请求失败"))?
    }.await;
    IpcResponse::from_result(result)
}

/// 读取 AI Canvas 对这一次同步请求的回执。
#[tauri::command]
pub async fn ai_canvas_sync_receipt_cmd(
    window: WebviewWindow,
    request_id: String,
) -> IpcResponse<Option<SyncReceipt>> {
    let result = async {
        ensure_trusted_window(&window)?;
        let data = window.path().data_dir().map_err(|_| AppError::io("无法定位本机同步目录"))?;
        tauri::async_runtime::spawn_blocking(move || sync_delivery::receipt(&data, &request_id)).await
            .map_err(|_| AppError::io("读取 AI Canvas 同步回执失败"))?
    }.await;
    IpcResponse::from_result(result)
}

/// 在 Finder 中定位导出目录/文件，或直接唤起打开。
#[tauri::command]
pub fn reveal_export_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    target_path: String,
    open_directly: bool,
) -> IpcResponse<String> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        reveal_or_open_export(&state.root(), &target_path, open_directly)
    }))
}

/// 一键拉起或切到前台本机已安装的 AI Canvas 桌面应用。
#[tauri::command]
pub fn launch_ai_canvas_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<String> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| launch_ai_canvas_app(&state.root())))
}

/// 运行专职「单章场记与资产账本 Agent」逐章补全人物、换装、独立道具与剧情简要。
#[tauri::command]
pub async fn sync_archivist_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    force_rescan: bool,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        sync_project_archivist(Some(&app), &root, &slug, force_rescan).await,
    ))
}

/// 读取用户全局「★ 我的自建音色库」全部条目。
#[tauri::command]
pub fn list_custom_voices_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<Vec<CustomVoiceEntry>> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| list_custom_voices(&state.root())))
}

/// 保存新增或更新的自建音色（捏音色入库 / 字节MiniMax克隆ID登记 / 本地音频建音色）。
#[tauri::command]
pub fn save_custom_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: SaveCustomVoiceInput,
) -> IpcResponse<Vec<CustomVoiceEntry>> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_custom_voice(&state.root(), input)))
}

/// 删除一条自建音色。
#[tauri::command]
pub fn delete_custom_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    custom_id: String,
) -> IpcResponse<Vec<CustomVoiceEntry>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| delete_custom_voice(&state.root(), &custom_id)),
    )
}

/// 试听自建音色库中的音频小样。
#[tauri::command]
pub fn preview_custom_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    custom_id: String,
) -> IpcResponse<VoicePreviewResult> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| preview_custom_voice_sample(&state.root(), &custom_id)),
    )
}
