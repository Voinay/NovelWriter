//! 导演分镜单镜结构、资产表聚合、0ms 确定性红灯与按需只读审读领域类型。
//!
//! 关键不变量：
//! 1. `FilmStoryboardShot` 保留 `asset_refs` 旧语义，可选 `reference_intent` 与 `core_assets` 均为 `skip_serializing_if = "Option::is_none"`；
//! 2. 旧分镜（`core_assets: None` 且各镜 `reference_intent: None`）哈希与既有磁盘存档 100% 逐字节一致；
//! 3. `compute_asset_roster` 严格分离视觉出镜角色（`characters`）与发声说话人（`voice_speakers`）。

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

use super::prod_refs::{is_non_visual_delivery, FilmCoreAsset, FilmShotReferenceIntent};
use super::prod_types::ProductionSourceAnchor;
use super::ShortFilmCallTelemetry;

/// 单镜内明确发声台词。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmShotDialogueLine {
    pub speaker: String,
    pub line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocal_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
}

/// 结构化导演分镜单镜（1:1 映射画面、时码、声音、台词与资产；`asset_refs` 保留显式绑定旧语义）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmStoryboardShot {
    pub shot_id: String,
    pub shot_number: u32,
    pub scene_heading: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub shot_size: String,
    pub camera_movement: String,
    pub visual_action: String,
    #[serde(default)]
    pub dialogue: Vec<FilmShotDialogueLine>,
    pub ambient_sfx: String,
    pub music_cue: String,
    pub subtitle_text: String,
    pub transition: String,
    #[serde(default)]
    pub characters: Vec<String>,
    #[serde(default)]
    pub locations: Vec<String>,
    #[serde(default)]
    pub props: Vec<String>,
    #[serde(default)]
    pub asset_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_intent: Option<FilmShotReferenceIntent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub director_note: Option<String>,
}

/// 分镜聚合资产清单（`characters` 仅收视觉出镜角色，发声说话人单列 `voice_speakers`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmStoryboardAssetRoster {
    pub characters: Vec<String>,
    pub locations: Vec<String>,
    pub props: Vec<String>,
    pub asset_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voice_speakers: Vec<String>,
}

/// 0ms 确定性分镜体检警示。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmStoryboardLintWarning {
    pub code: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot_number: Option<u32>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<BTreeMap<String, serde_json::Value>>,
}

/// 不可变导演分镜修订快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmStoryboardRevision {
    pub storyboard_rev: u32,
    pub title: String,
    pub director_plan: String,
    pub total_duration_sec: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_assets: Option<Vec<FilmCoreAsset>>,
    #[serde(default)]
    pub shots: Vec<FilmStoryboardShot>,
    #[serde(default)]
    pub asset_roster: FilmStoryboardAssetRoster,
    pub raw_text: String,
    #[serde(default)]
    pub parse_warnings: Vec<String>,
    #[serde(default)]
    pub lint_warnings: Vec<FilmStoryboardLintWarning>,
    pub content_sha256: String,
    pub origin: String,
    pub edited_by_user: bool,
    pub source_anchor: ProductionSourceAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_storyboard_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: String,
    pub stale_branch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ShortFilmCallTelemetry>,
}

/// 分镜列表轻量摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmStoryboardSummary {
    pub storyboard_rev: u32,
    pub title: String,
    pub origin: String,
    pub edited_by_user: bool,
    pub shot_count: usize,
    pub total_duration_sec: f64,
    pub error_lint_count: usize,
    pub warning_lint_count: usize,
    pub created_at: String,
    pub stale_branch: bool,
    pub is_active: bool,
}

/// 按需只读审读单条建议。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmReviewFinding {
    pub severity: String,
    pub location: String,
    pub summary: String,
    pub evidence: String,
    pub suggestion: String,
}

/// 按需只读审读持久化记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmReviewRecord {
    pub review_id: String,
    pub target_kind: String,
    pub target_rev: u32,
    pub target_content_sha256: String,
    pub stale_after_edit: bool,
    pub overall_summary: String,
    #[serde(default)]
    pub strengths: Vec<String>,
    #[serde(default)]
    pub findings: Vec<FilmReviewFinding>,
    pub raw_text: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ShortFilmCallTelemetry>,
}

/// 兼容旧签名的分镜规范 SHA-256（等价于 `core_assets = None`）。
pub fn storyboard_content_sha256(
    title: &str,
    director_plan: &str,
    shots: &[FilmStoryboardShot],
) -> String {
    storyboard_content_sha256_with_assets(title, director_plan, shots, None)
}

/// 计算分镜规范 SHA-256：旧稿无 `core_assets` 时与旧载荷逐字节一致，新稿同时保护 `core_assets`。
pub fn storyboard_content_sha256_with_assets(
    title: &str,
    director_plan: &str,
    shots: &[FilmStoryboardShot],
    core_assets: Option<&[FilmCoreAsset]>,
) -> String {
    let payload = match core_assets {
        Some(assets) => json!({
            "title": title,
            "directorPlan": director_plan,
            "coreAssets": assets,
            "shots": shots,
        }),
        None => json!({
            "title": title,
            "directorPlan": director_plan,
            "shots": shots,
        }),
    };
    format!("{:x}", Sha256::digest(serde_json::to_vec(&payload).unwrap_or_default()))
}

/// 聚合全部镜头的视觉出镜角色、场景、道具、显式引用与独立发声人名单（不再将无形声源混入 `characters`）。
pub fn compute_asset_roster(shots: &[FilmStoryboardShot]) -> FilmStoryboardAssetRoster {
    fn push_unique(dst: &mut Vec<String>, seen: &mut HashSet<String>, items: &[String]) {
        for raw in items {
            let clean = raw.trim();
            if !clean.is_empty() && seen.insert(clean.to_string()) {
                dst.push(clean.to_string());
            }
        }
    }
    let mut roster = FilmStoryboardAssetRoster::default();
    let (mut sc, mut sl, mut sp, mut sa, mut sv) = (
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    for shot in shots {
        let resolved = shot.resolve_ref_intent();
        push_unique(&mut roster.characters, &mut sc, &resolved.legacy_characters);
        for d in &shot.dialogue {
            let spk = d.speaker.trim();
            if !spk.is_empty() {
                if sv.insert(spk.to_string()) {
                    roster.voice_speakers.push(spk.to_string());
                }
                if !is_non_visual_delivery(d.delivery.as_deref())
                    && !resolved.voice_only_speakers.iter().any(|v| v == spk)
                    && sc.insert(spk.to_string())
                {
                    roster.characters.push(spk.to_string());
                }
            }
        }
        push_unique(&mut roster.locations, &mut sl, &shot.locations);
        push_unique(&mut roster.props, &mut sp, &shot.props);
        push_unique(&mut roster.asset_refs, &mut sa, &shot.asset_refs);
    }
    roster
}

/// 规范计算分镜总时长（优先取最大结束秒与累计单镜时长的合理值，保留毫秒）。
pub fn compute_total_duration_sec(shots: &[FilmStoryboardShot]) -> f64 {
    let max_end = shots.iter().map(|s| s.end_sec).fold(0.0_f64, f64::max);
    let sum_dur: f64 = shots.iter().map(|s| s.duration_sec.max(0.0)).sum();
    let val = if max_end > 0.0 { max_end } else { sum_dur };
    (val * 1000.0).round() / 1000.0
}
