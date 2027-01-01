//! HappyShrimp 官网账号授权与音乐生成 Tauri IPC 命令路由。
//!
//! 安全不变量：
//! 1. 所有命令均经 `ensure_trusted_window` 校验并返回固定 `IpcResponse<T>` 信封；
//! 2. 令牌永不离开 Rust 侧与系统安全存储，前端仅接收脱敏状态、报价与任务元数据。

use serde_json::json;
use tauri::{Emitter, State, WebviewWindow};

use crate::drama::music_gen::GeneratedMusicTrack;
use crate::happyshrimp::api::{quote_generation, submit_confirmed};
use crate::happyshrimp::tasks::{download_song_to_project, list_history, poll_generation};
use crate::happyshrimp::{
    installed, HappyShrimpGeneration, HappyShrimpHistoryPage, HappyShrimpMusicInput,
    HappyShrimpQuote, HappyShrimpRegion, HappyShrimpStatusView,
};
use crate::response::{AppError, IpcResponse};
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

fn require_runtime() -> Result<std::sync::Arc<crate::happyshrimp::HappyShrimpRuntime>, AppError> {
    installed().ok_or_else(|| AppError::io("HappyShrimp 授权服务尚未就绪，请重启应用。"))
}

/// 读取当前站点的 HappyShrimp 脱敏登录态、会员权益、积分余额与可用模型。
#[tauri::command]
pub async fn happyshrimp_status_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: Option<HappyShrimpRegion>,
    refresh: Option<bool>,
) -> Result<IpcResponse<HappyShrimpStatusView>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    Ok(IpcResponse::from_result(
        rt.status(&state.root(), region, refresh.unwrap_or(true)).await,
    ))
}

/// 发起系统浏览器 PKCE 回环登录，并在监听就绪后立即向前端推送可复制的官网授权链接。
#[tauri::command]
pub async fn happyshrimp_login_start_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
) -> Result<IpcResponse<HappyShrimpStatusView>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let win_clone = window.clone();
    let res = rt
        .login(&state.root(), region, move |auth_url| {
            let _ = win_clone.emit(
                "happyshrimp-auth-url",
                json!({ "region": region.as_str(), "authUrl": auth_url }),
            );
        })
        .await;
    Ok(IpcResponse::from_result(res))
}

/// 取消等待中的 HappyShrimp 浏览器登录会话。
#[tauri::command]
pub async fn happyshrimp_login_cancel_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
) -> Result<IpcResponse<HappyShrimpStatusView>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    rt.cancel_login(region);
    Ok(IpcResponse::from_result(
        rt.status(&state.root(), Some(region), false).await,
    ))
}

/// 退出指定站点的 HappyShrimp 账号并清空本机安全存储中的令牌。
#[tauri::command]
pub async fn happyshrimp_logout_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
    all_devices: Option<bool>,
) -> Result<IpcResponse<HappyShrimpStatusView>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    Ok(IpcResponse::from_result(
        rt.logout(&state.root(), region, all_devices.unwrap_or(false)).await,
    ))
}

/// 免费报价接口（不扣积分）：返回折后总积分、当前余额与余额是否充足。
#[tauri::command]
pub async fn happyshrimp_quote_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: HappyShrimpMusicInput,
) -> Result<IpcResponse<HappyShrimpQuote>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let client = rt.client_for(input.region, &state.root());
    Ok(IpcResponse::from_result(quote_generation(&client, &input).await))
}

/// 用户明确确认报价后提交音乐生成任务（带 `max_credits` 上限校验，严禁静默重试）。
#[tauri::command]
pub async fn happyshrimp_generate_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: HappyShrimpMusicInput,
    max_credits: f64,
    profile_id: String,
    version_id: String,
) -> Result<IpcResponse<HappyShrimpGeneration>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let client = rt.client_for(input.region, &state.root());
    Ok(IpcResponse::from_result(
        submit_confirmed(&client, &input, max_credits, Some((&profile_id, &version_id))).await,
    ))
}

/// 轮询查询生成任务状态与各曲 `songs[].bizId`。
#[tauri::command]
pub async fn happyshrimp_poll_task_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
    generation_id: String,
) -> Result<IpcResponse<HappyShrimpGeneration>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let client = rt.client_for(region, &state.root());
    Ok(IpcResponse::from_result(
        poll_generation(&client, &generation_id).await,
    ))
}

/// 查询当前账号最近生成历史（便于状态恢复或 `SUBMIT_OUTCOME_UNKNOWN` 后核查）。
#[tauri::command]
pub async fn happyshrimp_history_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<IpcResponse<HappyShrimpHistoryPage>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let client = rt.client_for(region, &state.root());
    Ok(IpcResponse::from_result(
        list_history(&client, limit.unwrap_or(10), cursor.as_deref()).await,
    ))
}

/// 下载指定已完成的歌曲到本地项目 `drama/music/` 并返回可播放音频记录。
#[tauri::command]
pub async fn happyshrimp_download_to_project_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    region: HappyShrimpRegion,
    slug: String,
    track_id: String,
    title: String,
    song_id: String,
    format: Option<String>,
) -> Result<IpcResponse<GeneratedMusicTrack>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let rt = match require_runtime() {
        Ok(r) => r,
        Err(err) => return Ok(IpcResponse::err(err)),
    };
    let root = state.root();
    let client = rt.client_for(region, &root);
    Ok(IpcResponse::from_result(
        download_song_to_project(
            &client,
            &root,
            &slug,
            &track_id,
            &title,
            &song_id,
            format.as_deref().unwrap_or("MP3"),
            120,
        )
        .await,
    ))
}
