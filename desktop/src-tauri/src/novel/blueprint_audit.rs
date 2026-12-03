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
    let sys = "你是顶级连载总编兼「大纲逻辑审计员」。请快速核查这份故事圣经，只挑出真正会导致穿帮、速通平淡或劝退读者的**高危蓝图缺陷**：\n\
1. 物理/空间因果悖论与觉醒倒置（如提前在未知座位划框套住未来落点、门内够门外锁、获得能力前先触发副作用、违约未验收却把整笔钱算作已到账）；\n\
2. 任意章安排 ≥ 3 个零散地点，或硬焊违和职业/无关题材器物，或非系统文硬塞伪系统面板；\n\
3. 跨章重复同一句核心台词/笑话/反杀模板/配角口癖，或人物背景/岗位名词前后打架；\n\
4. 违背本题材开篇曲线（如要求初阶1级笨拙觉醒却在第1章一节课速通掌握并熟练反杀、或写丢了有趣升级办法、或第3章全靠异能代劳无主角自身抉择）；\n\
5. 规则演示过多像教程，或章末一口气堆砌 ≥ 3 个互不相关的新悬念，或遗书倒底牌。\n\n\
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
        "你是顶级连载总编（蓝图自愈专家）。请针对下列高危缺陷对故事圣经做精准局部修复：\n\
1. 必须完整保留全部 {count} 章 `chapters_plan`（绝不可截断少章！），补齐 3~5 条简短 `rule_assertions`；\n\
2. 彻底理顺物理空间、合同算术与第 1 章觉醒因果，每章 `scene_locations` ≤ 2 个，章末悬念 ≤ 2 个；\n\
3. 消除跨章重复台词/笑料，严格服从开篇成长曲线；\n\
4. 保留原有全部必需字段，只输出修复后的完整单个 JSON Object。"
    );

    let repair_user = format!(
        "【开篇曲线要求】：\n{curve_rule}\n\n{tone_contract}\n\n【必须彻底修复的高危缺陷】：\n{}\n\n【待修复故事圣经 JSON】：\n{}",
        serde_json::to_string_pretty(&audit["high_issues"]).unwrap_or_default(),
        serde_json::to_string_pretty(&bible).unwrap_or_default()
    );

    if let Ok(mut repaired) = client
        .call_json("prose", "v31_blueprint_repair", &repair_sys, &repair_user, Some(8000))
        .await
    {
        if bible_schema_valid_v31(&repaired, count as usize) {
            normalize_bible_v31(&mut repaired, engine_dna, count);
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
