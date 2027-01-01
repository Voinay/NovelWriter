//! 短片候选批次、匿名推荐、选定来源、待核清单与工作区视图类型定义。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::types::{
    ShortFilmCallTelemetry, ShortFilmCommission, ShortFilmPitchMode, ShortFilmRecommendMode,
    ShortFilmVerdictKind,
};
use crate::novel::workspace_descriptor::WorkspaceDescriptor;

/// 候选修订历史快照（供手改留痕、回看与恢复）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateRevisionSnapshot {
    pub candidate_rev: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea_line: Option<String>,
    pub synopsis: String,
    pub content_sha256: String,
    pub edited_by_user: bool,
    pub saved_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// 单个短片梗概候选。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmCandidate {
    pub candidate_id: String,
    pub slot_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea_line: Option<String>,
    pub synopsis: String,
    pub raw_text: String,
    pub candidate_rev: u32,
    pub content_sha256: String,
    pub edited_by_user: bool,
    #[serde(default)]
    pub check_findings: Vec<String>,
    #[serde(default)]
    pub revisions: Vec<CandidateRevisionSnapshot>,
}

/// 不可变候选批次快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmBatch {
    pub batch_id: String,
    pub commission_rev: u32,
    pub commission_hash: String,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_mode: Option<ShortFilmPitchMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub stale_branch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    #[serde(default)]
    pub parse_warnings: Vec<String>,
    pub candidates: Vec<ShortFilmCandidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ShortFilmCallTelemetry>,
}

/// 批次列表轻量摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmBatchSummary {
    pub batch_id: String,
    pub commission_rev: u32,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_mode: Option<ShortFilmPitchMode>,
    pub candidate_count: usize,
    pub created_at: String,
    pub stale_branch: bool,
    pub is_active: bool,
}

/// 盲选对单份候选的独立读稿备注。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CandidateReadNote {
    pub candidate_id: String,
    pub highlight: String,
    pub gap_or_condition: String,
    pub risk_notes: Vec<String>,
}

/// 单轮匿名选稿记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationRound {
    pub round_index: u32,
    pub blind_map: BTreeMap<String, String>,
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_pick_id: Option<String>,
    #[serde(default)]
    pub acceptable_ids: Vec<String>,
    #[serde(default)]
    pub excluded_ids: Vec<String>,
    pub key_reason: String,
    #[serde(default)]
    pub candidate_notes: BTreeMap<String, CandidateReadNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ShortFilmCallTelemetry>,
}

/// 匿名推荐聚合记录（绝不自动采纳或批准）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationRecord {
    pub recommendation_id: String,
    pub batch_id: String,
    pub commission_rev: u32,
    pub mode: ShortFilmRecommendMode,
    pub created_at: String,
    pub stale_after_edit: bool,
    pub verdict: ShortFilmVerdictKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_pick_id: Option<String>,
    #[serde(default)]
    pub acceptable_ids: Vec<String>,
    #[serde(default)]
    pub excluded_ids: Vec<String>,
    pub summary_reason: String,
    #[serde(default)]
    pub candidate_notes: BTreeMap<String, CandidateReadNote>,
    pub rounds: Vec<RecommendationRound>,
}

/// 当前选定工作来源（非商业批准，不写 `ch_001.md`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmSelection {
    pub selection_id: String,
    pub commission_rev: u32,
    pub commission_hash: String,
    pub batch_id: String,
    pub candidate_id: String,
    pub candidate_rev: u32,
    pub content_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea_line: Option<String>,
    pub synopsis: String,
    pub selected_at: String,
    pub note: String,
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<String>,
}

/// 旁路持久化待核清单条目。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCheckItem {
    pub check_id: String,
    pub kind: String,
    pub status: String,
    pub source_stage: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_candidate_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 所见即所改 / 所见即所选 乐观锁守卫。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmMatchGuard {
    pub expected_batch_id: String,
    pub expected_candidate_rev: u32,
    pub expected_content_sha256: String,
}

/// 商业 Brief 同步状态。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BriefSyncState {
    pub linked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_brief_rev: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_brief_rev: Option<u32>,
    pub outdated: bool,
    pub latest_brief_valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// 磁盘主指针 `state/short_film/manifest.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmManifest {
    pub schema_version: String,
    pub enabled: bool,
    pub current_commission_rev: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_batch_id: Option<String>,
    pub updated_at: String,
}

/// 短片工作区完整响应视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmWorkspaceState {
    pub slug: String,
    pub enabled: bool,
    pub workspace: WorkspaceDescriptor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_commission: Option<ShortFilmCommission>,
    #[serde(default)]
    pub commission_revisions: Vec<u32>,
    pub brief_sync: BriefSyncState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_batch: Option<ShortFilmBatch>,
    #[serde(default)]
    pub batches: Vec<ShortFilmBatchSummary>,
    #[serde(default)]
    pub recommendations: Vec<RecommendationRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_selection: Option<ShortFilmSelection>,
    pub selection_outdated: bool,
    #[serde(default)]
    pub pending_checks: Vec<PendingCheckItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_branch_batch_id: Option<String>,
}
