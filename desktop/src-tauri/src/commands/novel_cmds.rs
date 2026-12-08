//! 小说立项、设定中枢与连载写作 IPC 命令集 —— 100% 返回固定信封 `IpcResponse<T>`。

use serde_json::Value;
use tauri::{AppHandle, State, WebviewWindow};

use crate::novel::bible_editor::{rename_project_title, save_story_bible_and_settings};
use crate::novel::chapter_index::{load_single_chapter, save_chapter_synopsis};
use crate::novel::chapter_polish::{
    de_ai_polish_chapter, proofread_chapter_for_platform, DeAiPolishResult, ProofreadReport,
};
use crate::novel::detail::{
    get_project_detail, list_projects, ChapterFull, ProjectDetail, ProjectOverview,
};
use crate::novel::greenlight::{answer_greenlight_and_maybe_write, diagnose_idea};
use crate::novel::languages::{get_supported_content_languages, ContentLanguageOption};
use crate::novel::presets::{
    get_genre_presets, import_external_novel, CreationProfile, GenrePreset,
};
use crate::novel::storage::fork_project_branch;
use crate::novel::writer::{continue_or_pivot, express_create, save_or_polish_chapter};
use crate::response::IpcResponse;
use crate::security::config::{
    read_masked_settings, save_studio_settings, MaskedSettingsView, StudioSettingsInput,
};
use crate::security::model_discovery::fetch_provider_models;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 读取脱敏后的模型槽位与密钥配置状态。
#[tauri::command]
pub fn get_studio_settings(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<MaskedSettingsView> {
    IpcResponse::from_result(ensure_trusted_window(&window).map(|_| read_masked_settings(&state.root())))
}

/// 保存模型槽位与 API Key。
#[tauri::command]
pub fn save_studio_settings_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    settings: StudioSettingsInput,
) -> IpcResponse<MaskedSettingsView> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| save_studio_settings(&state.root(), settings)))
}

/// 通过 Rust 侧探测 OpenAI 兼容端点 `/models` 返回可用模型列表。
#[tauri::command]
pub async fn fetch_provider_models_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    base_url: String,
    api_key_override: Option<String>,
) -> Result<IpcResponse<Vec<String>>, String> {
    if let Err(err) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(err));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        fetch_provider_models(&root, &base_url, api_key_override.as_deref()).await,
    ))
}

/// 获取 11 大平级题材预设与推荐导向目录。
#[tauri::command]
pub fn get_genre_presets_cmd(window: WebviewWindow) -> IpcResponse<Vec<GenrePreset>> {
    IpcResponse::from_result(ensure_trusted_window(&window).map(|_| get_genre_presets()))
}

/// 获取支持的作品创作与出海输出目标语种清单（中/繁/英/日/韩/西/德）。
#[tauri::command]
pub fn get_content_languages_cmd(
    window: WebviewWindow,
) -> IpcResponse<Vec<ContentLanguageOption>> {
    IpcResponse::from_result(ensure_trusted_window(&window).map(|_| get_supported_content_languages()))
}

/// 获取左侧书架全部项目摘要列表。
#[tauri::command]
pub fn list_projects_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<Vec<ProjectOverview>> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| list_projects(&state.root())))
}

/// 加载单个项目的完整五工作区详情数据。
#[tauri::command]
pub fn get_project_detail_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| get_project_detail(&state.root(), &slug)))
}

/// 导入本地现成小说 `.txt` / `.md` 文本创建新项目。
#[tauri::command]
pub fn import_external_novel_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    series_title: String,
    raw_manuscript: String,
    profile: CreationProfile,
) -> IpcResponse<ProjectOverview> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        import_external_novel(&state.root(), &slug, &series_title, &raw_manuscript, profile)
    }))
}

/// 保存全局「作品设定与规则抽屉」（Story Bible、CreationProfile 与防吃书账本）。
#[tauri::command]
pub fn save_story_bible_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    story_bible: Value,
    creation_profile: Option<CreationProfile>,
    ledger_override: Option<Value>,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        save_story_bible_and_settings(&state.root(), &slug, story_bible, creation_profile, ledger_override)
    }))
}

/// 轻量修改作品书名并同步更新 `story_bible.json`、`project.json` 与合集标题。
#[tauri::command]
pub fn rename_project_title_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    new_title: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| rename_project_title(&state.root(), &slug, &new_title)),
    )
}

/// 从任意已写章节一键分叉创建平行宇宙分支项目。
#[tauri::command]
pub fn fork_branch_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    source_slug: String,
    up_to_chapter: u32,
    new_slug: String,
    branch_note: String,
) -> IpcResponse<ProjectOverview> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        fork_project_branch(&state.root(), &source_slug, up_to_chapter, &new_slug, &branch_note)
    }))
}

/// 运行双轨立项体检并生成首轮 A/B/C 选择卡（仅限 0 章新书）。
#[tauri::command]
pub async fn diagnose_idea_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    raw_idea: String,
    profile: CreationProfile,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(diagnose_idea(Some(&app), &root, &slug, &raw_idea, profile).await))
}

/// 提交立项选择题拍板结果；完成问答后自动立项开写。
#[tauri::command]
pub async fn answer_greenlight_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    choice: String,
    chapters_to_write: u32,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        answer_greenlight_and_maybe_write(Some(&app), &root, &slug, &choice, chapters_to_write).await,
    ))
}

/// 省心一键直出开篇（仅限 0 章新书）。
#[tauri::command]
pub async fn express_create_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    raw_idea: String,
    num_chapters: u32,
    profile: CreationProfile,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        express_create(Some(&app), &root, &slug, &raw_idea, num_chapters, profile).await,
    ))
}

/// 连载常规续写或中途混搭大改向（支持本批字数覆盖）。
#[tauri::command]
pub async fn continue_or_pivot_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    mode: String,
    num_new_chapters: u32,
    user_brief: String,
    target_words_override: Option<u32>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        continue_or_pivot(Some(&app), &root, &slug, &mode, num_new_chapters, &user_brief, target_words_override).await,
    ))
}

/// 手动保存修改后的章节正文，或附带导演指令执行 AI 精修。
#[tauri::command]
pub async fn save_or_polish_chapter_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    new_text: String,
    instruction: Option<String>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        save_or_polish_chapter(&root, &slug, chapter_num, &new_text, instruction.as_deref()).await,
    ))
}

/// 按章号即时按需读取单章完整正文（供千章长篇极速切章使用）。
#[tauri::command]
pub fn get_chapter_full_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
) -> IpcResponse<ChapterFull> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| load_single_chapter(&state.root(), &slug, chapter_num)),
    )
}

/// 保存或修订指定章节的剧情简要与章末钩子备注。
#[tauri::command]
pub fn save_chapter_synopsis_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    synopsis: String,
    hook_note: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        save_chapter_synopsis(&state.root(), &slug, chapter_num, &synopsis, &hook_note)
    }))
}

/// 单章一键去 AI 味精修（`gentle` 轻度 / `deep` 深度），返回改前/改后 AI 味指数与快照。
#[tauri::command]
pub async fn de_ai_polish_chapter_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    mode: String,
) -> Result<IpcResponse<DeAiPolishResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        de_ai_polish_chapter(Some(&app), &root, &slug, chapter_num, &mode).await,
    ))
}

/// 单章投稿前错别字与敏感/体例合规体检（支持通用/番茄/起点/知乎盐选）。
#[tauri::command]
pub async fn proofread_chapter_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    platform: String,
) -> Result<IpcResponse<ProofreadReport>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        proofread_chapter_for_platform(Some(&app), &root, &slug, chapter_num, &platform).await,
    ))
}
