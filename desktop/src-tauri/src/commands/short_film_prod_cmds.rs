//! 短片制作链路（剧本、导入已有剧本、导演分镜、手改保存、历史恢复与按需只读审读）Tauri IPC 命令集。
//!
//! 关键不变量：
//! 1. 100% 返回固定信封 `IpcResponse<FilmProductionState>`；
//! 2. 本地读写经 `file_worker::{READ, project_write}` 限流，异步模型调用无锁等待并在落盘前核验 `ROOT_REVISION`。

use tauri::{AppHandle, State, WebviewWindow};

use crate::drama::short_film::prod_service::{generate_film_script, GenerateFilmScriptInput};
use crate::drama::short_film::prod_service_board::{
    generate_film_storyboard, review_film_production, GenerateFilmStoryboardInput,
    ReviewFilmProductionInput,
};
use crate::drama::short_film::prod_store_board::{
    restore_film_production, save_film_storyboard, RestoreFilmProductionInput,
    SaveFilmStoryboardInput,
};
use crate::drama::short_film::prod_store_state::get_film_production_state;
use crate::drama::short_film::prod_store_write::{
    import_film_script, save_film_script, ImportFilmScriptInput, SaveFilmScriptInput,
};
use crate::drama::short_film::FilmProductionState;
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 纯只读读取短片制作工作区全量视图（剧本/分镜版本、时效、0ms 红灯警示、审读记录与三岗位技能披露）。
#[tauri::command]
pub async fn short_film_get_production_cmd(
    window: WebviewWindow,
    slug: String,
) -> IpcResponse<FilmProductionState> {
    super::file_worker::READ
        .tracked(window, "read", move |root, _| get_film_production_state(root, &slug))
        .await
}

/// 从当前有效选稿生成完整可读短片剧本（不写 `chapters/ch_001.md`，零自动重试）。
#[tauri::command]
pub async fn short_film_generate_script_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: GenerateFilmScriptInput,
) -> Result<IpcResponse<FilmProductionState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = generate_film_script(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 零模型调用直接导入用户已有剧本（可跳过选稿直接建版本并进入导演分镜）。
#[tauri::command]
pub async fn short_film_import_script_cmd(
    window: WebviewWindow,
    input: ImportFilmScriptInput,
) -> IpcResponse<FilmProductionState> {
    super::file_worker::project_write(window, move |root, _| import_film_script(root, input))
        .await
}

/// 人工编辑保存新一版短片剧本（乐观锁保护、保留原始字节与全部历史版本）。
#[tauri::command]
pub async fn short_film_save_script_cmd(
    window: WebviewWindow,
    input: SaveFilmScriptInput,
) -> IpcResponse<FilmProductionState> {
    super::file_worker::project_write(window, move |root, _| save_film_script(root, input))
        .await
}

/// 基于当前活跃剧本生成结构化导演分镜（含 `directorPlan` 前置取舍与 0ms 确定性红灯体检）。
#[tauri::command]
pub async fn short_film_generate_storyboard_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: GenerateFilmStoryboardInput,
) -> Result<IpcResponse<FilmProductionState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = generate_film_storyboard(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 人工编辑保存新一版导演分镜（乐观锁保护；自动重算总时长、资产表与红灯警示，不阻断保存）。
#[tauri::command]
pub async fn short_film_save_storyboard_cmd(
    window: WebviewWindow,
    input: SaveFilmStoryboardInput,
) -> IpcResponse<FilmProductionState> {
    super::file_worker::project_write(window, move |root, _| save_film_storyboard(root, input))
        .await
}

/// 将历史剧本或分镜版本恢复为新的不可变活跃版本（永不删除历史或覆盖手稿）。
#[tauri::command]
pub async fn short_film_restore_production_cmd(
    window: WebviewWindow,
    input: RestoreFilmProductionInput,
) -> IpcResponse<FilmProductionState> {
    super::file_worker::project_write(window, move |root, _| restore_film_production(root, input))
        .await
}

/// 显式按需触发独立只读审读（仅提供建议，绝不注入作者技能、绝不自动改稿或阻断导出）。
#[tauri::command]
pub async fn short_film_review_production_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: ReviewFilmProductionInput,
) -> Result<IpcResponse<FilmProductionState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = review_film_production(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}
