//! v3.2 动笔前廉价 Flash「故事圣经蓝图体检、自愈与修后复审」模块。
//!
//! 关键防线：
//! 在撰写第 1 章之前，用 `fast` 槽扫描 `story_bible.json` 的物理空间因果、合同算术、
//! 开篇曲线合规性、跨章撞梗与钩子过载；若触发自愈，强制校验章数不截断并执行修后复审刷新 `blueprint_audit.json`。

use serde_json::{json, Value};
use std::path::Path;

use crate::novel::bible_v31::{bible_schema_valid_v31, normalize_bible_v31};
use crate::novel::llm::LLMClient;
use crate::novel::storage::atomic_write_json;

/// 用 `fast` 槽扫描故事圣经是否存在物理因果悖论、开篇曲线违约、跨章撞梗或钩子过载。
pub async fn audit_bible_blueprint_flash(
    client: &LLMClient,
    step_tag: &str,
    bible: &Value,
    raw_setting: &str,
    tone_contract: &str,
    curve_rule: &str,
    count: u32,
) -> Value {
    let sys = "你是顶级连载总编兼「读者体验与逻辑审计员」。请快速核查这份故事圣经，挑出真正会劝退读者、无聊枯燥或导致硬穿帮的**高危蓝图缺陷**：\n\
1. **枯燥说明书 / 陌生词门槛过高**：把轻奇幻/悬疑写成了工业检修教程或堆砌大量行业黑话，或为所谓物理严谨阉割了应有的奇观爽感；\n\
2. **人物空降无前史 / 无代入感**：第 1 章完全不交代主角从哪来、干过什么、和搭档怎么凑一块的（也没有冷开场后的轻倒叙/自然补叙落地），或强行拆散核心双主角只用对讲机传话；\n\
3. **全员好人修机器 / 室内公文查档水章**：通篇平铺直叙修设备，或在「AI 视觉奇观导向」下竟安排整章坐在资料室/茶摊/办公室里翻纸片、核复印费、聊签字权限而**毫无大场面奇观、动作追逐、抢夺打斗或特效爆发**，或缺乏“原以为 A → 结果居然是 B”的认知反转；\n\
4. **硬穿帮与逻辑自相矛盾**：严重时间线/物理空间悖论、人名或身份前后打架、跨章复读同一句核心台词/笑料；\n\
5. **作者意图**：有 creative_intent 时校验明确约定的行动主体、关系、动机、时间与禁令，动作与结果之间要有原因。以更新的拍板、重写为准，既定短篇和有限角色免除冲突的长篇套路，避免因第一人称或回忆误判。\n\
6. **伏笔失衡**：开坑不管填，或单章结尾乱堆 ≥ 3 个互不相关的杂乱悬念。\n\n\
严格输出单个 JSON Object：\n\
{\"has_high_issues\": bool, \"issues\": [{\"severity\": \"high\"|\"low\", \"chapter_nums\": [int], \"category\": str, \"detail\": str, \"fix_direction\": str}]}";

    let setting_clip: String = raw_setting.chars().take(2400).collect();
    let user = format!(
        "【计划章数】：前 {count} 章\n【开篇曲线要求】：\n{curve_rule}\n\n{tone_contract}\n\n【用户原始设定与选卡要点】：\n{setting_clip}\n\n【待体检故事圣经 JSON】：\n{}",
        serde_json::to_string_pretty(bible).unwrap_or_default()
    );

    if let Ok(res) = client.call_json("fast", step_tag, sys, &user, Some(1800)).await {
        if let Some(issues) = res.get("issues").and_then(Value::as_array) {
            let high_issues: Vec<Value> = issues
                .iter()
                .filter(|x| x.get("severity").and_then(Value::as_str) == Some("high"))
                .cloned()
                .collect();
            return json!({
                "has_high_issues": !high_issues.is_empty(),
                "high_issues": high_issues,
                "all_issues": issues
            });
        }
    }
    json!({"has_high_issues": false, "high_issues": [], "all_issues": []})
}

/// 当蓝图体检发现高危缺陷时，执行局部蓝图自愈（强校验章数不截断）并复审写入最新 `blueprint_audit.json`。
#[allow(clippy::too_many_arguments)]
pub async fn audit_and_repair_bible_blueprint(
    client: &LLMClient,
    proj_dir: &Path,
    mut bible: Value,
    raw_setting: &str,
    tone_contract: &str,
    engine_dna: &str,
    curve_rule: &str,
    count: u32,
) -> Value {
    let audit = audit_bible_blueprint_flash(
        client,
        "v31_blueprint_audit",
        &bible,
        raw_setting,
        tone_contract,
        curve_rule,
        count,
    )
    .await;
    if audit.get("has_high_issues").and_then(Value::as_bool) != Some(true) {
        let _ = atomic_write_json(&proj_dir.join("blueprint_audit.json"), &audit);
        return bible;
    }

    let repair_sys = format!(
        "你是顶级连载总编（蓝图自愈专家）。请针对下列高危缺陷对故事圣经做精准修复：\n\
1. 必须完整保留全部 {count} 章 `chapters_plan`（绝不可截断少章！）；\n\
2. 彻底消灭枯燥检修手册感与陌生术语堆砌，补齐第 1 章主角来历/搭档化学反应与低门槛常识落地，补足活人阻力与“原以为A→结果是B”的认知反转；\n\
3. 修复任何硬穿帮与跨章复读，同时保留奇观与异能高光的畅快体验；\n\
4. 保留原有全部必需字段，只输出修复后的完整单个 JSON Object。"
    );

    let approved = if bible["creative_intent"].is_string() {
        format!("【原始要求及拍板优先于默认套路】\n{}\n", raw_setting.chars().take(2400).collect::<String>())
    } else { String::new() };
    let repair_user = format!(
        "{approved}【开篇曲线要求】：\n{curve_rule}\n\n{tone_contract}\n\n【必须彻底修复的高危缺陷】：\n{}\n\n【待修复故事圣经 JSON】：\n{}",
        serde_json::to_string_pretty(&audit["high_issues"]).unwrap_or_default(),
        serde_json::to_string_pretty(&bible).unwrap_or_default()
    );

    let repair_max_tok = (5200 + count * 1200).clamp(8000, 18000);
    if let Ok(mut repaired) = client
        .call_json("prose", "v31_blueprint_repair", &repair_sys, &repair_user, Some(repair_max_tok))
        .await
    {
        if bible_schema_valid_v31(&repaired, count as usize) {
            normalize_bible_v31(&mut repaired, engine_dna, count);
            if let Some(note) = bible["creative_intent"].as_str() { repaired["creative_intent"] = json!(note); }
            let mut re_audit = audit_bible_blueprint_flash(
                client,
                "v31_blueprint_reaudit",
                &repaired,
                raw_setting,
                tone_contract,
                curve_rule,
                count,
            )
            .await;
            if let Some(obj) = re_audit.as_object_mut() {
                obj.insert("initial_high_fixed".into(), audit["high_issues"].clone());
            }
            let _ = atomic_write_json(&proj_dir.join("blueprint_audit.json"), &re_audit);
            bible = repaired;
            return bible;
        }
    }
    let _ = atomic_write_json(&proj_dir.join("blueprint_audit.json"), &audit);
    bible
}
