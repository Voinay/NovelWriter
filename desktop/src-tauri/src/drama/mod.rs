//! 短剧制片与多模态编译子系统入口 —— 聚合归一化器、三通道音色、美术设定、双方向 BGM 与可调分镜。

mod output_rows;
pub(crate) mod h3_sections;
pub(crate) mod film_h3_dialogue;
pub mod archivist;
pub mod asset_dedup;
mod asset_identity;
pub mod asset_gear_policy;
pub mod asset_stylist;
mod continuity;
mod claim_review;
mod shot_review;
mod cue_timing;
pub mod custom_voices;
pub mod director_plan;
mod director_payload;
pub mod episode_context;
pub mod episode_verifier;
pub mod h3_subject_guard;
pub mod actor_launch;
pub mod campaign;
pub mod short_film;
pub mod casting;
pub mod fitting;
pub mod ip_story;
pub mod ip_story_assets;
pub(crate) mod ip_story_draft;
pub mod ip_vault;
pub mod ip_vault_ops;
pub mod music_director;
pub mod story_score;
pub mod music_gen;
pub mod music_versions;
pub mod music_lyria_pack;
pub mod music_prompt_adapter;
pub mod music_providers;
pub mod music_vocal_ops;
pub mod normalizer;
pub mod normalizer_audio;
pub mod plan_remap;
pub mod plot_fidelity;
pub mod production_guards;
pub mod prompt_load_guard;
pub mod prompt_metrics;
pub mod scene_state_guard;
pub mod shotlist_compiler;
pub mod shotlist_postprocess;
mod source_evidence;
mod spatial_evidence;
mod spatial_checks;
mod split_actions;
mod staging;
pub mod storyboard_critic;
mod storyboard_state;
mod trim_policy;
pub mod subshot_compiler;
pub mod video_prompt_adapter;
pub mod video_prompt_dialects;
pub mod voice_actions;
pub mod voice_catalog;
pub mod voice_prompt_sanitizer;
mod voice_requirements;
#[cfg(test)]
mod staging_tests;
#[cfg(test)]
mod p0_regression_tests;
mod visual_review;
mod critic_output;
mod reference_review;

mod screenplay;

/// 自动后期与导演共用成片时钟，保留对白与未完成的连续动作。
pub(crate) fn kept_task_ms(task: &serde_json::Value) -> u64 {
    screenplay::boundaries::task_ms(task)
}
pub(crate) use screenplay::cut_boundary::shot_delivery_notes;
pub(crate) use screenplay::subject_binding::verify_export_v2_block;
