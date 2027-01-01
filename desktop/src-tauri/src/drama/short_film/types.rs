//! 短片工作流委托、授权、素材、可选 IP 绑定与脱敏遥测领域类型。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::drama::campaign::SoundConstraint;
use crate::novel::adaptation_goal::AdaptationGoal;
use crate::novel::cut_length::DurationMode;

/// 创作授权范围（显式声明，绝不从字数、时长、标题或有无 IP 推断）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortFilmAuthScope {
    Open,
    Limited,
    Fidelity,
}

/// 创意生成模式（每次由用户显式触发）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortFilmPitchMode {
    SingleFast,
    DualCompare,
    TripleDeep,
    FidelityOnly,
}

/// 匿名盲选模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortFilmRecommendMode {
    StandardSingle,
    DeepRotated,
}

/// 匿名选稿聚合裁决（`Tie`/`Reject`/`Split` 严禁携带单一首推）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortFilmVerdictKind {
    Pick,
    Tie,
    Reject,
    Split,
}

/// 附加参考资料原件（不可变存档，不用模型摘要替代）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortFilmMaterial {
    pub material_id: String,
    pub label: String,
    pub kind: String,
    pub content: String,
    pub content_sha256: String,
}

/// 前端提交的原始参考资料条目。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortFilmMaterialInput {
    pub label: String,
    pub kind: Option<String>,
    pub content: String,
}

/// 可选 IP 与演员选择快照（仅引用与校验，不污染全局 IP 库）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortFilmIpBinding {
    /// 立项时封存的选角与物料文字，不含媒体路径、其他演员或未选商品。
    #[serde(default)]
    pub story_context: serde_json::Value,
    pub ip_id: String,
    pub ip_name: String,
    pub selected_member_ids: Vec<String>,
    pub role_names: BTreeMap<String, String>,
    pub selected_scene_ids: Vec<String>,
    pub selected_prop_ids: Vec<String>,
    pub selected_product_ids: Vec<String>,
    pub visual_style_mode: String,
    pub style_switch_trigger: String,
    pub missing_media_warnings: Vec<String>,
}

/// 事实与创作边界分层。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortFilmConstraints {
    pub hard_keep: Vec<String>,
    pub accurate_if_cited: Vec<String>,
    pub explicitly_revoked: Vec<String>,
    pub creative_freedom: Vec<String>,
}

/// 活动 Brief 只读引用锚点。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceBriefRef {
    pub brief_rev: u32,
    pub brief_hash: String,
    pub project_mode: String,
}

/// 不可变委托版本快照（`state/short_film/commission/rev_NNNN.json`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmCommission {
    pub revision: u32,
    pub commission_hash: String,
    pub saved_at: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_type: Option<String>,
    pub raw_request: String,
    #[serde(default)]
    pub materials: Vec<ShortFilmMaterial>,
    pub auth_scope: ShortFilmAuthScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_goal: Option<AdaptationGoal>,
    pub target_duration_sec: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_mode: Option<DurationMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<SoundConstraint>,
    #[serde(default)]
    pub enabled_skill_ids: Vec<String>,
    pub content_language: String,
    #[serde(default)]
    pub constraints: ShortFilmConstraints,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip_binding: Option<ShortFilmIpBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_brief_ref: Option<SourceBriefRef>,
}

/// 单次模型调用脱敏遥测（实发思考档位与回报用量分开记录）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmCallTelemetry {
    /// 创意岗位实际采用的方法。独立评阅不得携带作者的技能或来源信息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_manifest: Option<crate::novel::skills_routing::SkillInjectionManifest>,
    pub step: String,
    pub slot: String,
    pub model: String,
    pub provider: String,
    pub protocol: String,
    pub requested_thinking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_reasoning_tokens: Option<u64>,
    pub reasoning_tier_verified: bool,
    pub elapsed_sec: f64,
    pub usage_present: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
}
