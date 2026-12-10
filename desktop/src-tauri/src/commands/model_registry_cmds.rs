//! 模型中心（可复用 API 接入源、模型池、职能绑定、多协议模型拉取与 `.env` 打开）IPC 命令。

use tauri::{State, WebviewWindow};

use crate::novel::llm_log::{clear_project_runtime_logs, read_project_runtime_logs, StudioLogEvent};
use crate::response::IpcResponse;
use crate::security::model_discovery::{
    fetch_models_for_connection, test_connection_endpoint, ConnectionTestResult,
};
use crate::security::model_registry::{
    read_masked_model_registry, save_model_registry, MaskedModelRegistryView, ModelRegistryInput,
};
use crate::security::model_registry_env::{
    import_env_into_registry, open_workspace_env_file, sync_registry_to_env,
};
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 读取模型中心脱敏视图（接入源列表、可复用模型池、职能绑定与实时生效链）。
#[tauri::command]
pub fn get_model_registry_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<MaskedModelRegistryView> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).map(|_| read_masked_model_registry(&state.root())),
    )
}

/// 保存模型中心配置（接入源 + 可复用模型库 + 职能绑定）。
#[tauri::command]
pub fn save_model_registry_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    registry: ModelRegistryInput,
) -> IpcResponse<MaskedModelRegistryView> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| save_model_registry(&state.root(), registry)),
    )
}

/// 一键将工作区 `.env` / `prototype/.env` 的网关与模型导入模型中心。
#[tauri::command]
pub fn import_env_to_registry_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<MaskedModelRegistryView> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| import_env_into_registry(&state.root())),
    )
}

/// 将模型中心当前生效的主网关与核心槽位原地同步回写到工作区 `.env`（保留其余注释与变量）。
#[tauri::command]
pub fn sync_registry_to_env_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<String> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| sync_registry_to_env(&state.root())),
    )
}

/// 按指定协议（OpenAI Chat/Responses、Gemini、Anthropic）为单个接入源拉取可用模型列表。
#[tauri::command]
pub async fn fetch_connection_models_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    protocol: String,
    base_url: String,
    api_key_override: Option<String>,
    provider_id: Option<String>,
) -> Result<IpcResponse<Vec<String>>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        fetch_models_for_connection(&root, &protocol, &base_url, api_key_override.as_deref(), provider_id.as_deref()).await,
    ))
}

/// 轻量测试 API 接入源连通性（不消耗生成 Token，返回耗时与状态）。
#[tauri::command]
pub async fn test_connection_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    protocol: String,
    base_url: String,
    api_key_override: Option<String>,
    provider_id: Option<String>,
) -> Result<IpcResponse<ConnectionTestResult>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        test_connection_endpoint(&root, &protocol, &base_url, api_key_override.as_deref(), provider_id.as_deref()).await,
    ))
}

/// 直接在系统编辑器打开工作区 `.env`（或在 Finder / 资源管理器中定位），方便查看或编辑。
#[tauri::command]
pub fn open_workspace_env_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    open_directly: bool,
) -> IpcResponse<String> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| open_workspace_env_file(&state.root(), open_directly)),
    )
}

/// 读取指定项目的持久化运行日志（最近 N 条，供前端「运行日志」抽屉回看）。
#[tauri::command]
pub fn read_runtime_log_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    tail_lines: Option<usize>,
) -> IpcResponse<Vec<StudioLogEvent>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window)
            .and_then(|_| read_project_runtime_logs(&state.root(), &slug, tail_lines.unwrap_or(150))),
    )
}

/// 清空指定项目的持久化运行日志。
#[tauri::command]
pub fn clear_runtime_log_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
) -> IpcResponse<()> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| clear_project_runtime_logs(&state.root(), &slug)),
    )
}
