//! 短剧制片与多模态编译子系统入口 —— 聚合归一化器、三通道音色、美术设定、双方向 BGM 与可调分镜。

pub mod archivist;
pub mod asset_dedup;
pub mod asset_stylist;
pub mod custom_voices;
pub mod music_director;
pub mod music_gen;
pub mod music_prompt_adapter;
pub mod music_providers;
pub mod music_vocal_ops;
pub mod normalizer;
pub mod normalizer_audio;
pub mod shotlist_compiler;
pub mod shotlist_postprocess;
pub mod video_prompt_adapter;
pub mod video_prompt_dialects;
pub mod voice_actions;
pub mod voice_catalog;
pub mod voice_prompt_sanitizer;
