//! 短片创作工作流（阶段 0/1）共享核心入口 —— 聚合领域模型、权限隔离、版本存储、创意解析与匿名盲选。
//!
//! 关键不变量：
//! 1. 所有状态隔离存放于 `state/short_film/`，绝不写 `chapters/ch_001.md`、绝不写空 `state/brief/`、绝不冒充商业批准；
//! 2. 拒绝 `serial_novel`、历史无模式、`unknown_readonly`、`metadata_conflict` 与 `copy_only`；
//! 3. 候选选稿显式区分 `pick / tie / reject / split`，绝不兜底首案；旧委托批次仅可查看或另存，不可直接推荐或采纳。

pub mod access;
mod creative_context;
pub mod parser;
pub mod prod_delivery;
pub mod prod_lint;
pub mod prod_parser;
mod prod_parser_refs;
pub mod prod_prompts;
mod prod_ref_groups;
mod prod_ref_lint;
pub mod prod_ref_resolve;
pub mod prod_refs;
pub mod prod_service;
pub mod prod_service_board;
pub mod prod_store_board;
pub mod prod_store_read;
pub mod prod_store_state;
pub mod prod_store_write;
pub mod prod_types;
pub mod prod_types_board;
pub mod prompts;
pub mod selection;
pub mod service;
pub mod service_refine;
pub mod store;
pub mod store_async;
pub mod store_commission;
pub mod store_init;
pub mod store_mutations;
pub mod store_selection;
pub mod types;
pub mod types_batch;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod tests_guards;
#[cfg(test)]
mod tests_p0_lint;
#[cfg(test)]
pub(crate) mod tests_p0_production;
#[cfg(test)]
mod tests_p0_skills_refine;
#[cfg(test)]
mod tests_p1_refs;
#[cfg(test)]
mod tests_p2_ref_resolve;
#[cfg(test)]
mod tests_p2_shared_key;
#[cfg(test)]
mod tests_regressions;
#[cfg(test)]
mod tests_replay;

#[allow(unused_imports)]
pub(crate) use prod_delivery::{
    load_verified_delivery_snapshot, load_verified_delivery_snapshot_locked,
};
pub use prod_delivery::{FilmDeliveryVerifyInput, VerifiedFilmDeliverySnapshot};
pub(crate) use prod_ref_resolve::*;
pub use prod_refs::*;
pub use prod_types::*;
pub use types::*;
pub use types_batch::*;

use serde_json::json;
use sha2::{Digest, Sha256};

/// 候选内容原始字节 SHA-256 摘要（保留前后空白与换行，与前端契约一致）。
pub fn candidate_content_sha256(
    working_title: Option<&str>,
    idea_line: Option<&str>,
    synopsis: &str,
) -> String {
    let payload = json!({
        "workingTitle": working_title.unwrap_or(""),
        "ideaLine": idea_line.unwrap_or(""),
        "synopsis": synopsis,
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))
}

/// 计算文本原始字节 SHA-256。
pub fn text_sha256(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}

/// 计算委托核心内容哈希（保留原话与素材原始字节，排除 `revision`/`saved_at`/`commission_hash`）。
pub fn compute_commission_hash(c: &ShortFilmCommission) -> String {
    let payload = json!({
        "title": c.title,
        "storyType": c.story_type,
        "rawRequest": c.raw_request,
        "materials": c.materials,
        "authScope": c.auth_scope,
        "deliveryGoal": c.delivery_goal,
        "targetDurationSec": c.target_duration_sec,
        "durationMode": c.duration_mode,
        "sound": c.sound,
        "enabledSkillIds": c.enabled_skill_ids,
        "contentLanguage": c.content_language,
        "constraints": c.constraints,
        "ipBinding": c.ip_binding,
        "sourceBriefRef": c.source_brief_ref,
    });
    format!("{:x}", Sha256::digest(serde_json::to_vec(&payload).unwrap_or_default()))
}
