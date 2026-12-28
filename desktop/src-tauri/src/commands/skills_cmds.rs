//! 创作者 Skills 系统 Tauri IPC 命令路由（查询、详情、保存、文件/目录导入、删除、项目与默认开关、LLM 小说提炼）。

use tauri::{AppHandle, State, WebviewWindow};

use crate::novel::director_router::{recommend_director_setup, DirectorRecommendation};
use crate::novel::llm::LLMClient;
use crate::novel::presets::CreationProfile;
use crate::novel::skills_distill::{distill_skill_from_novel, DistillSkillRequest};
use crate::novel::skills_store::{
    delete_user_skill, import_skill_from_path, import_skill_markdown, list_skills,
    read_skill_detail, save_user_skill, set_default_enabled_skills, set_project_enabled_skills,
    SaveSkillInput, SkillDetail, SkillSummary,
};
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 列出全部内置 + 个人导入 + 小说提炼 Skills，并标注当前作品与新书默认启用态。
#[tauri::command]
pub fn list_skills_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: Option<String>,
) -> IpcResponse<Vec<SkillSummary>> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(list_skills(&state.root(), slug.as_deref()))
}

/// 读取指定 Skill 的完整正文与 `references/*.md` 列表。
#[tauri::command]
pub fn read_skill_detail_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    skill_id: String,
    slug: Option<String>,
) -> IpcResponse<SkillDetail> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(read_skill_detail(&state.root(), &skill_id, slug.as_deref()))
}

/// 新建或修改用户个人 Skill（内置通用 Skill 只读不可覆盖）。
#[tauri::command]
pub fn save_user_skill_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: SaveSkillInput,
    slug: Option<String>,
) -> IpcResponse<SkillDetail> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(save_user_skill(&state.root(), &input, slug.as_deref()))
}

/// 通过上传的 Markdown 文本导入个人 Skill。
#[tauri::command]
pub fn import_skill_markdown_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    file_name: String,
    content: String,
    slug: Option<String>,
) -> IpcResponse<SkillDetail> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(import_skill_markdown(&state.root(), &file_name, &content, slug.as_deref()))
}

/// 从本地 `.md` 文件或完整 Skill 目录（含 `SKILL.md` 与 `references/*.md`）导入。
#[tauri::command]
pub fn import_skill_path_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    path: String,
    slug: Option<String>,
) -> IpcResponse<SkillDetail> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(import_skill_from_path(&state.root(), &path, slug.as_deref()))
}

/// 删除个人导入或小说提炼的 Skill。
#[tauri::command]
pub fn delete_user_skill_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    skill_id: String,
) -> IpcResponse<bool> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(delete_user_skill(&state.root(), &skill_id))
}

/// 保存指定作品已启用的 Skill 列表。
#[tauri::command]
pub fn set_project_enabled_skills_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    skill_ids: Vec<String>,
) -> IpcResponse<Vec<SkillSummary>> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(set_project_enabled_skills(&state.root(), &slug, &skill_ids))
}

/// 保存新书默认启用的 Skill 列表。
#[tauri::command]
pub fn set_default_enabled_skills_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    skill_ids: Vec<String>,
    slug: Option<String>,
) -> IpcResponse<Vec<SkillSummary>> {
    if let Err(err) = ensure_trusted_window(&window) {
        return IpcResponse::err(err);
    }
    IpcResponse::from_result(set_default_enabled_skills(&state.root(), &skill_ids, slug.as_deref()))
}

/// 交由 LLM 从指定作品的小说章节中提炼可跨书复用的创作 Skill。
#[tauri::command]
pub async fn distill_skill_from_novel_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    request: DistillSkillRequest,
) -> Result<IpcResponse<SkillDetail>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    Ok(IpcResponse::from_result(
        distill_skill_from_novel(Some(&app), &state.root(), &request).await,
    ))
}

/// 由 LLM 导演定调官阅读用户灵感与全部 Skills 清单，返回叙事骨架、开篇入戏法、推荐完结章数与 3~5 个推荐 Skills。
#[tauri::command]
pub async fn recommend_director_setup_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    raw_idea: String,
    profile: CreationProfile,
    flavor_ids: Vec<String>,
) -> Result<IpcResponse<DirectorRecommendation>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let root = state.root();
    let client = LLMClient::new(&root, None);
    Ok(IpcResponse::from_result(
        recommend_director_setup(&client, &raw_idea, &profile, &flavor_ids).await,
    ))
}
