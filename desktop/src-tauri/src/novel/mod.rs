//! 小说总编与连载引擎子系统入口 —— 聚合预设配置、设定中枢、机检、落盘、立项、续写与详情视图。

pub mod auditor;
pub mod auditor_ai;
pub mod bible_editor;
pub mod bible_v31;
pub mod blueprint_audit;
pub mod chapter_index;
pub mod chapter_polish;
pub mod continuity_flash;
pub mod detail;
pub mod greenlight;
pub mod json_parser;
pub mod languages;
pub mod ledger_sync;
pub mod llm;
pub mod llm_protocols;
pub mod premise_studio;
pub mod presets;
pub mod rewriter;
pub mod skills_distill;
pub mod skills_parser;
pub mod skills_store;
pub mod storage;
pub mod sync_guard;
pub mod writer;
pub mod writing_rules;
