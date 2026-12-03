//! 2×2 普通人设定工坊（Premise Studio）专属 Tauri IPC 命令集 —— 100% 返回 `IpcResponse<T>`。

use serde_json::Value;
use tauri::{AppHandle, State, WebviewWindow};

use crate::novel::detail::ProjectDetail;
use crate::novel::premise_studio::{
    check_reference_familiarity, confirm_premise_and_write, diagnose_premise_cards,
};
use crate::novel::presets::CreationProfile;
use crate::novel::rewriter::{
    list_chapter_revisions, quick_fix_chapter_bugs, restore_chapter_revision, rewrite_chapters,
    ChapterRevision,
};
use crate::novel::writing_rules::{get_flavor_menu, FlavorMenuItem};
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;

/// 获取 7 大爆款爽感配方菜单（读取 `shared/writing_rules/seed_bank.json`）。
#[tauri::command]
pub fn get_flavor_menu_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
) -> IpcResponse<Vec<FlavorMenuItem>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).map(|_| get_flavor_menu(Some(&state.root()))),
    )
}

/// 零幻觉对标作品熟知度自检：知名大 IP 提取底层爽感基因，冷门/重名短剧坦白引导贴简介或选配方。
#[tauri::command]
pub async fn check_reference_ip_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    ref_title: String,
) -> Result<IpcResponse<Value>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        check_reference_familiarity(&root, &ref_title).await,
    ))
}

/// 运行 2×2 二维路由诊断并生成防坍塌 3 档设定卡（支持点选爽感配方、对标 IP 与换一批排重）。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn diagnose_premise_cards_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    raw_idea: String,
    profile: CreationProfile,
    flavor_ids: Vec<String>,
    ref_title: String,
    refresh_cards: bool,
    refresh_feedback: Option<String>,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        diagnose_premise_cards(
            Some(&app),
            &root,
            &slug,
            &raw_idea,
            profile,
            flavor_ids,
            ref_title,
            refresh_cards,
            refresh_feedback.unwrap_or_default(),
        )
        .await,
    ))
}

/// 拍板所选设定卡（或保留高原创原稿），静默执行红队 5 毒刺排雷并直出 v3.1 开篇章节。
#[tauri::command]
pub async fn confirm_premise_and_write_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    selected_tier: String,
    mix_note: String,
    num_chapters: u32,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        confirm_premise_and_write(
            Some(&app),
            &root,
            &slug,
            &selected_tier,
            &mix_note,
            num_chapters,
        )
        .await,
    ))
}

/// 列出指定章节的历史备份快照列表（用于重写后一键撤销恢复）。
#[tauri::command]
pub fn list_chapter_revisions_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
) -> IpcResponse<Vec<ChapterRevision>> {
    IpcResponse::from_result(
        ensure_trusted_window(&window).and_then(|_| list_chapter_revisions(&state.root(), &slug, chapter_num)),
    )
}

/// 恢复指定章节的历史版本快照（恢复前先备份当前稿件）。
#[tauri::command]
pub fn restore_chapter_revision_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
    file_name: String,
) -> IpcResponse<ProjectDetail> {
    IpcResponse::from_result(ensure_trusted_window(&window).and_then(|_| {
        restore_chapter_revision(&state.root(), &slug, chapter_num, &file_name)
    }))
}

/// 推翻重写单章，或从指定章起连带重编并重写至末章（自动备份全部旧稿）。
#[tauri::command]
pub async fn rewrite_chapters_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    from_chapter: u32,
    brief: String,
    cascade: bool,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        rewrite_chapters(Some(&app), &root, &slug, from_chapter, &brief, cascade).await,
    ))
}

/// 一键按 Flash 穿帮审计清单对单章执行定点手术刀修复。
#[tauri::command]
pub async fn quick_fix_chapter_bugs_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    chapter_num: u32,
) -> Result<IpcResponse<ProjectDetail>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        quick_fix_chapter_bugs(Some(&app), &root, &slug, chapter_num).await,
    ))
}
