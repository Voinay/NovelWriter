//! 音乐 / BGM 生成引擎（云端自由新增 + 本地独立部署）Tauri IPC 命令路由。

use tauri::{State, WebviewWindow};

use crate::drama::music_director::{regenerate_bgm_bed, regenerate_music_pack_from_drama};
use crate::drama::music_gen::{
    generate_project_music, list_project_generated_music, promote_project_music_to_bgm,
    read_project_music_data_url, GenerateMusicRequest, GeneratedMusicTrack,
};
use crate::drama::music_prompt_adapter::{compile_music_prompt, CompiledMusicPrompt, MusicPromptIntent};
use crate::drama::music_vocal_ops::{regenerate_vocal_song, synthesize_long_vocal_reference};
use crate::novel::detail::ProjectDetail;
use crate::response::IpcResponse;
use crate::security::music_config::{
    load_masked_music_settings, probe_music_endpoint, save_music_settings, MaskedMusicSettings,
    MusicEndpointProbeResult, MusicSettingsInput,
};
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 读取脱敏后的云端 + 本地音乐引擎配置。
#[tauri::command]
pub fn get_music_settings_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<MaskedMusicSettings> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::ok(load_masked_music_settings(&state.root()))
}

/// 保存云端 + 本地音乐引擎配置（API Key 仅写 `0600` 本地凭据仓）。
#[tauri::command]
pub fn save_music_settings_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    settings: MusicSettingsInput,
) -> IpcResponse<MaskedMusicSettings> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(save_music_settings(&state.root(), &settings))
}

/// 测试音乐端点连通性并拉取可用模型列表。
#[tauri::command]
pub async fn probe_music_endpoint_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    endpoint_id: Option<String>,
    base_url: String,
    api_key_override: Option<String>,
    is_local: bool,
) -> Result<IpcResponse<MusicEndpointProbeResult>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        probe_music_endpoint(
            &state.root(),
            endpoint_id.as_deref(),
            &base_url,
            api_key_override.as_deref(),
            is_local,
        )
        .await,
    ))
}

/// 预览按目标模型家族自动转译后的音乐提示词与歌词。
#[tauri::command]
pub fn preview_compiled_music_prompt_cmd(
    window: WebviewWindow,
    intent: MusicPromptIntent,
    model_id: String,
    protocol_or_engine: String,
) -> IpcResponse<CompiledMusicPrompt> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::ok(compile_music_prompt(&intent, &model_id, &protocol_or_engine))
}

/// 生成单首 BGM / 主题曲并落盘至项目 `drama/music/`。
#[tauri::command]
pub async fn generate_project_music_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    request: GenerateMusicRequest,
) -> Result<IpcResponse<GeneratedMusicTrack>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(generate_project_music(&state.root(), &request).await))
}

/// 列出当前项目已生成的成品音乐列表。
#[tauri::command]
pub fn list_project_music_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
) -> IpcResponse<Vec<GeneratedMusicTrack>> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(list_project_generated_music(&state.root(), &slug))
}

/// 读取项目内指定音乐文件的 Data URL 供播放器试听。
#[tauri::command]
pub fn read_project_music_audio_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    file_name: String,
) -> IpcResponse<String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(read_project_music_data_url(&state.root(), &slug, &file_name))
}

/// 将项目内生成的音乐一键导入 ⑤ 有声工坊全局 BGM 库。
#[tauri::command]
pub fn promote_project_music_to_bgm_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    file_name: String,
    mood_tag: String,
) -> IpcResponse<String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(promote_project_music_to_bgm(&state.root(), &slug, &file_name, &mood_tag))
}

/// 单首角色主题曲 AI 重写（返回最新项目详情，歌词自带英文 `[...]` 动态标签）。
#[tauri::command]
pub async fn regenerate_vocal_song_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    direction_id: String,
    song_index: usize,
    singer_name: String,
    user_note: String,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        regenerate_vocal_song(&state.root(), &slug, &direction_id, song_index, &singer_name, &user_note).await,
    ))
}

/// 复用本地 Breeze-TTS-2 为角色一键合成 ~20s 长参考干声 WAV（对接 ACE-Step 20s 上限与 Suno Persona ≥10s 门槛）。
#[tauri::command]
pub async fn synthesize_long_vocal_reference_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    character_id: String,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        synthesize_long_vocal_reference(&state.root(), &slug, &character_id).await,
    ))
}

/// 按最新剧本与用户风格要求整包重做 ④ 的 A/B 双方向配乐方案与纯音乐曲库。
#[tauri::command]
pub async fn regenerate_music_pack_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    user_note: String,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        regenerate_music_pack_from_drama(&state.root(), &slug, &user_note).await,
    ))
}

/// 单首纯音乐底床（BGM）AI 重写曲名、用途、BPM 与生曲提示词。
#[tauri::command]
pub async fn regenerate_bgm_bed_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    direction_id: String,
    bed_index: usize,
    user_note: String,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        regenerate_bgm_bed(&state.root(), &slug, &direction_id, bed_index, &user_note).await,
    ))
}
