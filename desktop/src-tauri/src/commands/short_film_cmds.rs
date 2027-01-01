//! 短片创作工作流（阶段 0/1）Tauri IPC 命令集 —— 100% 返回固定信封 `IpcResponse<T>`。
//!
//! 关键边界：
//! 1. 本地读写严格经 `file_worker::{READ, project_write}` 隔离限流与根切换校验；
//! 2. 异步模型命令先校验受信窗口并捕获 `ROOT_REVISION`，网络等待期不占磁盘锁，落盘前二次核验根未切换。

use tauri::{AppHandle, State, WebviewWindow};

use crate::drama::short_film::service::{
    generate_short_film_pitches, recommend_short_film_pitches, GenerateShortFilmPitchesInput,
    RecommendShortFilmPitchesInput,
};
use crate::drama::short_film::service_refine::{
    preview_short_film_skills, refine_short_film_candidate, switch_short_film_direction,
    RefineShortFilmCandidateInput, SwitchShortFilmDirectionInput,
};
use crate::drama::short_film::{
    PreviewShortFilmSkillsInput, ShortFilmSkillEvaluation, ShortFilmWorkspaceState,
};
use crate::drama::short_film::store::{
    get_short_film_workspace, save_commission_revision, SaveShortFilmCommissionInput,
};
use crate::drama::short_film::store_init::{
    init_short_film_project, open_short_film_project, InitShortFilmProjectInput,
    OpenShortFilmProjectInput,
};
use crate::drama::short_film::store_mutations::{
    import_source_draft, update_candidate_draft, ImportShortFilmSourceInput,
    UpdateShortFilmCandidateInput,
};
use crate::drama::short_film::store_selection::{
    restore_short_film_version, revoke_short_film_selection, select_short_film_source,
    RestoreShortFilmVersionInput, SelectShortFilmSourceInput,
};
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 纯只读读取短片工作区完整视图（未启用时返回 `enabled: false`）。
#[tauri::command]
pub async fn short_film_get_workspace_cmd(
    window: WebviewWindow,
    slug: String,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::READ
        .tracked(window, "read", move |root, _| get_short_film_workspace(root, &slug))
        .await
}

/// 入口 A：零章新建普通短片项目壳与首版不可变委托（绝不写 `ch_001.md` 或空 `state/brief/`）。
#[tauri::command]
pub async fn short_film_init_project_cmd(
    window: WebviewWindow,
    input: InitShortFilmProjectInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| init_short_film_project(root, input))
        .await
}

/// 入口 B：从既有 `ip_story` 或有有效 Brief 的活动工作区显式打开短片方案。
#[tauri::command]
pub async fn short_film_open_project_cmd(
    window: WebviewWindow,
    input: OpenShortFilmProjectInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| open_short_film_project(root, input))
        .await
}

/// 不可变保存新一版短片委托（含 `expectedRev` 与可选 `syncLatestBrief` / `expectedBriefRev` 校验）。
#[tauri::command]
pub async fn short_film_save_commission_cmd(
    window: WebviewWindow,
    input: SaveShortFilmCommissionInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| save_commission_revision(root, input))
        .await
}

/// 零模型调用直接导入用户已有原稿/梗概（含可选 `expectedCommissionRev` 校验）。
#[tauri::command]
pub async fn short_film_import_source_cmd(
    window: WebviewWindow,
    input: ImportShortFilmSourceInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| import_source_draft(root, input))
        .await
}

/// 显式触发短片创意生成（1/2/3 案或保真整理，零自动重试与换模，延迟返回自动落分支）。
#[tauri::command]
pub async fn short_film_generate_pitches_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: GenerateShortFilmPitchesInput,
) -> Result<IpcResponse<ShortFilmWorkspaceState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = generate_short_film_pitches(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 显式触发独立乱序匿名推荐或可选换序对照（仅作参考，绝不自动选稿或批准）。
#[tauri::command]
pub async fn short_film_recommend_pitches_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: RecommendShortFilmPitchesInput,
) -> Result<IpcResponse<ShortFilmWorkspaceState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = recommend_short_film_pitches(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 手改某份候选梗概（校验乐观锁、追加修订历史、标脏该批旧推荐）。
#[tauri::command]
pub async fn short_film_update_candidate_cmd(
    window: WebviewWindow,
    input: UpdateShortFilmCandidateInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| update_candidate_draft(root, input))
        .await
}

/// 制片人显式选定某候选为当前工作来源（所见即所选，拒绝旧委托批次）。
#[tauri::command]
pub async fn short_film_select_source_cmd(
    window: WebviewWindow,
    input: SelectShortFilmSourceInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| select_short_film_source(root, input))
        .await
}

/// 撤回当前选定工作来源（校验可选 `expectedSelectionId` 防迟到错撤）。
#[tauri::command]
pub async fn short_film_revoke_selection_cmd(
    window: WebviewWindow,
    slug: String,
    reason: String,
    expected_selection_id: Option<String>,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| {
        revoke_short_film_selection(root, &slug, &reason, expected_selection_id.as_deref())
    })
    .await
}

/// 回看历史批次或恢复候选历史修订为新版本（旧批次切回仅供查看或另存）。
#[tauri::command]
pub async fn short_film_restore_version_cmd(
    window: WebviewWindow,
    input: RestoreShortFilmVersionInput,
) -> IpcResponse<ShortFilmWorkspaceState> {
    super::file_worker::project_write(window, move |root, _| restore_short_film_version(root, input))
        .await
}

/// 纯本地 0ms 评估当前委托在指定岗位下实际生效与被冲突护栏跳过的技能清单。
#[tauri::command]
pub async fn short_film_preview_skills_cmd(
    window: WebviewWindow,
    input: PreviewShortFilmSkillsInput,
) -> IpcResponse<ShortFilmSkillEvaluation> {
    super::file_worker::READ
        .tracked(window, "read", move |root, _| preview_short_film_skills(root, input))
        .await
}

/// 显式按用户意见对单稿做定向微调（保留原批次不变，新稿落新不可变批次，零自动重试）。
#[tauri::command]
pub async fn short_film_refine_candidate_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: RefineShortFilmCandidateInput,
) -> Result<IpcResponse<ShortFilmWorkspaceState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = refine_short_film_candidate(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}

/// 显式换方向重出一稿（仅带前案一句话避雷同，零自动重试，`fidelity` 显式拒绝）。
#[tauri::command]
pub async fn short_film_switch_direction_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: SwitchShortFilmDirectionInput,
) -> Result<IpcResponse<ShortFilmWorkspaceState>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    let root_rev = super::file_worker::current_root_revision();
    let res = switch_short_film_direction(Some(&app), &root, input, move || {
        super::file_worker::validate_root_revision(root_rev)
    })
    .await;
    Ok(IpcResponse::from_result(res))
}
