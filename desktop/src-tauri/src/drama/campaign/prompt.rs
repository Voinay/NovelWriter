//! 活动 Prompt 脱敏投影、已授权演员特征注入与 `creative_intent` 结构化回写辅助。
//!
//! 关键边界：
//! 1. 发给外部大模型的请求仅包含创作必要字段，严格剥离 `ownerReviewer`、`proofNote`、
//!    授权细则、`exclusivityNote`、`validUntil`、`legal_proof` 路径与本地文件哈希；
//! 2. 批准短故事时将硬事实、持续要求、声画规则与时长预算完整写入 `story_bible.creative_intent`，
//!    使下游分镜编译器自动继承全部约束。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

use super::{CampaignBrief, PitchCandidate};
use crate::drama::ip_vault::list_ip_profiles;

/// 计算单份候选提案的正文+文案规范化内容摘要，用于绑定批准快照。
pub fn pitch_content_sha256(pitch: &PitchCandidate) -> String {
    let payload = json!({
        "workingTitle": pitch.working_title.trim(),
        "storyDraft": pitch.story_draft.trim(),
        "promoCopy": pitch.promo_copy.trim(),
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))
}

/// 生成供大模型比稿使用的最小脱敏创作投影（不含审核人、证明材料、法务附件与授权私密信息）。
pub fn build_sanitized_creative_prompt(workspace_root: &Path, brief: &CampaignBrief) -> Value {
    let ips = list_ip_profiles(workspace_root).unwrap_or_default();
    let primary_ip = brief
        .identity
        .primary_ip_id
        .as_deref()
        .and_then(|id| ips.iter().find(|p| p.id == id));

    let cast_view: Vec<Value> = brief
        .cast_and_rights
        .iter()
        .filter(|c| !c.revoked)
        .map(|c| {
            let member = primary_ip.and_then(|ip| {
                ip.members.iter().find(|m| {
                    c.member_id.as_deref() == Some(m.id.as_str())
                        || c.actor_id.as_deref() == Some(m.id.as_str())
                        || (!c.role_name.trim().is_empty() && m.name == c.role_name.trim())
                })
            });
            let mut item = json!({
                "roleName": c.role_name.trim(),
                "castMode": c.cast_mode,
                "nonHuman": c.non_human,
            });
            if let (Some(obj), Some(m)) = (item.as_object_mut(), member) {
                obj.insert("appearance".into(), json!(m.appearance));
                obj.insert("personality".into(), json!(m.personality));
                obj.insert("abilityOrTrait".into(), json!(m.ability_or_trait));
                if !brief.sound.no_dialogue && !brief.sound.no_character_voice {
                    obj.insert("catchphrase".into(), json!(m.catchphrase));
                }
            }
            item
        })
        .collect();

    let sound_rule_note = if brief.sound.no_dialogue && !brief.sound.no_sfx {
        "无对白：禁止角色说话台词，但允许保留自然环境声与器物声（如摇铃声、风声、脚步声等）。"
    } else if brief.sound.no_dialogue && brief.sound.no_sfx {
        "无对白且无音效：禁止角色说话台词，且不设计拟声与环境音效。"
    } else {
        "按 Brief 声音开关执行。"
    };

    let commercial_view = brief.commercial.as_ref().map(|comm| {
        let claims: Vec<Value> = comm
            .mandatory_claims
            .iter()
            .map(|c| {
                json!({
                    "requirementId": c.requirement_id,
                    "text": c.text,
                    "verbatim": c.verbatim,
                })
            })
            .collect();
        json!({
            "campaignName": comm.campaign_name,
            "clientName": comm.client_name,
            "productSku": comm.product_sku,
            "mandatoryClaims": claims,
            "forbiddenClaims": comm.forbidden_claims,
            "excludedCompetitors": comm.excluded_competitors,
            "commercialIntensity": comm.commercial_intensity,
            "ctaText": comm.cta_text,
            "requireAdDisclosure": comm.require_ad_disclosure,
            "requireAiLabel": comm.require_ai_label,
        })
    });

    let safe_assets: Vec<Value> = brief
        .campaign_assets
        .iter()
        .filter(|a| a.kind != "legal_proof")
        .map(|a| json!({ "kind": a.kind, "label": a.label }))
        .collect();

    let mut root = json!({
        "identity": {
            "title": brief.identity.title,
            "projectMode": brief.identity.project_mode,
            "storyType": brief.identity.story_type,
            "primaryIpName": brief.identity.primary_ip_name,
            "audience": brief.identity.audience,
            "channels": brief.identity.channels,
            "contentLanguage": brief.identity.content_language,
        },
        "summaryPrompt": brief.summary_prompt,
        "lockedStoryFacts": brief.locked_story_facts,
        "lastingRequirements": brief.lasting_requirements,
        "cast": cast_view,
        "sound": {
            "noDialogue": brief.sound.no_dialogue,
            "noCharacterVoice": brief.sound.no_character_voice,
            "noNarration": brief.sound.no_narration,
            "noSfx": brief.sound.no_sfx,
            "requireSpokenPitch": brief.sound.require_spoken_pitch,
            "guidance": sound_rule_note,
        },
        "durationBudget": brief.duration_budget,
        "durationGuidance": "时长以秒计，0 表示不另设限制。storyBudgetSec 非零时只安排故事部分。ceiling 允许提前结束，exact 按指定总时长构思，reference 为参考。纯文案不受片长约束。",
        "commercial": commercial_view,
        "creativeAssets": safe_assets,
    });
    // 创意目的属于公开委托。作者与匿名读者均可见，不引入内部推荐或审批信息。
    if let Some(goal) = crate::novel::adaptation_goal::AdaptationGoal::for_project(
        brief.adaptation_goal, &brief.identity.story_type,
    ) {
        root["adaptationGoal"] = json!(goal);
    }
    if let (Some(obj), Some(ip)) = (root.as_object_mut(), primary_ip) {
        obj.insert(
            "ipWorldSummary".into(),
            json!({
                "worldHook": ip.world_hook,
                "personalityContrast": ip.personality_contrast,
                "redLines": ip.red_lines,
            }),
        );
    }
    root
}

/// 将 Brief 的硬事实、持续要求、声画约束与时长预算编成结构化创作意图，供下游分镜继承。
pub fn build_structured_creative_intent(brief: &CampaignBrief) -> String {
    let mut lines = Vec::new();
    let core = brief.summary_prompt.trim();
    if !core.is_empty() {
        lines.push(format!("核心需求：{core}"));
    }
    if !brief.locked_story_facts.is_empty() {
        lines.push(format!("不可改故事事实：{}", brief.locked_story_facts.join("；")));
    }
    if !brief.lasting_requirements.is_empty() {
        lines.push(format!("持续创作要求：{}", brief.lasting_requirements.join("；")));
    }
    let mut sound_parts = Vec::new();
    if brief.sound.no_dialogue {
        if brief.sound.no_sfx {
            sound_parts.push("无对白且无音效");
        } else {
            sound_parts.push("无对白（保留自然环境声与器物声如摇铃声）");
        }
    }
    if brief.sound.no_character_voice {
        sound_parts.push("无角色发声");
    }
    if brief.sound.no_narration {
        sound_parts.push("无旁白");
    }
    if brief.sound.no_sfx && !brief.sound.no_dialogue {
        sound_parts.push("无音效");
    }
    if !sound_parts.is_empty() {
        lines.push(format!("声画约束：{}", sound_parts.join("、")));
    }
    let db = &brief.duration_budget;
    // 新版预算由批准后的 episodeLength 单独传递，避免制片人改时长时旧数字仍在创作要求里。
    if db.duration_mode.is_none() && db.delivery_kind != "copy_only" {
        let total = crate::novel::cut_length::CutLength {
            seconds: db.delivery_target_sec, mode: db.duration_mode.unwrap_or_default(),
        };
        lines.push(format!("时长预算：{}", total.brief()));
        if db.story_budget_sec > 0 {
            lines.push(format!("其中故事主体预算 {} 秒，其余交付内容不挤占故事。", db.story_budget_sec));
        }
    }
    if let Some(comm) = &brief.commercial {
        if !comm.mandatory_claims.is_empty() {
            let claims: Vec<String> = comm
                .mandatory_claims
                .iter()
                .map(|c| if c.verbatim { format!("[逐字]{}", c.text) } else { c.text.clone() })
                .collect();
            lines.push(format!("商业必露卖点：{}", claims.join("；")));
        }
        if !comm.forbidden_claims.is_empty() {
            lines.push(format!("禁止宣称：{}", comm.forbidden_claims.join("、")));
        }
        if !comm.excluded_competitors.is_empty() {
            lines.push(format!("竞品排他：{}", comm.excluded_competitors.join("、")));
        }
    }
    lines.join("\n")
}
