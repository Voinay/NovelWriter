//! 全局 IP 资产库与「IP 独立微故事 / 商业种草」Tauri IPC 命令集 —— 100% 返回 `IpcResponse<T>`。

use tauri::{AppHandle, State, WebviewWindow};

use crate::drama::ip_story::{generate_ip_merch_concept, launch_ip_story_project, LaunchIpStoryInput};
use crate::drama::ip_vault::{
    delete_ip_profile, import_project_to_ip_vault, list_ip_profiles, promote_character_to_ip, read_ip_media_data_url,
    save_ip_profile, upload_ip_media, IpProfile,
};
use crate::novel::detail::ProjectDetail;
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 读取全局全部常驻 IP 档案。
#[tauri::command]
pub async fn list_ip_profiles_cmd(window: WebviewWindow) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::READ.tracked(window, "scan", |root, _| list_ip_profiles(root)).await
}

/// 只登记作品 IP，不复制演员和素材。
#[tauri::command]
pub async fn collect_work_cmd(window: WebviewWindow, slug:String, title:String) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root,_|
        crate::drama::actor_launch::collection::collect(root,&slug,&title)).await
}

/// 预约或撤回单集客串。
#[tauri::command]
pub async fn guest_cast_cmd(window: WebviewWindow, slug:String, request:crate::drama::actor_launch::guest::Request)
 -> IpcResponse<Vec<crate::drama::actor_launch::guest::Guest>> {
    super::file_worker::project_write(window, move |root,_|
        crate::drama::actor_launch::guest::update(root,&slug,request)).await
}

/// 只读剧集选角索引。
#[tauri::command]
pub async fn cast_directory_cmd(window: WebviewWindow, slugs: Vec<String>) -> IpcResponse<Vec<serde_json::Value>> {
    super::file_worker::READ.tracked(window, "scan", move |root, _| {
        Ok(crate::drama::actor_launch::directory(root, &slugs))
    }).await
}

/// 保存立项草案中的演员和故事背景，不触发模型。
#[tauri::command]
pub async fn save_draft_cast_cmd(
    window: WebviewWindow, slug: String, kind: String,
    expected: Option<crate::drama::actor_launch::Invitation>,
    next: Option<crate::drama::actor_launch::Invitation>,
) -> IpcResponse<Option<crate::drama::actor_launch::Invitation>> {
    super::file_worker::project_write(window, move |root, _| {
        crate::drama::actor_launch::save_draft(root, &slug, &kind, expected, next)
    }).await
}

/// 撤回未确认的立项邀请。
#[tauri::command]
pub async fn dismiss_invite_cmd(window: WebviewWindow, slug: String, actor_id: String) -> IpcResponse<()> {
    super::file_worker::project_write(window, move |root, _| {
        crate::drama::actor_launch::dismiss(root, &slug, &actor_id, false)
    }).await
}

/// 保存（新增或更新）单个常驻 IP 档案。
#[tauri::command]
pub async fn save_ip_profile_cmd(window: WebviewWindow, profile: IpProfile) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| save_ip_profile(root, profile)).await
}

/// 删除指定常驻 IP 档案。
#[tauri::command]
pub async fn delete_ip_profile_cmd(window: WebviewWindow, ip_id: String) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| delete_ip_profile(root, &ip_id)).await
}

/// 上传并绑定 IP 成员或主角商品参考图。
#[tauri::command]
pub async fn upload_ip_media_cmd(
    window: WebviewWindow,
    ip_id: String,
    target_kind: String,
    target_id: String,
    file_name: String,
    base64_image: String,
) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| {
        upload_ip_media(root, &ip_id, &target_kind, &target_id, &file_name, &base64_image)
    })
    .await
}

/// 读取 IP 媒体参考图 data URL（用于前端卡片缩略预览）。
#[tauri::command]
pub async fn read_ip_media_cmd(window: WebviewWindow, rel_path: String) -> IpcResponse<String> {
    super::file_worker::READ.tracked(window, "read", move |root, _| read_ip_media_data_url(root, &rel_path)).await
}

/// 将现有小说项目的角色（含锁定参考图）一键晋升入全局 IP 库。
#[tauri::command]
pub async fn promote_character_to_ip_cmd(
    window: WebviewWindow,
    slug: String,
    asset_id: String,
    target_ip_id: Option<String>,
) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| {
        promote_character_to_ip(root, &slug, &asset_id, target_ip_id.as_deref())
    })
    .await
}

/// 按整本小说一键导入为 IP 资产库档案（可自定义名字，自动收录人物、招牌场景、标志道具/武器、图与声纹）。
#[tauri::command]
pub async fn import_project_to_ip_vault_cmd(
    window: WebviewWindow,
    slug: String,
    custom_name: Option<String>,
) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| import_project_to_ip_vault(root, &slug, custom_name.as_deref()))
        .await
}

/// 为指定 IP 自动生成 1 条轻量周边企划卡（含 `#808080` 三视图提示词）并入库。
#[tauri::command]
pub async fn generate_ip_merch_concept_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    ip_id: String,
    idea_hint: String,
) -> Result<IpcResponse<Vec<IpProfile>>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(generate_ip_merch_concept(Some(&app), &root, &ip_id, &idea_hint).await))
}

/// 围绕指定 IP 启动独立微故事 / 周边赋魂 / 创意广告项目（1 个 IP 可开 N 个剧本）。
#[tauri::command]
pub async fn launch_ip_story_project_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: LaunchIpStoryInput,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(launch_ip_story_project(Some(&app), &root, input).await))
}

/// 作品签约只写演员档案，不改变原剧文件。
#[tauri::command]
pub async fn sign_actor_cmd(
    window: WebviewWindow,
    slug: String,
    asset_id: String,
    stage: String,
    performance: String,
    image: bool,
    voice: bool,
    target: Option<String>,
) -> IpcResponse<Vec<IpProfile>> {
    super::file_worker::project_write(window, move |root, _| {
        crate::drama::ip_vault_ops::sign(root, &slug, &asset_id, target.as_deref(), &stage, &performance, image, voice)
    })
    .await
}

/// 本地定妆操作；浏览候选和写入共用同一套目标校验。
#[tauri::command]
pub async fn fitting_cmd(window: WebviewWindow, action: crate::drama::fitting::Action) -> IpcResponse<serde_json::Value> {
    if matches!(action.op.as_str(), "view" | "preview") {
        return super::file_worker::READ.command(window, move |root, _| crate::drama::fitting::operate(root, action)).await;
    }
    super::file_worker::project_write(window, move |root, _| crate::drama::fitting::operate(root, action)).await
}

/// 独立提交一次生成，结果仅写入该资产的候选目录。
#[tauri::command]
pub async fn fitting_generate_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    action: crate::drama::fitting::Action,
) -> Result<IpcResponse<serde_json::Value>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    Ok(IpcResponse::from_result(crate::drama::fitting::generate(state.root(), action).await))
}
