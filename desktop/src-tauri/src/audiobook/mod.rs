//! NovelWriter Studio v0.4 纯 `.mp3` 多角色有声读物工坊核心领域模块。
//!
//! 子模块职责划分（全模块严格遵守 <= 350 行红线）：
//! - `catalog`：跨语言共享预设表、Fish 白名单校验、本地 BGM 情绪库扫描与 ffmpeg 探测；
//! - `script_compiler`：章节 -> 多角色脚本编译与确定性去重呼吸硬化（旁白零标签 + <=22 字短句）；
//! - `tts_clients`：豆包 Seed-TTS 3.0 与 Fish Audio 异步合成、首尾死静修剪与时长探测；
//! - `mixer`：去重呼吸人声总线 + 剧本联动 BGM 包络 + 2:1 闪避母带 `.mp3` 渲染；
//! - `audio_qa`：可选 1 轮 Gemini 盲听质检与定向局部重录；
//! - `pipeline`：端到端有声章节编排、进度广播与成品安全读取。

pub mod anti_breath;
pub mod audio_qa;
pub mod breeze_cast;
pub mod breeze_local;
pub mod casting_director;
pub mod catalog;
pub mod line_ops;
pub mod mixer;
pub mod pipeline;
pub(crate) mod render_job;
mod publication;
pub(crate) mod stream;
pub(crate) mod playback;
pub mod saved_voices;
pub mod script_compiler;
pub mod sfx_matcher;
pub mod store;
pub mod tts_clients;
pub mod verbatim_parser;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoubaoVoicePreset {
    pub id: String,
    pub name: String,
    pub gender: String,
    pub role: String,
    pub tags: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FishModelOption {
    pub id: String,
    pub label: String,
    pub free_tier: bool,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgmMoodOption {
    pub id: String,
    pub label: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgmTrackInfo {
    pub id: String,
    pub name: String,
    pub path: String,
    pub mood: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookCatalogView {
    pub ffmpeg_available: bool,
    pub ffmpeg_path: String,
    pub bgm_library_dir: String,
    pub bgm_tracks: Vec<BgmTrackInfo>,
    pub bgm_moods: Vec<BgmMoodOption>,
    pub sfx_library_dir: String,
    pub sfx_file_count: usize,
    #[serde(default)]
    pub sfx_names: Vec<String>,
    pub doubao_voices: Vec<DoubaoVoicePreset>,
    pub fish_models: Vec<FishModelOption>,
    #[serde(default)]
    pub saved_voices: Vec<saved_voices::SavedAudiobookVoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FishVoiceOption {
    pub id: String,
    pub title: String,
    pub gender: String,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookCharacter {
    pub name: String,
    #[serde(default = "default_gender")]
    pub gender: String,
    #[serde(default = "default_role")]
    pub role: String,
    #[serde(default)]
    pub persona: String,
}

fn default_gender() -> String {
    "male".to_string()
}

fn default_role() -> String {
    "supporting".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookLine {
    #[serde(default)]
    pub index: usize,
    #[serde(default = "default_scene")]
    pub scene: u32,
    pub speaker: String,
    pub text: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "default_bgm_cue")]
    pub bgm_cue: String,
    #[serde(default)]
    pub sfx_cue: String,
    #[serde(default = "default_sfx_position")]
    pub sfx_position: String,
    #[serde(default)]
    pub sfx_anchor: String,
    #[serde(default)]
    pub sfx_only: bool,
    #[serde(default)]
    pub inner_thought: bool,
    #[serde(default = "default_speed")]
    pub speed: f64,
    #[serde(default = "default_gap_ms")]
    pub gap_after_ms: u32,
}

fn default_sfx_position() -> String {
    "auto".to_string()
}

fn default_speed() -> f64 {
    1.0
}

fn default_scene() -> u32 {
    1
}

fn default_bgm_cue() -> String {
    "normal".to_string()
}

fn default_gap_ms() -> u32 {
    220
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCastEntry {
    pub voice_id: String,
    pub voice_name: String,
    pub provider: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookMixConfig {
    #[serde(default = "default_bgm_vol")]
    pub bgm_volume: f64,
    #[serde(default = "default_scene_gap")]
    pub scene_gap_ms: u32,
    #[serde(default = "default_gap_ms")]
    pub default_line_gap_ms: u32,
    #[serde(default = "default_climax_gap")]
    pub climax_gap_after_ms: u32,
    #[serde(default = "default_mute_before")]
    pub mute_pad_before_ms: u32,
    #[serde(default = "default_mute_after")]
    pub mute_pad_after_ms: u32,
    #[serde(default = "default_hp")]
    pub debreath_highpass_hz: u32,
    #[serde(default = "default_gate_th")]
    pub debreath_gate_threshold: f64,
    #[serde(default = "default_gate_ratio")]
    pub debreath_gate_ratio: f64,
    #[serde(default = "default_lufs")]
    pub master_lufs: f64,
}

fn default_bgm_vol() -> f64 { 0.38 }
fn default_scene_gap() -> u32 { 850 }
fn default_climax_gap() -> u32 { 420 }
fn default_mute_before() -> u32 { 180 }
fn default_mute_after() -> u32 { 320 }
fn default_hp() -> u32 { 100 }
fn default_gate_th() -> f64 { 0.018 }
fn default_gate_ratio() -> f64 { 3.5 }
fn default_lufs() -> f64 { -14.0 }

impl Default for AudiobookMixConfig {
    fn default() -> Self {
        Self {
            bgm_volume: 0.38,
            scene_gap_ms: 850,
            default_line_gap_ms: 220,
            climax_gap_after_ms: 420,
            mute_pad_before_ms: 180,
            mute_pad_after_ms: 320,
            debreath_highpass_hz: 100,
            debreath_gate_threshold: 0.018,
            debreath_gate_ratio: 3.5,
            master_lufs: -14.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookScript {
    #[serde(default)]
    pub schema_version: String,
    pub project_slug: String,
    pub chapter_num: u32,
    pub series_title: String,
    pub title: String,
    pub mood: String,
    #[serde(default = "default_mode_full")]
    pub mode: String,
    pub target_duration_sec: u32,
    pub characters: Vec<AudiobookCharacter>,
    pub lines: Vec<AudiobookLine>,
    #[serde(default)]
    pub source_chapter_hash: String,
    #[serde(default)]
    pub compiled_at: String,
}

fn default_mode_full() -> String { "full".to_string() }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookWorkspaceBundle {
    pub script: AudiobookScript,
    pub cast: HashMap<String, VoiceCastEntry>,
    pub mix_config: AudiobookMixConfig,
    pub episode_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookRenderRequest {
    pub slug: String,
    pub chapter_num: u32,
    pub provider: String,
    #[serde(default)]
    pub fish_model: String,
    #[serde(default)]
    pub proxy_override: String,
    #[serde(default = "default_bgm_auto")]
    pub bgm_selection: String,
    #[serde(default = "default_true")]
    pub enable_sfx: bool,
    #[serde(default)]
    pub enable_qa: bool,
    #[serde(default = "default_mode_full")]
    pub mode: String,
    #[serde(default = "default_target_sec")]
    pub target_duration_sec: u32,
    #[serde(default)]
    pub recompile_script: bool,
}

fn default_bgm_auto() -> String { "auto".to_string() }
fn default_true() -> bool { true }
fn default_target_sec() -> u32 { 55 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioQaReport {
    pub round1_score: Option<f64>,
    pub round2_score: Option<f64>,
    pub verdict: String,
    pub summary: String,
    pub repaired: bool,
    pub repaired_line_count: usize,
    pub skipped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookRenderReceipt {
    pub project_slug: String,
    pub chapter_num: u32,
    pub title: String,
    pub provider: String,
    pub fish_model: Option<String>,
    pub mood: String,
    pub line_count: usize,
    pub character_count: usize,
    pub duration_sec: f64,
    pub bgm_used: Option<String>,
    #[serde(default)]
    pub bgm_note: Option<String>,
    #[serde(default)]
    pub sfx_used: Vec<String>,
    pub output_mp3: String,
    pub episode_dir: String,
    pub cast: HashMap<String, VoiceCastEntry>,
    pub qa_report: Option<AudioQaReport>,
    pub rendered_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookEpisodeSummary {
    pub chapter_num: u32,
    pub title: String,
    pub provider: Option<String>,
    pub duration_sec: Option<f64>,
    pub output_mp3: Option<String>,
    pub rendered_at: Option<String>,
    pub has_script: bool,
    pub has_mp3: bool,
    pub qa_score: Option<f64>,
}
