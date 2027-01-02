//! 文件导出与归档子系统入口 —— 分离「标准通用交付导出」与「AI-Canvas 原生深度归档专区」。

pub mod archive_assets;
pub mod archive_media;
pub mod archive_assets_ext;
pub mod archive_audiobook;
pub mod archive_nodes;
pub mod archive_ref_images;
pub mod archive_scene_anchors;
pub mod archive_setup_canvas;
pub mod archive_shotlist;
pub mod archive_v4;
pub mod archive_v4_canonical;
pub mod archive_v4_refs;
pub mod archive_v4_roundtrip;
pub mod archive_video_refs;
pub mod general_export;
pub mod project_archive;
pub mod post;
pub mod story_graph;

pub(crate) mod native_project;
mod verified_output;
pub(crate) mod audio_output;

pub mod film_delivery;
pub mod film_projection_view;
mod film_h3_contract;
mod film_projection;

mod film_visual;

#[cfg(test)]
mod film_unified_tests;
#[cfg(test)]
mod film_audit_tests;
