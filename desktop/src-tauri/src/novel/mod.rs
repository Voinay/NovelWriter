//! 小说总编与连载引擎子系统入口 —— 聚合预设配置、设定中枢、机检、落盘、立项、续写与详情视图。

pub mod adaptation_goal;
pub mod cut_length;
pub mod auditor;
pub mod auditor_ai;
pub mod bible_editor;
pub mod bible_v31;
pub mod blueprint_audit;
pub mod chapter_index;
mod chapter_stats;
pub mod chapter_polish;
pub mod continuity_flash;
pub mod detail;
pub mod director_router;
pub mod greenlight;
pub mod json_parser;
pub mod languages;
pub mod ledger_sync;
pub mod llm;
pub mod llm_errors;
pub mod llm_log;
pub mod llm_negotiate;
pub mod llm_protocols;
pub mod llm_stream;
pub(crate) mod premise_intent;
pub mod premise_studio;
pub mod presets;
pub mod rewriter;
pub mod selection_diff;
pub mod selection_edit;
pub mod skills_distill;
pub mod skills_parser;
pub mod skills_routing;
pub mod skills_store;
pub mod storage;
pub mod story_room;
pub mod sync_guard;
pub mod workspace_descriptor;
pub mod writer;
pub mod writing_rules;
#[cfg(test)]
mod llm_errors_tests;
#[cfg(test)]
mod selection_edit_tests;
