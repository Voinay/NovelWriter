//! 设定工坊的创作意图与方案校验。保留作者原文，分开长期要求、本批意见和拍板混搭。
//! 自动分类只影响可选素材与写法，不替代作者的明确选择。

use super::presets::CreationProfile;
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) const PRIORITY: &str = "以作者明确给出的主体、身份、关系、愿望、时间、动作因果、媒介和声音要求为准。最新明确修订仅覆盖冲突部分。风格、模板、种子和自动建议均不得覆盖这些事实。区分演员和角色，尊重选角约定。";
const TIERS: [&str; 3] = ["A_STEADY", "B_GOLDEN_MUTATION", "C_BREAKTHROUGH"];

/// 显式传空串即撤销；旧会话保留上次意见供编辑。
pub(super) fn retained(session: Option<&Value>, edit: Option<&str>) -> String {
    edit.or_else(|| {
        session.and_then(|s| {
            s.get("creative_brief")
                .or_else(|| s.get("last_refresh_feedback"))?
                .as_str()
        })
    })
    .unwrap_or("")
    .trim()
    .to_owned()
}

/// 零模型调用持久化持续创作要求（允许清空最后一条意见并在重开后保持为空）。
pub fn save_premise_brief(
    workspace_root: &std::path::Path,
    slug: &str,
    creative_brief: &str,
) -> AppResult<Value> {
    let proj_dir = crate::security::path_policy::resolve_project_dir(workspace_root, slug, true)?;
    let path = proj_dir.join("premise_session.json");
    let mut session = crate::novel::storage::read_json_opt(&path)
        .ok_or_else(|| AppError::not_found("尚未创建设定工坊草案"))?;
    let clean = creative_brief.trim();
    session["creative_brief"] = json!(clean);
    session["last_refresh_feedback"] = json!(clean);
    crate::novel::storage::atomic_write_json(&path, &session)?;
    Ok(session)
}

pub(super) fn with_notes(idea: &str, lasting: &str, batch: &str) -> String {
    let mut result = idea.to_string();
    for (label, text) in [("作者持续要求", lasting), ("仅本批方案的探索意见", batch)]
    {
        if !text.trim().is_empty() {
            result.push_str(&format!("\n\n【{label}】\n{}", text.trim()));
        }
    }
    result
}

pub(super) fn scope(route: &Value, profile: &CreationProfile) -> &'static str {
    match route["scope"].as_str() {
        Some("compact") => "compact",
        Some("serial") => "serial",
        _ if profile.planned_total_chapters > 1 => "serial",
        Some("open") => "open",
        _ => "anchored",
    }
}

pub(super) fn allow_seeds(scope: &str, explicit_domain: bool) -> bool {
    scope != "compact" && (scope == "serial" || scope == "open" || explicit_domain)
}

pub(super) fn guidance(scope: &str, quadrant: &str, profile: &CreationProfile) -> String {
    let variants = match quadrant {
        "Q2_CLICHE_MUTATE" => "保留经典爽点，A 原味精修、B 局部创新、C 换一种冲突解法。",
        "Q3_SHARP_SPARK_EXPAND" | "Q4_PRESERVE_ORIGINAL" => "沿用原作的独特机制和事实，只改变呈现角度与入戏方式。",
        _ => "已有具体行动者就围绕其选择展开；只有题材或口味才可自由构造人物。三案在未定部分拉开差异。",
    };
    let form = match scope {
        "serial" => "连载方案要有具体生活处境、有效阻力、可持续的单元故事、逐步揭示的底牌。前三章保留后续悬念，服从作者的完结要求。",
        "compact" => "按给定篇幅或时长把主事件讲完，试读覆盖触发、选择、回应和结果。用可感知的动作兑现因果。续作建议放在正文之外，不增设连载门槛。",
        "open" => "从作者给的题材或口味出发，设计三种各自成立的处境和人物关系。",
        _ => "篇幅未指定时，让试读本身发生一件看得懂的事。用具体行动呈现人物为什么这样选择、对方如何主动回应和事情如何改变。",
    };
    let length = if profile.planned_total_chapters > 0 {
        format!(
            "计划全书 {} 章，结局偏好 {}。",
            profile.planned_total_chapters, profile.ending_mode
        )
    } else {
        String::new()
    };
    let focus = if profile.orientation == "ai_visual" {
        "用空间、声音和可见动作承载情绪。"
    } else {
        "保留人物体验和叙事质感。"
    };
    format!(
        "{PRIORITY}\n{variants}\n{form}{length}{focus} 题材偏好 {}，叙事视角偏好 {}，创作语言 {}。",
        profile.genre_label, profile.perspective, profile.content_language
    )
}

pub(super) fn card_prompt(direction: &str, extras: &str, compact: bool) -> String {
    let (task, scene) = if compact {
        (
            "每案先写完一段独立短故事，再据此填写其他字段。三栏合起来是一段连续正文，共约150字，时间越短越精简，优先保证作者给的实际表演时长。\n\
             setup：若指定日期、地点或时段，原样落在每案开头。用一个动作建立处境。\n\
             turn：聚焦一次选择及可见回应，写清谁先动、谁因此做了什么。\n\
             outcome：把关键动作的完成过程、可感知结果和关系变化写在场内。只写准备、期待或总结不算结果。\n\
             各案独立满足同一要求。按作者给的次数和顺序逐一核对实际发生的行为，不得靠额外试演、换执行者或另起一轮曲解目标。动作太多先删枝节，勿用续集或旁人解释补洞。角色形体未定时避免依赖复杂肢体操作。检查标题、设定和结尾是否讲同一件事。",
            r#""complete_scene":{"setup":str,"turn":str,"outcome":str}"#,
        )
    } else {
        (
            "每案约150字试读，直接进戏。",
            r#""opening_150_scene_slice":str"#,
        )
    };
    format!(
        r#"你是负责小说立项与改编的故事编辑。先理解谁想要什么、原先怎样、希望改变什么。输入短不代表主角和创意可以替换。
{direction}
{extras}
原句中的行动者不能降成触发别人故事的道具。允许非人主体、群像与第一人称。不要为了区分三案硬加职业、交易代价或宏大规则。人物字段可写身份处境，规则可写行动难处，秘密可写未说出口的心意。{task}先逐份核对主角、动机、时间、禁令、动作先后和结果，再只推荐一份。返回单个 JSON Object，三档各一：
{{"detected_emotional_core": str, "friendly_opening_note": str, "cards": [{{"tier": "A_STEADY"|"B_GOLDEN_MUTATION"|"C_BREAKTHROUGH", "tier_label": str, "recommended": bool, "working_title": str, "engine_dna": "COMEDY_MISUNDERSTANDING_GROWTH"|"SLICE_COMEDY_RULE"|"SPECTACLE_ACTION"|"MYSTERY_RULE_HORROR"|"EMOTION_COUNTERATTACK", "one_line_irony": str, "protagonist_job_and_plight": str, "rule_teeth_and_loophole": str, "iceberg_secret_do_not_dump_early": str, {scene}, "future_3_distinct_cases": [str, str, str]}}]}}"#
    )
}

/// 短故事须有可读的落点，合并回既有试读字段供选卡、旧版 UI 与故事圣经共用。
pub(super) fn accept(mut pack: Value, compact: bool) -> AppResult<Value> {
    if compact {
        if let Some(cards) = pack["cards"].as_array_mut() {
            for card in cards {
                let parts = ["setup", "turn", "outcome"]
                    .map(|k| card["complete_scene"][k].as_str().unwrap_or("").trim());
                if parts.iter().any(|s| s.is_empty())
                    || parts[1] == parts[2]
                    || parts[0] == parts[2]
                {
                    return Err(AppError::llm("短故事缺少独立的行动结果"));
                }
                let text = parts.join("\n");
                card["opening_150_scene_slice"] = json!(text);
                if let Some(fields) = card.as_object_mut() {
                    fields.remove("complete_scene");
                }
            }
        }
    }
    validate(pack)
}

/// 结构缺陷走既有修复分支；不靠引号或人名正则推断语义。
pub(super) fn validate(pack: Value) -> AppResult<Value> {
    let cards = pack["cards"]
        .as_array()
        .ok_or_else(|| AppError::llm("未返回设定卡"))?;
    let fields = [
        "working_title",
        "one_line_irony",
        "protagonist_job_and_plight",
        "rule_teeth_and_loophole",
        "iceberg_secret_do_not_dump_early",
        "opening_150_scene_slice",
    ];
    if cards.len() != 3
        || !TIERS.iter().all(|t| cards.iter().any(|c| c["tier"] == *t))
        || cards.iter().filter(|c| c["recommended"] == true).count() != 1
        || cards.iter().any(|c| {
            !c["recommended"].is_boolean()
                || fields
                    .iter()
                    .any(|k| c[*k].as_str().is_none_or(|s| s.trim().is_empty()))
        })
    {
        return Err(AppError::llm(
            "方案缺项、档位重复或推荐不唯一，未替换上一批方案",
        ));
    }
    Ok(pack)
}

pub(super) fn pick(session: &Value, tier: &str) -> AppResult<Option<Value>> {
    if tier == "ORIGINAL" {
        return Ok(None);
    }
    let cards = session
        .pointer("/cards_pack/cards")
        .and_then(Value::as_array);
    let card = cards.and_then(|list| {
        list.iter().find(|c| {
            let id = c["tier"].as_str().unwrap_or("");
            !tier.is_empty()
                && (id.eq_ignore_ascii_case(tier)
                    || (matches!(tier, "A" | "B" | "C") && id.starts_with(&format!("{tier}_"))))
        })
    });
    card.cloned()
        .map(Some)
        .ok_or_else(|| AppError::invalid("所选方案已失效，请重新选择"))
}

/// 章节只接收简短起点与持续要求。长原稿通过故事圣经分章隔离，避免把后文泄给主笔。
pub(super) fn writing_note(idea: &str, lasting: &str) -> String {
    let short = if idea.chars().count() <= 500 {
        idea
    } else {
        ""
    };
    let text = with_notes(short, lasting, "");
    if text.trim().is_empty() {
        return String::new();
    }
    format!("立项起点与作者要求（依本章进度落实，勿提前揭底或反复重演开篇；以此后明确改向、重写要求和已发生事实为准）：\n{text}")
}

pub(super) fn json_str_vec(val: Option<&Value>, key: &str) -> Vec<String> {
    val.and_then(|v| v.get(key))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn sample_fresh_seeds(
    pool: &[String],
    excluded: &HashSet<String>,
    count: usize,
    offset: usize,
) -> Vec<String> {
    let mut avail: Vec<String> = pool
        .iter()
        .filter(|x| !excluded.contains(*x))
        .cloned()
        .collect();
    if avail.len() < count {
        avail = pool.to_vec();
    }
    if avail.is_empty() {
        return Vec::new();
    }
    let start = (offset.saturating_mul(3)) % avail.len();
    (0..count.min(avail.len()))
        .map(|i| avail[(start + i) % avail.len()].clone())
        .collect()
}

/// 混搭时其他卡片只是素材，作者的选择优先。临时换批意见不进入这里。
pub(super) fn approval(session: &Value, tier: &str, lasting: &str, mix: &str) -> String {
    let mut input = with_notes(session["raw_input"].as_str().unwrap_or(""), lasting, "");
    if mix.trim().is_empty() {
        return input;
    }
    input.push_str(&format!("\n【本次拍板补充，冲突处优先】\n{}", mix.trim()));
    if tier != "ORIGINAL" {
        let sources:Vec<_>=session.pointer("/cards_pack/cards").and_then(Value::as_array).into_iter().flatten()
            .filter(|c| c["tier"]!=tier).map(|c|json!({"tier":c["tier"],"title":c["working_title"],"character":c["protagonist_job_and_plight"],"rule":c["rule_teeth_and_loophole"]})).collect();
        if !sources.is_empty() {
            input.push_str(&format!(
                "\n【其他方案，仅限作者明确指定混搭的部分】{}",
                Value::Array(sources)
            ));
        }
    }
    input
}
#[cfg(test)]
#[path = "premise_intent_tests.rs"]
mod tests;
