//! NovelWriter Studio Tauri 库入口 —— 装配原生工作区状态与模块化命令集。
//!
//! 编码与安全不变量：
//! 1. 具体 IPC 命令按领域拆分在 `commands::{novel_cmds, drama_cmds}`，100% 返回 `IpcResponse<T>`；
//! 2. 所有接收路径或项目标识的命令均先经 `ensure_trusted_window` 与 `path_policy` 校验。

mod accounts;
pub mod audiobook;
pub mod commands;
mod display_cache;
mod file_job;
pub mod happyshrimp;
pub mod storage_probe;
pub mod drama;
pub mod files;
pub mod novel;
pub mod response;
pub mod render_core;
pub mod security;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

use security::config::discover_workspace_root;

/// 桌面宿主共享工作区状态。
pub struct StudioAppState {
    pub workspace_root: Mutex<PathBuf>,
    pub(crate) audio: audiobook::render_job::Slot,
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
        .register_asynchronous_uri_scheme_protocol("nwaudio", audiobook::playback::handle)
        .manage(StudioAppState {
            workspace_root: Mutex::new(workspace_root),
            audio: Default::default(),
        })
        .invoke_handler(tauri::generate_handler![
            commands::writing_account_cmds::writing_account_cmd,
            file_job::control::control_file_job,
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
            commands::novel_cmds::delete_project_cmd,
            commands::novel_cmds::fork_branch_cmd,
            commands::novel_cmds::diagnose_idea_cmd,
            commands::novel_cmds::answer_greenlight_cmd,
            commands::novel_cmds::express_create_cmd,
            commands::novel_cmds::continue_or_pivot_cmd,
            commands::novel_cmds::save_or_polish_chapter_cmd,
            commands::novel_cmds::get_chapter_full_cmd,
            commands::novel_cmds::save_chapter_synopsis_cmd,
            commands::novel_cmds::de_ai_polish_chapter_cmd,
            commands::novel_cmds::proofread_chapter_cmd,
            commands::premise_cmds::get_flavor_menu_cmd,
            commands::premise_cmds::check_reference_ip_cmd,
            commands::premise_cmds::diagnose_premise_cards_cmd,
            commands::premise_cmds::confirm_premise_and_write_cmd,
            commands::premise_cmds::list_chapter_revisions_cmd,
            commands::premise_cmds::restore_chapter_revision_cmd,
            commands::premise_cmds::rewrite_chapters_cmd,
            commands::premise_cmds::quick_fix_chapter_bugs_cmd,
            commands::premise_cmds::save_premise_brief_cmd,
            commands::campaign_cmds::get_campaign_workspace_cmd,
            commands::campaign_cmds::save_campaign_brief_cmd,
            commands::campaign_cmds::save_campaign_asset_cmd,
            commands::campaign_cmds::generate_campaign_pitches_cmd,
            commands::campaign_cmds::import_working_draft_pitch_cmd,
            commands::campaign_cmds::update_campaign_pitch_cmd,
            commands::campaign_cmds::approve_campaign_pitch_cmd,
            commands::campaign_cmds::revoke_campaign_approval_cmd,
            commands::campaign_cmds::build_campaign_delivery_cmd,
            commands::campaign_cmds::confirm_campaign_publish_cmd,
            commands::campaign_cmds::list_ip_campaign_events_cmd,
            commands::campaign_cmds::propose_selection_edit_cmd,
            commands::campaign_cmds::apply_selection_hunks_cmd,
            commands::campaign_cmds::read_request_ledger_cmd,
            commands::short_film_cmds::short_film_get_workspace_cmd,
            commands::short_film_cmds::short_film_init_project_cmd,
            commands::short_film_cmds::short_film_open_project_cmd,
            commands::short_film_cmds::short_film_save_commission_cmd,
            commands::short_film_cmds::short_film_import_source_cmd,
            commands::short_film_cmds::short_film_generate_pitches_cmd,
            commands::short_film_cmds::short_film_recommend_pitches_cmd,
            commands::short_film_cmds::short_film_update_candidate_cmd,
            commands::short_film_cmds::short_film_select_source_cmd,
            commands::short_film_cmds::short_film_revoke_selection_cmd,
            commands::short_film_cmds::short_film_restore_version_cmd,
            commands::short_film_cmds::short_film_preview_skills_cmd,
            commands::short_film_cmds::short_film_refine_candidate_cmd,
            commands::short_film_cmds::short_film_switch_direction_cmd,
            commands::short_film_prod_cmds::short_film_get_production_cmd,
            commands::short_film_prod_cmds::short_film_generate_script_cmd,
            commands::short_film_prod_cmds::short_film_import_script_cmd,
            commands::short_film_prod_cmds::short_film_save_script_cmd,
            commands::short_film_prod_cmds::short_film_generate_storyboard_cmd,
            commands::short_film_prod_cmds::short_film_save_storyboard_cmd,
            commands::short_film_prod_cmds::short_film_restore_production_cmd,
            commands::short_film_prod_cmds::short_film_review_production_cmd,
            commands::film_delivery_cmds::preflight_film_delivery_cmd,
            commands::film_delivery_cmds::get_film_projection_cmd,
            commands::film_delivery_cmds::export_film_delivery_cmd,
            commands::drama_cmds::get_voice_catalogs_cmd,
            commands::drama_cmds::sync_archivist_cmd,
            commands::drama_cmds::list_custom_voices_cmd,
            commands::drama_cmds::save_custom_voice_cmd,
            commands::drama_cmds::delete_custom_voice_cmd,
            commands::drama_cmds::preview_custom_voice_cmd,
            commands::drama_cmds::compile_drama_pack_cmd,
            commands::drama_cmds::director_pending_cmd,
            commands::drama_cmds::recompile_episode_cmd,
            commands::drama_cmds::adapt_episode_prompt_dialects_cmd,
            commands::drama_cmds::save_drama_pack_cmd,
            commands::drama_cmds::save_styled_assets_cmd,
            commands::drama_cmds::save_music_pack_cmd,
            commands::drama_cmds::save_voice_cast_cmd,
            commands::drama_cmds::design_character_voice_cmd,
            commands::drama_cmds::upload_reference_audio_cmd,
            commands::drama_cmds::preview_character_voice_cmd,
            commands::drama_cmds::export_general_pack_cmd,
            commands::drama_cmds::export_bundle_cmd,
            commands::post_cmds::canvas_post_cmd,
            commands::drama_cmds::ai_canvas_sync_target_cmd,
            commands::drama_cmds::ai_canvas_sync_start_cmd,
            commands::drama_cmds::ai_canvas_sync_receipt_cmd,
            commands::drama_cmds::reveal_export_cmd,
            commands::drama_cmds::launch_ai_canvas_cmd,
            commands::ip_vault_cmds::cast_directory_cmd,
            commands::ip_vault_cmds::collect_work_cmd,
            commands::ip_vault_cmds::guest_cast_cmd,
            commands::ip_vault_cmds::save_draft_cast_cmd,
            commands::ip_vault_cmds::dismiss_invite_cmd,
            commands::ip_vault_cmds::list_ip_profiles_cmd,
            commands::ip_vault_cmds::save_ip_profile_cmd,
            commands::ip_vault_cmds::delete_ip_profile_cmd,
            commands::ip_vault_cmds::upload_ip_media_cmd,
            commands::ip_vault_cmds::read_ip_media_cmd,
            commands::ip_vault_cmds::promote_character_to_ip_cmd,
            commands::ip_vault_cmds::sign_actor_cmd,
            commands::ip_vault_cmds::fitting_cmd,
            commands::ip_vault_cmds::fitting_generate_cmd,
            commands::ip_vault_cmds::import_project_to_ip_vault_cmd,
            commands::ip_vault_cmds::generate_ip_merch_concept_cmd,
            commands::ip_vault_cmds::launch_ip_story_project_cmd,
            commands::music_cmds::get_music_settings_cmd,
            commands::music_cmds::arrange_story_sound_cmd,
            commands::music_cmds::preview_story_sound_cmd,
            commands::music_cmds::save_music_settings_cmd,
            commands::music_cmds::probe_music_endpoint_cmd,
            commands::music_cmds::preview_compiled_music_prompt_cmd,
            commands::music_cmds::build_lyria_english_pack_cmd,
            commands::music_cmds::import_project_music_cmd,
            commands::music_cmds::generate_project_music_cmd,
            commands::music_cmds::list_project_music_cmd,
            commands::music_cmds::list_music_versions_cmd,
            commands::music_cmds::choose_music_version_cmd,
            commands::music_cmds::read_project_music_audio_cmd,
            commands::music_cmds::promote_project_music_to_bgm_cmd,
            commands::music_cmds::regenerate_vocal_song_cmd,
            commands::music_cmds::regenerate_music_pack_cmd,
            commands::music_cmds::regenerate_bgm_bed_cmd,
            commands::music_cmds::synthesize_long_vocal_reference_cmd,
            commands::happyshrimp_cmds::happyshrimp_status_cmd,
            commands::happyshrimp_cmds::happyshrimp_login_start_cmd,
            commands::happyshrimp_cmds::happyshrimp_login_cancel_cmd,
            commands::happyshrimp_cmds::happyshrimp_logout_cmd,
            commands::happyshrimp_cmds::happyshrimp_quote_cmd,
            commands::happyshrimp_cmds::happyshrimp_generate_cmd,
            commands::happyshrimp_cmds::happyshrimp_poll_task_cmd,
            commands::happyshrimp_cmds::happyshrimp_history_cmd,
            commands::happyshrimp_cmds::happyshrimp_download_to_project_cmd,
            commands::skills_cmds::list_skills_cmd,
            commands::skills_cmds::read_skill_detail_cmd,
            commands::skills_cmds::save_user_skill_cmd,
            commands::skills_cmds::import_skill_markdown_cmd,
            commands::skills_cmds::import_skill_path_cmd,
            commands::skills_cmds::delete_user_skill_cmd,
            commands::skills_cmds::set_project_enabled_skills_cmd,
            commands::skills_cmds::set_default_enabled_skills_cmd,
            commands::skills_cmds::distill_skill_from_novel_cmd,
            commands::skills_cmds::recommend_director_setup_cmd,
            commands::audiobook_cmds::get_role_proxy_settings_cmd,
            commands::audiobook_cmds::save_role_proxy_settings_cmd,
            commands::model_registry_cmds::get_model_registry_cmd,
            commands::model_registry_cmds::save_model_registry_cmd,
            commands::model_registry_cmds::import_env_to_registry_cmd,
            commands::model_registry_cmds::sync_registry_to_env_cmd,
            commands::model_registry_cmds::fetch_connection_models_cmd,
            commands::model_registry_cmds::test_connection_cmd,
            commands::model_registry_cmds::open_workspace_env_cmd,
            commands::model_registry_cmds::read_runtime_log_cmd,
            commands::model_registry_cmds::clear_runtime_log_cmd,
            commands::audiobook_cmds::get_audio_settings_cmd,
            commands::audiobook_cmds::save_audio_settings_cmd,
            commands::audiobook_cmds::get_audiobook_catalog_cmd,
            commands::audiobook_cmds::list_project_audiobooks_cmd,
            commands::audiobook_cmds::get_audiobook_workspace_cmd,
            commands::audiobook_cmds::compile_audiobook_script_cmd,
            commands::audiobook_cmds::save_audiobook_workspace_cmd,
            commands::audiobook_cmds::render_audiobook_cmd,
            commands::audiobook_cmds::cancel_audiobook_cmd,
            commands::audiobook_cmds::read_audiobook_audio_cmd,
            commands::audiobook_cmds::read_audiobook_line_audio_cmd,
            commands::audiobook_cmds::reroll_audiobook_line_cmd,
            commands::audiobook_cmds::list_fish_voices_cmd,
            commands::audiobook_cmds::preview_audiobook_voice_cmd,
            commands::audiobook_assets_cmds::lookup_fish_voice_cmd,
            commands::audiobook_assets_cmds::save_audiobook_voice_cmd,
            commands::audiobook_assets_cmds::delete_audiobook_voice_cmd,
            commands::audiobook_assets_cmds::import_audiobook_bgm_cmd,
            commands::audiobook_assets_cmds::save_projects_dir_cmd,
            commands::audiobook_assets_cmds::save_ai_canvas_app_path_cmd,
            commands::audiobook_assets_cmds::preview_audiobook_sfx_cmd,
            commands::audiobook_assets_cmds::import_audiobook_sfx_cmd,
            commands::breeze_cmds::get_breeze_settings_cmd,
            commands::breeze_cmds::save_breeze_settings_cmd,
            commands::breeze_cmds::probe_breeze_status_cmd,
            commands::breeze_cmds::breeze_design_character_voice_cmd,
            commands::breeze_cmds::breeze_lock_reference_audio_cmd,
            commands::breeze_cmds::breeze_clear_reference_audio_cmd,
            commands::breeze_cmds::breeze_preview_character_voice_cmd,
        ])
        .setup(|app| {
            let local_data = app.path().app_local_data_dir()?;
            accounts::install(local_data.join("writing-accounts"));
            happyshrimp::install(local_data.join("happyshrimp"));
            novel::llm_log::register_log_app_handle(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("启动 NovelWriter Studio 桌面端失败");
}
