//! 有声读物工坊 IPC 命令集 —— 100% 校验主窗口来源并返回固定信封 `IpcResponse<T>`。

use base64::Engine;
use std::collections::HashMap;
use std::fs;
use tauri::{AppHandle, State, WebviewWindow};

use crate::audiobook::casting_director::fetch_fish_voice_candidates;
use crate::audiobook::catalog::build_catalog_view;
use crate::audiobook::line_ops::{
    read_single_line_audio_uri, reroll_single_line_audio, SingleLineAudioResult,
};
use crate::audiobook::pipeline::{
    clip_cache_name, compile_and_save_script, list_project_audiobooks, load_episode_workspace,
    read_audiobook_mp3_data_uri, render_chapter_audiobook, save_episode_workspace,
};
use crate::audiobook::tts_clients::synthesize_line;
use crate::audiobook::{
    AudiobookCatalogView, AudiobookEpisodeSummary, AudiobookLine, AudiobookMixConfig,
    AudiobookRenderReceipt, AudiobookRenderRequest, AudiobookScript, AudiobookWorkspaceBundle,
    FishVoiceOption, VoiceCastEntry,
};
use crate::novel::llm::emit_progress;
use crate::response::{AppError, IpcResponse};
use crate::security::audio_config::{
    read_masked_audio_settings, resolve_audio_creds, save_audio_settings, AudioSettingsInput,
    MaskedAudioSettings,
};
use crate::security::path_policy::ensure_trusted_window;
use crate::security::role_config::{
    read_masked_role_and_proxy, save_role_and_proxy_settings, MaskedRoleAndProxyView,
    RoleAndProxySettingsInput,
};
use crate::StudioAppState;

/// 读取全局网络代理与五大职能模型配置（脱敏视图）。
#[tauri::command]
pub async fn get_role_proxy_settings_cmd(
    window: WebviewWindow,
) -> IpcResponse<MaskedRoleAndProxyView> {
    super::file_worker::READ.command(window, move |root, _| {
        Ok(read_masked_role_and_proxy(root))
    }).await
}

/// 原子保存全局网络代理与五大职能模型配置（0600 锁定）。
#[tauri::command]
pub async fn save_role_proxy_settings_cmd(
    window: WebviewWindow,
    settings: RoleAndProxySettingsInput,
) -> IpcResponse<MaskedRoleAndProxyView> {
    super::file_worker::WRITE.command(window, move |root, _| {
        save_role_and_proxy_settings(root, settings)
    }).await
}

/// 读取有声工坊脱敏凭据状态（不含任何明文密钥）。
#[tauri::command]
pub async fn get_audio_settings_cmd(
    window: WebviewWindow,
) -> IpcResponse<MaskedAudioSettings> {
    super::file_worker::READ.command(window, move |root, _| {
        Ok(read_masked_audio_settings(root))
    }).await
}

/// 原子保存有声工坊 TTS 密钥、Fish 模型/代理及本地 BGM 目录（0600 锁定）。
#[tauri::command]
pub async fn save_audio_settings_cmd(
    window: WebviewWindow,
    settings: AudioSettingsInput,
) -> IpcResponse<MaskedAudioSettings> {
    super::file_worker::WRITE.command(window, move |root, _| {
        save_audio_settings(root, settings)
    }).await
}

/// 获取有声工坊音色预设、Fish 白名单、本地 BGM 列表与 ffmpeg 就绪状态。
#[tauri::command]
pub async fn get_audiobook_catalog_cmd(
    window: WebviewWindow,
) -> IpcResponse<AudiobookCatalogView> {
    super::file_worker::READ.command(window, move |root, _| {
        Ok(build_catalog_view(root))
    }).await
}

/// 列出指定作品下所有已编译或已渲染的有声读物章节。
#[tauri::command]
pub async fn list_project_audiobooks_cmd(
    window: WebviewWindow,
    slug: String,
) -> IpcResponse<Vec<AudiobookEpisodeSummary>> {
    super::file_worker::READ.command(window, move |root, _| {
        list_project_audiobooks(root, &slug)
    }).await
}

/// 读取指定章节已保存的可编辑有声剧本与配音表。
#[tauri::command]
pub async fn get_audiobook_workspace_cmd(
    window: WebviewWindow,
    slug: String,
    chapter_num: u32,
) -> IpcResponse<Option<AudiobookWorkspaceBundle>> {
    super::file_worker::READ.command(window, move |root, _| {
        load_episode_workspace(root, &slug, chapter_num)
    }).await
}

/// 将指定章节编译为有声读物剧本（默认 `full` 一字不删完整原文，可选 `teaser` 60秒切片）。
#[tauri::command]
pub async fn compile_audiobook_script_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    provider: String,
    mode: Option<String>,
    target_duration_sec: u32,
    proxy_override: Option<String>,
) -> Result<IpcResponse<AudiobookWorkspaceBundle>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    if let Ok(proj) = crate::security::path_policy::resolve_project_dir(&root, &slug, true) {
        if let Err(e) = crate::novel::workspace_descriptor::ensure_workspace_action(&proj, "audiobook") {
            return Ok(IpcResponse::err(e));
        }
    }
    let res = state.audio.run(move |flag, notify| async move {
        let _progress = EndProgress(app.clone(), slug.clone());
        compile_and_save_script(
        Some(&app),
        &root,
        &slug,
        chapter_num,
        &provider,
        mode.as_deref().unwrap_or("full"),
        target_duration_sec.max(25),
        proxy_override.as_deref().unwrap_or(""),
        flag,
        notify,
    )
    .await }).await;
    Ok(IpcResponse::from_result(res))
}

/// 保存用户在前端编辑后的有声剧本、音色映射与混音参数。
#[tauri::command]
pub async fn save_audiobook_workspace_cmd(
    window: WebviewWindow,
    slug: String,
    chapter_num: u32,
    script: AudiobookScript,
    cast: HashMap<String, VoiceCastEntry>,
    mix_config: AudiobookMixConfig,
) -> IpcResponse<AudiobookWorkspaceBundle> {
    use tauri::Manager;
    super::file_worker::project_write(window, move |root, window| {
        window.state::<StudioAppState>().audio.exclusive(|| save_episode_workspace(root, &slug, chapter_num, script, cast, mix_config))
    }).await
}

/// 一键全自动渲染指定章节的纯 `.mp3` 多角色有声读物（支持即时中断与进度推送）。
#[tauri::command]
pub async fn render_audiobook_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    request: AudiobookRenderRequest,
) -> Result<IpcResponse<AudiobookRenderReceipt>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let slug = request.slug.clone();
    if let Ok(proj) = crate::security::path_policy::resolve_project_dir(&root, &slug, true) {
        if let Err(e) = crate::novel::workspace_descriptor::ensure_workspace_action(&proj, "audiobook") {
            return Ok(IpcResponse::err(e));
        }
    }
    let res = state.audio.run(move |flag, notify| async move {
        let _progress = EndProgress(app.clone(), slug);
        render_chapter_audiobook(Some(&app), &root, request, flag, notify).await
    }).await;
    Ok(IpcResponse::from_result(res))
}

/// 立即中断当前正在运行的有声剧本编译或 TTS 渲染任务。
#[tauri::command]
pub fn cancel_audiobook_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<bool> {
    IpcResponse::from_result(ensure_trusted_window(&window).map(|_| {
        if !state.audio.stop() { return false; }
        emit_progress(Some(&app), "", "audiobook", "正在中断有声读物生成任务...", 0);
        true
    }))
}

/// 成品试听使用可撤销票据，旧调用仅可读有界 Data URI。
#[tauri::command]
pub async fn read_audiobook_audio_cmd(
    window: WebviewWindow,
    slug: String,
    audio_path: String,
    ticket: Option<String>,
    close: Option<bool>,
) -> IpcResponse<String> {
    if let Err(e) = ensure_trusted_window(&window) {return IpcResponse::err(e);}
    if close == Some(true) {
        if let Some(key) = ticket { crate::audiobook::playback::close(&key); }
        return IpcResponse::ok(String::new());
    }
    super::file_worker::AUDIO.tracked(window, "audio", move |root, _| {
        if let Some(key) = ticket { return crate::audiobook::playback::open(root,&slug,&audio_path,key); }
        read_audiobook_mp3_data_uri(root, &slug, &audio_path)
    }).await
}

/// 在线拉取 Fish Audio 中文音色下拉清单（复用全局代理），供前端配音表直接点选。
#[tauri::command]
pub async fn list_fish_voices_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> Result<IpcResponse<Vec<FishVoiceOption>>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let creds = resolve_audio_creds(&state.root());
    if creds.fish_audio_api_key.trim().is_empty() {
        return Ok(IpcResponse::err(AppError::creds("未配置 Fish Audio API Key，请先在「配置语音/代理」填入")));
    }
    let items = fetch_fish_voice_candidates(&creds, "")
        .await
        .into_iter()
        .map(|c| FishVoiceOption {
            id: c.id,
            title: c.title,
            gender: c.inferred_gender,
            desc: c.desc,
        })
        .collect();
    Ok(IpcResponse::ok(items))
}

/// 一键试听单个音色（自动缓存至本地临时目录并返回 MP3 Data URI，支持全部 4 大 TTS 引擎）。
#[tauri::command]
pub async fn preview_audiobook_voice_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    provider: String,
    voice_id: String,
    sample_text: Option<String>,
) -> Result<IpcResponse<String>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let prov = provider.trim().to_ascii_lowercase();
    let text = sample_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("您好，这是有声读物角色音色试听，请感受一下当前的声线质感与语速。")
        .chars()
        .take(48)
        .collect::<String>();
    let result = async {
        let voice = voice_id.trim().to_owned();
        let provider = prov.clone();
        let sample = text.clone();
        let (creds, clip, cached) = super::file_worker::AUDIO.run(move || {
            let creds = resolve_audio_creds(&root);
            let cache_dir = root.join("exports").join("_voice_previews");
            fs::create_dir_all(&cache_dir).map_err(|_| AppError::io("无法准备试听缓存目录"))?;
            let model = if provider == "fish" { &creds.fish_audio_model } else { &creds.volcengine_model };
            let clip = cache_dir.join(clip_cache_name(&provider, model, &voice, &sample));
            let cached = crate::audiobook::stream::cached(&clip);
            Ok((creds, clip, cached))
        }).await?;
        if !cached {
            let target=clip.clone();
            let handle=tokio::runtime::Handle::current();
            super::file_worker::AUDIO.run(move || handle.block_on(synthesize_line(&prov, &creds, "", "", voice_id.trim(), &text, &target))).await?;
        }
        super::file_worker::AUDIO.run(move || {
            let bytes = crate::audiobook::stream::small(&clip, 8*1024*1024)?;
            let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
            Ok(format!("data:audio/mpeg;base64,{b64}"))
        }).await
    }.await;
    Ok(IpcResponse::from_result(result))
}

/// 读取有声剧本中指定单句的本地缓存音频（供单行即时回放试听）。
#[tauri::command]
pub async fn read_audiobook_line_audio_cmd(
    window: WebviewWindow,
    slug: String,
    chapter_num: u32,
    line_index: usize,
    provider: String,
    fish_model: Option<String>,
) -> IpcResponse<SingleLineAudioResult> {
    super::file_worker::AUDIO.tracked(window, "audio", move |root, _| {
        read_single_line_audio_uri(root, &slug, chapter_num, line_index, &provider, fish_model.as_deref())
    }).await
}

/// 不换音色、换新随机种子单句重读并覆盖本地缓存；`remix_chapter`/`remix_only` 可零额外配音快速复混替换进整章 `.mp3`。
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn reroll_audiobook_line_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    line_index: usize,
    updated_line: Option<AudiobookLine>,
    provider: String,
    fish_model: Option<String>,
    proxy_override: Option<String>,
    seed: Option<u32>,
    remix_chapter: bool,
    remix_only: Option<bool>,
) -> Result<IpcResponse<SingleLineAudioResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let res = state.audio.run(move |_, _| async move { reroll_single_line_audio(
        &root, &slug, chapter_num, line_index, updated_line, &provider,
        fish_model.as_deref(), proxy_override.as_deref(), seed, remix_chapter, remix_only.unwrap_or(false),
    ).await }).await;
    Ok(IpcResponse::from_result(res))
}


struct EndProgress(AppHandle,String);
impl Drop for EndProgress {
    fn drop(&mut self) { emit_progress(Some(&self.0), &self.1, "idle", "", 0); }
}
