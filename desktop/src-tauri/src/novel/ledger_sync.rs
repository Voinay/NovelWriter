//! 连载单章 v3.2 曲线差异化盲读门控、去毒场记卡与跨幕滚动硬账本提取器。
//!
//! 关键边界：
//! 1. `evaluate_chapter_decision_only` 按 `opening_curve` 动态装配盲读评估问题并惩罚规则教程复读/结尾悬念过载；
//! 2. 当 Decision 端点不可用（`degraded: true`）时显式标记 `"degraded": true`，严禁伪造高分；
//! 3. `extract_mini_continuity` 彻底移除硬编码数值示例，锚定原书核心机制、合同金额与配角已用口癖。

use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::novel::auditor::{scan_readability_for_lang, ReadabilityReport};
use crate::novel::llm::LLMClient;
use crate::novel::storage::{atomic_write_json, clean_chapter_title, collect_chapter_titles};
use crate::novel::writing_rules::{resolve_engine_playbook, resolve_opening_curve};
use crate::response::AppResult;

/// 对单章正文执行 v3.2 曲线差异化四维 Decision 盲读打分（严禁降级伪造假分）。
pub async fn evaluate_chapter_decision_only(
    client: &LLMClient,
    ch_num: u32,
    engine_label: &str,
    opening_curve: &str,
    text: &str,
) -> Value {
    let curve_hint = json!({"opening_curve": opening_curve});
    let curve = resolve_opening_curve(Some(&client.workspace_root), &curve_hint, &[], "", "");
    let q1_inst = if curve.decision_q1.is_empty() {
        format!("【活人声音与丝滑代入感（类型：{engine_label}）】主角和配角是否像带着指纹的活人？现场呼吸是否自然好读、毫无AI播报腔与设定说明书感？")
    } else {
        format!("（类型：{engine_label}）{}", curve.decision_q1)
    };
    let q2_raw = if ch_num == 1 { &curve.decision_q2_ch1 } else { &curve.decision_q2_later };
    let q2_inst = if q2_raw.is_empty() {
        "【反制式惊喜感与破局说服力】场景发展是否有‘意料之外、情理之中’的职业野路子解法或连锁反差？前文铺垫是否扎实、不靠临时机械降神或回合制放技能？".to_string()
    } else {
        q2_raw.clone()
    };

    let questions = json!({
        "living_voice_and_immersion": {
            "type": "score",
            "instructions": format!("【零门槛代入感与活人魅力（类型：{engine_label}）】普通读者前 500 字能否秒懂主角是谁、从哪来、在干嘛、关我什么事？是否避开了陌生黑话墙，有鲜活内心吐槽（MRU）与人物烟火反差？{q1_inst}"),
            "criteria": [
                "上来就堆陌生黑话或空降工具人，读完不知道主角来历、看不进去且像枯燥检修手册",
                "能读懂但人物干瘪严肃、缺少内心戏与生活烟火气，或靠一问一答对白硬撑篇幅",
                "零门槛好读，人物来历与性格鲜明立体，有呼吸感与趣味互动",
                "极其上头！开篇常识落地丝滑，活人声音与情感反差让人瞬间爱上主角团"
            ]
        },
        "unpredictability_and_logic": {
            "type": "score",
            "instructions": format!("【活人冲突、认知反转与奇观爽感】本章有没有活生生的阻力/私心博弈与“原以为 A → 结果居然是 B”的真反转？奇观高光写得够不够痛快？{q2_inst}"),
            "criteria": [
                "全员好人平铺直叙修设备/走流程，毫无反转与爽感，或严重硬穿帮",
                "中规中矩，走向基本在预料之中，缺少让人眼前一亮的转折或奇观张力",
                "节奏扎实、有明确价值翻转与意料之外的破局，人情与伏笔都立得住",
                "拍案叫绝！信息差与伏笔炸出神反转或高燃奇观名场面，爽感与余味双绝"
            ]
        },
        "page_turner_hook_pull": {
            "type": "score",
            "instructions": "【期待感与章末钩子拉力】全章有没有吊起“然后呢/背后真相是什么”的追读欲？结尾有没有留下精准狠辣的反转或悬念钩子让人立刻想点下一章？",
            "criteria": [
                "平淡沉闷、像工作总结，看完毫无点下一章的欲望",
                "只有常规换地图预告，或结尾堆砌过多杂乱悬念抢走余味",
                "中段有递进与小反转，章末留下极强好奇或情绪钩子",
                "上头停不下来！微坑与跨章暗线层层咬住，非立刻看下一章不可"
            ]
        },
        "formulaic_or_loredump_risk": {
            "type": "noul",
            "instructions": "本章是否存在‘上来满屏陌生专业黑话像检修手册、人物毫无来历介绍云里雾里、两人坐在室内/办公室里一问一答聊单据/科普原理水对话而缺乏动作画面、全章板着脸毫无反转与趣味、动作/句式机械复读’的毛病？（越低越好！只要命中任一项就必须给高风险值！）"
        },
        "verdict": {
            "type": "choice",
            "instructions": format!("作为极其挑剔的普通畅销书读者+白金主编，第 {ch_num} 章是否真的有意思、零门槛、有反转、让你忍不住立刻追下一章？"),
            "criteria": {
                "pass": "真好看！零门槛立住活人、对白精炼不水、有反转与奇观爽感，立刻放行",
                "revise": "有明显短板（枯燥严肃、陌生词门槛高、缺人物来历、一问一答水对话或无反转），必须重写",
                "reject": "像无聊说明书/AI流水账或严重穿帮，直接打回"
            }
        }
    });

    let sample: String = text.chars().take(5000).collect();
    let dec = client.decide(&format!("v31_eval_ch{ch_num:02}"), &sample, &questions).await;
    if dec.get("degraded").and_then(Value::as_bool) == Some(true) {
        return json!({
            "degraded": true,
            "model": "degraded",
            "living_voice_and_immersion": Value::Null,
            "unpredictability_and_logic": Value::Null,
            "page_turner_hook_pull": Value::Null,
            "formulaic_or_loredump_risk": Value::Null,
            "verdict": "degraded_unverified",
            "composite": 0.0
        });
    }

    let round3 = |p: &str, def: f64| -> f64 {
        dec.pointer(p).and_then(Value::as_f64).map(|v| (v * 1000.0).round() / 1000.0).unwrap_or(def)
    };
    let voice = round3("/answers/living_voice_and_immersion/score", 0.0);
    let unp = round3("/answers/unpredictability_and_logic/score", 0.0);
    let hook = round3("/answers/page_turner_hook_pull/score", 0.0);
    let risk = round3("/answers/formulaic_or_loredump_risk/noul", 0.5);
    let verdict = dec.pointer("/answers/verdict/choice").and_then(Value::as_str).unwrap_or("revise");
    let composite = ((voice * 1.4 + unp * 1.4 + hook * 1.4 - risk * 3.5) * 1000.0).round() / 1000.0;
    let model = format!(
        "{}:{}",
        dec.get("provider").and_then(Value::as_str).unwrap_or("decision"),
        dec.get("model").and_then(Value::as_str).unwrap_or("model")
    );

    json!({
        "degraded": false,
        "model": model,
        "living_voice_and_immersion": voice,
        "unpredictability_and_logic": unp,
        "page_turner_hook_pull": hook,
        "formulaic_or_loredump_risk": risk,
        "effortless_immersion": voice,
        "charm_humor_and_payoff": hook,
        "synopsis_summary_feel": risk,
        "verdict": verdict,
        "composite": composite
    })
}

/// 组装落盘用的单章综合质检 JSON（兼容手动改稿与写书闭环）。
pub async fn evaluate_chapter(
    client: &LLMClient,
    ch_num: u32,
    text: &str,
    bible: &Value,
    lang: &str,
) -> Value {
    let scan: ReadabilityReport = scan_readability_for_lang(text, bible, ch_num == 1, lang);
    let (dna, engine_label, _, _) = resolve_engine_playbook(Some(&client.workspace_root), bible, "");
    let curve = resolve_opening_curve(Some(&client.workspace_root), bible, &[], "", &dna);
    let decision = evaluate_chapter_decision_only(client, ch_num, &engine_label, &curve.id, text).await;
    json!({
        "chapter_num": ch_num,
        "readability": scan,
        "decision": decision
    })
}

/// 用廉价 `fast` 槽提取去示例污染的 v3.2 场记卡（忠于正文，锚定核心能力、合同金额与配角已用口癖）。
pub async fn extract_mini_continuity(
    client: &LLMClient,
    ch_num: u32,
    ch_text: &str,
    core_ability_anchor: &str,
) -> Option<Value> {
    let anchor_line = if core_ability_anchor.trim().is_empty() {
        String::new()
    } else {
        format!("【本书核心能力/规则锚点（正文若尚未全展请如实记当前已知边界）】：{core_ability_anchor}\n")
    };
    let sys = format!(
        "你是极严谨的连载连续性场记。请严格只依据第 {ch_num} 章实际正文提炼结构化硬事实承接卡 JSON Object。\n\
严禁脑补或照抄正文里不存在的数值、百分比或系统面板！\n\
{anchor_line}\
{{\"chapter_num\": {ch_num}, \"current_clock_and_day\": \"第N天+具体时段/时刻\", \"ability_known_so_far\": \"截至本章主角实际摸清的能力用法、限制与升级线索（忠于正文）\", \"contract_and_money_state\": \"关键合同条款、待验收/未到账金额、违约扣款与余额现状（无则空串）\", \"prop_owner_and_exact_location\": [str], \"known_character_names\": [str], \"spoken_key_lines_and_gags\": [\"已说过的核心台词/笑料及配角夸张动作口癖（下章严禁原样复用）\"], \"ending_exact_moment\": str}}"
    );
    client
        .call_json("fast", &format!("v31_cont_ch{ch_num:02}"), &sys, ch_text, Some(1200))
        .await
        .ok()
}

/// 从最近已写章节提取防吃书硬账本（走 `fast` 槽）并落盘。
pub async fn refresh_rolling_ledger(
    client: &LLMClient,
    proj_dir: &Path,
    written_nums: &[u32],
) -> AppResult<Value> {
    let last_ch = *written_nums.last().unwrap_or(&1);
    let titles = collect_chapter_titles(proj_dir);
    let mut recent_digest = String::new();
    for n in written_nums.iter().rev().take(3).rev() {
        let txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{n:03}.md"))).unwrap_or_default();
        let chars: Vec<char> = txt.chars().collect();
        let tail: String = chars[chars.len().saturating_sub(950)..].iter().collect();
        recent_digest.push_str(&format!("【第{n}章《{}》末尾节选】：\n{tail}\n\n", titles.get(n).cloned().unwrap_or_default()));
    }
    let ledger_sys = "你是连载连续性与升级账本督导。请从前文提取不可违背的硬设定账本（包括主角核心能力边界、合同/待验收金额、已知人物姓名、伏笔线索）、上一轮爽点量级、最近已回收的伏笔关键字与已用喜剧包袱/配角动作口癖黑名单（严禁后文重复）。严格输出 JSON Object：\
{\"exact_last_ending_moment\": str, \"hard_continuity_facts\": [str], \"character_voice_anchors\": [{\"name\": str, \"voice_and_habit\": str}], \"used_gags_and_plots_blacklist\": [str], \"last_payoff_scale\": \"上一轮爽点对手量级/赌注规模简述\", \"resolved_loop_hints\": [\"最近已回收或揭底的伏笔关键词或loop_id\"]}";
    let ledger = client
        .call_json("fast", &format!("ledger_upto_{last_ch:02}"), ledger_sys, &recent_digest, Some(2600))
        .await?;
    atomic_write_json(&proj_dir.join("state").join(format!("rolling_ledger_ch01_to_{last_ch:02}.json")), &ledger)?;
    Ok(ledger)
}

/// 组装跨章累积硬事实账本摘要（防第 3 章失忆第 1 章）。
pub fn build_prior_summary(base_ledger: &str, mini_cards: &[Value]) -> String {
    if mini_cards.is_empty() {
        base_ledger.to_string()
    } else if base_ledger.is_empty() {
        serde_json::to_string_pretty(mini_cards).unwrap_or_default()
    } else {
        format!(
            "{base_ledger}\n\n【近期各章结构化硬事实累积卡】：\n{}",
            serde_json::to_string_pretty(mini_cards).unwrap_or_default()
        )
    }
}

/// 从细纲数组中提取指定章号的规范化细纲与下一章标题。
pub fn pick_chapter_plan<'a>(plans: &'a [Value], ch_num: u32, fallback_idx: usize) -> (Value, Option<&'a str>) {
    let mut cp = plans
        .iter()
        .find(|p| p.get("chapter_num").and_then(Value::as_u64) == Some(ch_num as u64))
        .or_else(|| plans.get(fallback_idx))
        .cloned()
        .unwrap_or_else(|| json!({"chapter_num": ch_num, "title": format!("第{ch_num}章")}));
    if let Some(obj) = cp.as_object_mut() {
        let t = obj.get("title").and_then(Value::as_str).unwrap_or("");
        obj.insert("title".into(), Value::String(clean_chapter_title(t)));
    }
    let next_t = plans
        .iter()
        .find(|p| p.get("chapter_num").and_then(Value::as_u64) == Some((ch_num + 1) as u64))
        .and_then(|p| p.get("title"))
        .and_then(Value::as_str);
    (cp, next_t)
}

/// 生成长篇连载动能简报：自动汇总超期未收伏笔（已埋 ≥ 4 章）与上一轮爽点量级，供批次规划防忘坑、防爽点原地踏步。
pub fn build_serial_momentum_brief(bible: &Value, ledger: &Value, target_ch: u32) -> String {
    let resolved_hints: Vec<String> = ledger
        .get("resolved_loop_hints")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let mut overdue = Vec::new();
    if let Some(loops) = bible.get("open_loops_plan").and_then(Value::as_array) {
        for lp in loops {
            let status = lp.get("status").and_then(Value::as_str).unwrap_or("");
            if status.eq_ignore_ascii_case("resolved") || status.eq_ignore_ascii_case("closed") {
                continue;
            }
            let plant = lp.get("plant_in_ch").and_then(Value::as_u64).unwrap_or(0) as u32;
            if plant == 0 || plant >= target_ch {
                continue;
            }
            let lid = lp.get("loop_id").and_then(Value::as_str).unwrap_or("L?");
            let q = lp.get("question_in_reader_mind").and_then(Value::as_str).unwrap_or("");
            let already_resolved = resolved_hints.iter().any(|h| {
                h == &lid.to_ascii_lowercase() || (!q.is_empty() && q.to_ascii_lowercase().contains(h.as_str()))
            });
            if already_resolved {
                continue;
            }
            let age = target_ch.saturating_sub(plant);
            let due = lp.get("payoff_target_ch").and_then(Value::as_u64).map(|d| d as u32 <= target_ch).unwrap_or(false);
            if age >= 4 || due {
                overdue.push(format!("- {lid}（第{plant}章埋下，已悬置 {age} 章）：{q}"));
            }
        }
    }
    let last_scale = ledger.get("last_payoff_scale").and_then(Value::as_str).unwrap_or("").trim();
    let mut blocks = Vec::new();
    if !overdue.is_empty() {
        blocks.push(format!("【超期/待推进伏笔提醒（本批请优先推进或部分兑现，防忘坑）】：\n{}", overdue.join("\n")));
    }
    if !last_scale.is_empty() {
        blocks.push(format!("【上一轮爽点量级】：{last_scale}（本批高潮须升级对手/筹码或反转维度，禁止同量级重复）"));
    }
    blocks.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serial_momentum_brief_detects_overdue_loops_and_payoff_scale() {
        let bible = json!({
            "open_loops_plan": [
                {"loop_id": "L1", "question_in_reader_mind": "座钟三点十七分为何停摆", "plant_in_ch": 1},
                {"loop_id": "L2", "question_in_reader_mind": "旧租客失踪案", "plant_in_ch": 2},
                {"loop_id": "L3", "question_in_reader_mind": "刚埋的新线索", "plant_in_ch": 6}
            ]
        });
        let ledger = json!({
            "resolved_loop_hints": ["L2"],
            "last_payoff_scale": "逼退中介小头目并赚回 1500 元房租"
        });
        let brief = build_serial_momentum_brief(&bible, &ledger, 7);
        assert!(brief.contains("L1"));
        assert!(!brief.contains("L2"));
        assert!(!brief.contains("L3"));
        assert!(brief.contains("1500 元房租"));
    }
}
