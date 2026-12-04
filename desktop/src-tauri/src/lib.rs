//! NovelWriter Studio Tauri 库入口 —— 装配原生工作区状态与模块化命令集。
//!
//! 编码与安全不变量：
//! 1. 具体 IPC 命令按领域拆分在 `commands::{novel_cmds, drama_cmds}`，100% 返回 `IpcResponse<T>`；
//! 2. 所有接收路径或项目标识的命令均先经 `ensure_trusted_window` 与 `path_policy` 校验。

pub mod commands;
pub mod drama;
pub mod files;
pub mod novel;
pub mod response;
pub mod security;

use std::path::PathBuf;
use std::sync::Mutex;

use security::config::discover_workspace_root;

/// 桌面宿主共享工作区状态。
pub struct StudioAppState {
    pub workspace_root: Mutex<PathBuf>,
}

impl StudioAppState {
    pub fn root(&self) -> PathBuf {
        self.workspace_root
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| discover_workspace_root())
    }
}

/// 启动 Tauri 2 主应用实例。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let workspace_root = discover_workspace_root();
    tauri::Builder::default()
        .manage(StudioAppState {
            workspace_root: Mutex::new(workspace_root),
        })
        .invoke_handler(tauri::generate_handler![
            commands::novel_cmds::get_studio_settings,
            commands::novel_cmds::save_studio_settings_cmd,
            commands::novel_cmds::fetch_provider_models_cmd,
            commands::novel_cmds::get_genre_presets_cmd,
            commands::novel_cmds::get_content_languages_cmd,
            commands::novel_cmds::list_projects_cmd,
            commands::novel_cmds::get_project_detail_cmd,
            commands::novel_cmds::import_external_novel_cmd,
            commands::novel_cmds::save_story_bible_cmd,
            commands::novel_cmds::rename_project_title_cmd,
            commands::novel_cmds::fork_branch_cmd,
            commands::novel_cmds::diagnose_idea_cmd,
            commands::novel_cmds::answer_greenlight_cmd,
            commands::novel_cmds::express_create_cmd,
            commands::novel_cmds::continue_or_pivot_cmd,
            commands::novel_cmds::save_or_polish_chapter_cmd,
            commands::novel_cmds::get_chapter_full_cmd,
            commands::novel_cmds::save_chapter_synopsis_cmd,
            commands::premise_cmds::get_flavor_menu_cmd,
            commands::premise_cmds::check_reference_ip_cmd,
            commands::premise_cmds::diagnose_premise_cards_cmd,
            commands::premise_cmds::confirm_premise_and_write_cmd,
            commands::premise_cmds::list_chapter_revisions_cmd,
            commands::premise_cmds::restore_chapter_revision_cmd,
            commands::premise_cmds::rewrite_chapters_cmd,
            commands::premise_cmds::quick_fix_chapter_bugs_cmd,
            commands::drama_cmds::get_voice_catalogs_cmd,
            commands::drama_cmds::sync_archivist_cmd,
            commands::drama_cmds::list_custom_voices_cmd,
            commands::drama_cmds::save_custom_voice_cmd,
            commands::drama_cmds::delete_custom_voice_cmd,
            commands::drama_cmds::preview_custom_voice_cmd,
            commands::drama_cmds::compile_drama_pack_cmd,
            commands::drama_cmds::recompile_episode_cmd,
            commands::drama_cmds::save_drama_pack_cmd,
            commands::drama_cmds::save_styled_assets_cmd,
            commands::drama_cmds::save_music_pack_cmd,
            commands::drama_cmds::save_voice_cast_cmd,
            commands::drama_cmds::design_character_voice_cmd,
            commands::drama_cmds::upload_reference_audio_cmd,
            commands::drama_cmds::preview_character_voice_cmd,
            commands::drama_cmds::export_general_pack_cmd,
            commands::drama_cmds::export_bundle_cmd,
            commands::drama_cmds::ai_canvas_sync_target_cmd,
            commands::drama_cmds::ai_canvas_sync_start_cmd,
            commands::drama_cmds::ai_canvas_sync_receipt_cmd,
            commands::drama_cmds::reveal_export_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("启动 NovelWriter Studio 桌面端失败");
}
