//! IP 商业活动、节日宣传与单元短故事双轨子系统 —— 承载版本化 Brief、三案比稿、批准闸门与可追溯交付。
//!
//! 核心隔离边界：
//! 1. 原始 Brief 不可变落盘至 `state/brief/rev_NNNN.json`，绝不由摘要反向覆盖；
//! 2. 临时品牌 Logo/商品/法务材料仅存于 `state/campaign_assets/`，严禁写入全局 `.ip_vault.json`；
//! 3. 每次比稿批次与每次批准记录均不可变留痕，交付包严格只读取批准时冻结的字节快照。

pub mod approval;
pub mod brief;
pub mod cast_handoff;
pub mod checks;
pub mod commit;
pub mod delivery;
pub mod locks;
pub mod pitches;
pub mod prompt;
pub mod publish;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_cast_handoff;
#[cfg(test)]
mod tests_guard;
#[cfg(test)]
mod tests_handoff_compat;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 活动/作品基础身份与归属（主 IP、联名 IP 与审核责任人分开记录）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BriefIdentity {
    pub title: String,
    pub project_mode: String,
    pub story_type: String,
    pub primary_ip_id: Option<String>,
    pub primary_ip_name: Option<String>,
    pub co_ip_ids: Vec<String>,
    pub audience: String,
    pub channels: Vec<String>,
    pub content_language: String,
    pub owner_reviewer: String,
}

/// 单个参演角色/演员的身份模式与独立授权边界（不以姓名做主键）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CastRightEntry {
    pub actor_id: Option<String>,
    pub member_id: Option<String>,
    pub role_name: String,
    /// `"self"`（原角色本色）| `"role"`（演员改演新角）| `"new_character"`（原创临时角色）
    pub cast_mode: String,
    pub non_human: bool,
    pub portrait_authorized: bool,
    pub voice_authorized: bool,
    pub channel_authorized: bool,
    pub exclusivity_note: String,
    pub valid_until: Option<String>,
    pub revoked: bool,
}

/// 声音与对白约束（无对白、无角色发声、无旁白、无音效分别独立声明）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundConstraint {
    pub no_dialogue: bool,
    pub no_character_voice: bool,
    pub no_narration: bool,
    pub no_sfx: bool,
    pub require_spoken_pitch: bool,
}

/// 单条可追溯商业卖点或强制约束（携带稳定 `requirement_id`）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaimItem {
    pub requirement_id: String,
    pub text: String,
    pub verbatim: bool,
    pub proof_note: String,
}

/// 可选商业合作条款（无客户时整块留空，避免节日/单元片自动变成广告）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CommercialTerms {
    pub campaign_name: String,
    pub client_name: String,
    pub product_sku: String,
    pub mandatory_claims: Vec<ClaimItem>,
    pub forbidden_claims: Vec<String>,
    pub excluded_competitors: Vec<String>,
    /// `"soft_story"` | `"balanced"` | `"direct_promo"`
    pub commercial_intensity: String,
    pub cta_text: String,
    pub require_ad_disclosure: bool,
    pub require_ai_label: bool,
}

/// 交付时长与形态预算（区分总成片时长与故事预算，不反推固定镜数）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DurationBudget {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_mode: Option<crate::novel::cut_length::DurationMode>,
    pub delivery_target_sec: u32,
    pub story_budget_sec: u32,
    pub target_story_chars: u32,
    /// `"short_story_and_copy"` | `"copy_only"`
    pub delivery_kind: String,
    pub aspect_ratios: Vec<String>,
}

impl Default for DurationBudget {
    fn default() -> Self {
        Self {
            duration_mode: None,
            delivery_target_sec: 0,
            story_budget_sec: 0,
            target_story_chars: 600,
            delivery_kind: "short_story_and_copy".into(),
            aspect_ratios: vec!["9:16".into()],
        }
    }
}

/// 单条验收条件（用于把要求一路绑定到提案复核与交付清单）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AcceptanceCriterion {
    pub requirement_id: String,
    pub hard: bool,
    pub stage: String,
    pub description: String,
}

/// 项目限定素材引用（仅存于 `state/campaign_assets/`，绝不进入全局 `.ip_vault.json`）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CampaignAssetRef {
    pub asset_id: String,
    /// `"brand_logo"` | `"product_sku"` | `"legal_proof"` | `"reference"`
    pub kind: String,
    pub label: String,
    pub rel_path: String,
    pub sha256: String,
    pub project_only: bool,
}

/// 完整结构化活动 Brief（支持故事、节日宣传、周边赋魂与商业合作）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CampaignBrief {
    /// User-selected adaptation. Absent for legacy projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptation_goal: Option<crate::novel::adaptation_goal::AdaptationGoal>,
    pub identity: BriefIdentity,
    pub summary_prompt: String,
    pub locked_story_facts: Vec<String>,
    pub lasting_requirements: Vec<String>,
    pub cast_and_rights: Vec<CastRightEntry>,
    pub sound: SoundConstraint,
    pub commercial: Option<CommercialTerms>,
    pub duration_budget: DurationBudget,
    pub acceptance_criteria: Vec<AcceptanceCriterion>,
    pub campaign_assets: Vec<CampaignAssetRef>,
}

/// 落盘后的版本化 Brief 快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BriefRevisionRecord {
    pub revision: u32,
    pub brief_hash: String,
    pub saved_at: String,
    pub warnings: Vec<String>,
    pub brief: CampaignBrief,
}

/// 一份 Brief 下的单个候选提案（不建新书、不写正式章节）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PitchCandidate {
    pub pitch_id: String,
    pub candidate_rev: u32,
    pub content_sha256: String,
    pub angle: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_summary: Option<String>,
    pub working_title: String,
    pub recommended: bool,
    pub preserved_facts: Vec<String>,
    pub creative_changes: Vec<String>,
    pub risk_notes: Vec<String>,
    pub required_refs: Vec<String>,
    pub estimated_sec: u32,
    pub story_draft: String,
    pub promo_copy: String,
    pub check_findings: Vec<String>,
}

/// 乐观并发与“所见即所批”绑定令牌（修改与批准均须在项目写锁内精确匹配当前可见稿）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PitchMatchGuard {
    pub expected_batch_id: Option<String>,
    pub expected_candidate_rev: Option<u32>,
    pub expected_content_sha256: Option<String>,
}

impl PitchMatchGuard {
    /// 从当前可见批次与候选直接构造严格匹配令牌。
    pub fn from_candidate(pack: &PitchPack, cand: &PitchCandidate) -> Self {
        Self {
            expected_batch_id: Some(pack.batch_id.clone()),
            expected_candidate_rev: Some(cand.candidate_rev),
            expected_content_sha256: Some(cand.content_sha256.clone()),
        }
    }
}

/// 某版 Brief 对应的三案比稿集合（每批具有独立不可变 `batch_id`）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PitchPack {
    pub batch_id: String,
    pub brief_rev: u32,
    pub brief_hash: String,
    pub generated_at: String,
    pub model_label: String,
    pub blind_labels: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub independent_read: Option<String>,
    pub candidates: Vec<PitchCandidate>,
}

/// 独立不可变批准记录（绑定具体批次与冻结字节快照，绝不从后续可变草稿反推）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PitchApproval {
    pub approval_id: String,
    pub batch_id: String,
    pub candidate_rev: u32,
    pub pitch_content_sha256: String,
    pub working_title: String,
    pub brief_rev: u32,
    pub brief_hash: String,
    pub pitch_id: String,
    pub delivery_id: String,
    pub delivery_kind: String,
    pub approved_at: String,
    pub approver_note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note: Option<String>,
    pub revoked: bool,
    pub revoked_reason: Option<String>,
    pub source_rel_path: String,
    pub source_sha256: String,
    pub story_snapshot_rel: Option<String>,
    pub story_sha256: Option<String>,
    pub promo_copy_snapshot_rel: Option<String>,
    pub promo_copy_sha256: Option<String>,
}

/// 四层前置核查报告（区分生成、批准、内部审阅导出、对外交付导出与正式发布）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CampaignCheckReport {
    pub can_generate: bool,
    pub can_approve: bool,
    pub can_internal_export: bool,
    pub can_release_export: bool,
    pub can_publish: bool,
    pub hard_blockers: Vec<String>,
    pub review_warnings: Vec<String>,
    pub ad_disclosure_required: bool,
    pub ai_label_required: bool,
    pub compliance_note: String,
}

/// 交付包内单个可验证文件条目。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryFileItem {
    pub role: String,
    pub rel_path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// 可追溯交付包清单（严格区分 `internal_review`、`exported` 与 `published` 状态）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DeliveryManifest {
    pub schema_version: String,
    pub delivery_id: String,
    pub approval_id: String,
    pub batch_id: String,
    pub project_id: String,
    pub brief_rev: u32,
    pub brief_hash: String,
    pub pitch_id: String,
    pub delivery_kind: String,
    /// `"internal_review"` | `"release_export"`
    pub export_mode: String,
    /// `"internal_review"` | `"exported"` | `"published"`
    pub release_status: String,
    pub channel_key: String,
    pub created_at: String,
    pub published_at: Option<String>,
    pub channel_note: String,
    pub ad_disclosure_required: bool,
    pub ai_label_required: bool,
    pub requirement_ids: Vec<String>,
    pub files: Vec<DeliveryFileItem>,
    pub excluded_categories: Vec<String>,
}

/// 轻量按 IP 归组的正式发布/撤回事记（仅在显式确认发布后写入，不存私密素材）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpEventEntry {
    pub event_id: String,
    pub event_type: String,
    pub ip_id: String,
    pub co_ip_ids: Vec<String>,
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub story_type: String,
    pub delivery_id: Option<String>,
    pub brief_rev: u32,
    pub occurred_at: String,
    pub summary_tags: Vec<String>,
}

/// 前端活动工作区聚合状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignWorkspaceState {
    pub latest_brief: Option<BriefRevisionRecord>,
    pub brief_revisions: Vec<u32>,
    pub latest_pitches: Option<PitchPack>,
    pub current_approval: Option<PitchApproval>,
    pub checks: CampaignCheckReport,
    pub deliveries: Vec<DeliveryManifest>,
}
