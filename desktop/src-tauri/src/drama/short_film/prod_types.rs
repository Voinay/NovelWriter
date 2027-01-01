//! 短片制作链路（技能披露、来源锚点、时效态、剧本修订与总视图）领域类型定义。
//!
//! 关键不变量：
//! 1. 与前端 `desktop/src/types/filmProduction.ts` 保持 1:1 字段与枚举对齐；
//! 2. 分镜、红灯与只读审读类型拆分在 `prod_types_board.rs` 并由本模块统一重导出。

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub use super::prod_types_board::*;
use super::ShortFilmCallTelemetry;

/// 短片三岗位技能评估角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortFilmSkillRole {
    Idea,
    Writer,
    Director,
}

impl ShortFilmSkillRole {
    /// 返回遥测与日志使用的角色标识。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idea => "short_film_idea",
            Self::Writer => "short_film_writer",
            Self::Director => "short_film_director",
        }
    }
}

/// 单条确定性技能跳过披露项。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmSkillSkipItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub reason_code: String,
    pub reason_text: String,
}

/// 0ms 本地技能规范排序与冲突护栏评估结果。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmSkillEvaluation {
    pub role: ShortFilmSkillRole,
    #[serde(default)]
    pub requested_ids: Vec<String>,
    #[serde(default)]
    pub canonical_order_ids: Vec<String>,
    #[serde(default)]
    pub injected_ids: Vec<String>,
    #[serde(default)]
    pub truncated_ids: Vec<String>,
    #[serde(default)]
    pub skipped: Vec<ShortFilmSkillSkipItem>,
    pub total_chars: usize,
    pub truncated: bool,
}

/// 本地 0ms 技能预览入参。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewShortFilmSkillsInput {
    pub slug: String,
    pub role: ShortFilmSkillRole,
    #[serde(default)]
    pub override_skill_ids: Option<Vec<String>>,
}

/// 剧本/分镜的上游来源锚点。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProductionSourceAnchor {
    pub source_kind: String,
    pub commission_rev: u32,
    pub commission_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_content_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_content_sha256: Option<String>,
}

/// 制作链路时效与过期态汇总。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductionStaleness {
    pub brief_outdated: bool,
    pub selection_missing_or_revoked: bool,
    pub selection_stale_for_commission: bool,
    pub script_stale_for_selection: bool,
    pub storyboard_stale_for_script: bool,
    pub reasons: Vec<String>,
}

impl ProductionStaleness {
    /// 是否存在任一上游过期/漂移告警。
    pub fn has_any(&self) -> bool {
        self.brief_outdated
            || self.selection_missing_or_revoked
            || self.selection_stale_for_commission
            || self.script_stale_for_selection
            || self.storyboard_stale_for_script
    }
}

/// 不可变短片剧本修订快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmScriptRevision {
    pub script_rev: u32,
    pub title: String,
    pub script_text: String,
    pub content_sha256: String,
    pub origin: String,
    pub edited_by_user: bool,
    pub source_anchor: ProductionSourceAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_script_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: String,
    pub stale_branch: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ShortFilmCallTelemetry>,
}

/// 剧本列表轻量摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortFilmScriptSummary {
    pub script_rev: u32,
    pub title: String,
    pub origin: String,
    pub edited_by_user: bool,
    pub created_at: String,
    pub stale_branch: bool,
    pub is_active: bool,
    pub char_count: usize,
}

/// 剧本/分镜写操作乐观锁守卫。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionRevisionGuard {
    pub expected_rev: u32,
    pub expected_content_sha256: String,
}

/// 制作子目录主指针 `state/short_film/production/manifest.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionManifest {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_script_rev: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_storyboard_rev: Option<u32>,
    pub updated_at: String,
}

/// 短片制作工作区完整响应视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmProductionState {
    pub slug: String,
    pub enabled: bool,
    pub staleness: ProductionStaleness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_script: Option<ShortFilmScriptRevision>,
    #[serde(default)]
    pub script_revisions: Vec<ShortFilmScriptSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_storyboard: Option<ShortFilmStoryboardRevision>,
    #[serde(default)]
    pub storyboard_revisions: Vec<ShortFilmStoryboardSummary>,
    #[serde(default)]
    pub reviews: Vec<FilmReviewRecord>,
    pub skill_evaluations: BTreeMap<String, ShortFilmSkillEvaluation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_branch_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_branch_rev: Option<u32>,
}

/// 计算剧本内容原始字节 SHA-256。
pub fn script_content_sha256(title: &str, script_text: &str) -> String {
    let payload = json!({ "title": title, "scriptText": script_text });
    format!("{:x}", Sha256::digest(serde_json::to_vec(&payload).unwrap_or_default()))
}
