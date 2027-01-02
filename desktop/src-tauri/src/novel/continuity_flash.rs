//! v3.2 廉价 Flash 规则断言/合同/空间穿帮审计、核心情节保护手术刀精修与双轮盲读排序器。
//!
//! 关键设计：
//! 1. `audit_continuity_flash` 固定走 `fast` 槽，注入 `rule_assertions`、合法背景白名单并过滤自相矛盾误报；
//! 2. `surgical_polish_v31` 携带 `PROTECTED_STORY_BEATS` 锁与控长修剪，不早退静态收口；
//! 3. `rank_candidate_v31` 保持 0 高危穿帮永远优先，并采用校准后的放行门槛。

use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

use crate::novel::auditor::{
    normalize_cn_quotes, scan_readability_for_lang, strip_chapter_heading, ReadabilityReport,
};
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::languages::is_chinese_content;
use crate::novel::ledger_sync::evaluate_chapter;
use crate::novel::llm::LLMClient;
use crate::novel::presets::{build_profile_prompt_directives, load_creation_profile};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, read_json_opt, rebuild_manuscripts,
};
use crate::novel::sync_guard::record_chapter_edit_and_detect_role_diff;
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

const FALSE_POSITIVE_MARKERS: &[&str] = &[
    "不构成bug",
    "不构成 bug",
    "不算漏引入",
    "应删除此条误报",
    "此条误报",
    "无需修改",
];

/// 过滤 Flash 自身承认误报或无需修改的自相矛盾条目。
pub fn filter_self_contradictory_bugs(bugs: &[Value]) -> Vec<Value> {
    bugs.iter()
        .filter(|b| {
            let sug = b.get("fix_suggestion").and_then(Value::as_str).unwrap_or("");
            !FALSE_POSITIVE_MARKERS.iter().any(|m| sug.contains(m))
        })
        .cloned()
        .collect()
}

/// 使用 `fast` 槽执行规则硬断言、合同算术、物理空间、跨章名词与撞梗复读审计（带合法背景白名单）。
pub async fn audit_continuity_flash(
    client: &LLMClient,
    step_tag: &str,
    ch_num: u32,
    ch_text: &str,
    bible: &Value,
    prior_summary: &str,
    prior_tail: &str,
) -> Value {
    let visible_chars: Vec<Value> = bible
        .get("characters")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|c| c.get("first_appear_ch").and_then(Value::as_u64).unwrap_or(1) <= ch_num as u64)
                .map(|c| {
                    json!({
                        "name": c.get("name"),
                        "role": c.get("role"),
                        "background_anchor": c.get("hidden_agenda_or_flaw").or_else(|| c.get("surface_persona"))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let loops: Vec<Value> = bible
        .get("open_loops_plan")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|lp| lp.get("plant_in_ch").and_then(Value::as_u64).unwrap_or(1) <= ch_num as u64)
                .map(|lp| json!({"loop_id": lp.get("loop_id"), "clue": lp.get("clue_via_object_not_speech"), "backstory": lp.get("do_not_reveal_yet")}))
                .collect()
        })
        .unwrap_or_default();
    let assertions = bible.get("rule_assertions").cloned().unwrap_or_else(|| json!([]));
    let anchor = bible
        .get("core_ability_and_upgrade_anchor")
        .or_else(|| bible.get("logline"))
        .and_then(Value::as_str)
        .unwrap_or("（无）");

    let sys_p = "你是极其较真的「连载逻辑、规则断言与物理空间校对员」。只挑出**真正客观存在的硬穿帮**，严禁吹毛求疵改文风或误杀合法伏笔：\n\
1. **规则硬断言逐条核对**：正文是否违背 `rule_assertions` 与核心能力锚点（如规定“皮肤直接接触发声、离手静音”却隔空发声）？合理的新升级探索不算漂移。\n\
2. **物理空间、合同违约与算术名词一致性**：空间方位是否打架（A桌划框瞬移B排、平房凭空变楼下）？合同/赔付/未到账金额算术是否矛盾（违约未验收却把试睡费算已到账）？跨章岗位、次数、物件归属是否漂移？\n\
3. **跨章撞梗与配角口癖复读**：是否把前文用过的核心台词/笑料/配角夸张动作原样复读？\n\
4. **上帝视角与姓名漏引入**：主角是否凭空说出未查证外部秘密或陌生人全名？（豁免：① 同场景他人喊出/自报/铭牌亮过不算漏引入；② 下方【合法人物背景与暗线白名单】里的过往隐情首次自然揭露属合法展开，严禁误判！）\n\
5. **过早遗书/长对白倒设定**：是否借完整遗书或长段说教一次性倒光全书终极危机与天选身份？\n\n\
6. 如有作者要求，仅核对本章适用的明确约束与动作因果，给出原句证据。区分出声对白与内心、当下与回忆、第一人称与换主角。以明确改向和已发生事实为准。\n\
注意：如果你自己判断某条不构成硬穿帮，绝不要放进 bugs 数组！\n\
严格输出 JSON Object：{\"has_high_bugs\": bool, \"bugs\": [{\"severity\": \"high\"|\"low\", \"category\": str, \"quote_or_loc\": str, \"fix_suggestion\": str}]}";

    let tail_slice: String = {
        let chars: Vec<char> = prior_tail.chars().collect();
        chars[chars.len().saturating_sub(1000)..].iter().collect()
    };
    let intent = bible["creative_intent"].as_str().map(|s|format!("【作者要求】{s}\n")).unwrap_or_default();
    let user_p = format!(
        "{intent}【本书核心能力/规则锚点】：{anchor}\n【规则硬断言】：{assertions}\n\n\
【合法人物背景与暗线白名单（勿误杀！）】：\n{}\n\n\
【前文各章硬事实承接卡】：\n{}\n\n【上一章末尾节选】：\n{}\n\n【待校对的第 {ch_num} 章正文】：\n{ch_text}",
        serde_json::to_string_pretty(&json!({"characters": visible_chars, "open_loops": loops})).unwrap_or_default(),
        if prior_summary.trim().is_empty() { "（本章为第1章，无前文）" } else { prior_summary },
        if tail_slice.trim().is_empty() { "（无）" } else { &tail_slice }
    );

    if let Ok(res) = client.call_json("fast", step_tag, sys_p, &user_p, Some(1500)).await {
        if let Some(bugs) = res.get("bugs").and_then(Value::as_array) {
            let cleaned = filter_self_contradictory_bugs(bugs);
            let high_bugs: Vec<Value> = cleaned
                .iter()
                .filter(|b| b.get("severity").and_then(Value::as_str) == Some("high"))
                .cloned()
                .collect();
            return json!({
                "has_high_bugs": !high_bugs.is_empty(),
                "high_bugs": high_bugs,
                "all_bugs": cleaned
            });
        }
    }
    json!({"has_high_bugs": false, "high_bugs": [], "all_bugs": []})
}

/// 带核心情节保护锁 + 控长提醒 + 不早退静态收口的手术刀精修（最多 2 轮）。
#[allow(clippy::too_many_arguments)]
pub async fn surgical_polish_v31(
    client: &LLMClient,
    proj_dir: &Path,
    step_tag: &str,
    ch_num: u32,
    text: &str,
    scan: &ReadabilityReport,
    cont_audit: &Value,
    bible: &Value,
    ch_plan: &Value,
    prior_summary: &str,
    prior_tail: &str,
    lang: &str,
    target_words: u32,
) -> (String, ReadabilityReport, Value) {
    let is_chapter_1 = ch_num == 1;
    let is_zh = is_chinese_content(lang);
    let old_high = cont_audit.get("high_bugs").and_then(Value::as_array).cloned().unwrap_or_default();
    let over_words = is_zh && target_words > 0 && scan.char_count > ((target_words as f64) * 1.38) as usize;
    if scan.error_weight <= 1.0 && old_high.is_empty() && !over_words {
        return (text.to_string(), scan.clone(), cont_audit.clone());
    }

    let mut cur_txt = text.to_string();
    let mut cur_scan = scan.clone();
    let mut cur_cont = cont_audit.clone();
    let min_len = if is_zh { ((target_words as f64) * 0.55).max(1200.0) as usize } else { 400 };
    let mut protected = json!({
        "must_preserve_core_setup": ch_plan.get("scene_1_setup"),
        "must_preserve_payoff_and_climax": ch_plan.get("asymmetric_payoff_and_cost"),
        "must_preserve_end_hook": ch_plan.get("chapter_end_strong_hook")
    });

    if let Some(note) = bible["creative_intent"].as_str() { protected["creative_intent"] = json!(note); }
    for pass in 0..2 {
        let high_bugs = cur_cont.get("high_bugs").and_then(Value::as_array).cloned().unwrap_or_default();
        let bloated = is_zh && target_words > 0 && cur_scan.char_count > ((target_words as f64) * 1.38) as usize;
        let need_static = cur_scan.error_weight > 1.5 || (pass == 0 && cur_scan.error_weight > 1.0) || bloated;
        if high_bugs.is_empty() && !need_static {
            break;
        }
        let mut issues = Map::new();
        if !high_bugs.is_empty() {
            issues.insert("continuity_and_logic_bugs_MUST_FIX".into(), json!(high_bugs.iter().take(5).cloned().collect::<Vec<_>>()));
        }
        if need_static {
            if cur_scan.ai_slop_count > 0 { issues.insert("ai_slop_count".into(), json!(cur_scan.ai_slop_count)); }
            if !cur_scan.negation_pivot_excess.is_empty() { issues.insert("negation_pivots_rewrite_directly".into(), json!(cur_scan.negation_pivot_excess)); }
            if cur_scan.announcer_line_count > 1 { issues.insert("announcer_single_lines_merge".into(), json!(cur_scan.announcer_lines)); }
            if cur_scan.mind_mouth_tic_count > 1 { issues.insert("mind_mouth_tic_max_1".into(), json!(cur_scan.mind_mouth_tic_count)); }
            if !cur_scan.action_tic_excess.is_empty() { issues.insert("repeated_micro_actions_diversify".into(), json!(cur_scan.action_tic_excess)); }
            if cur_scan.wiki_lecture_count > 0 { issues.insert("wiki_lecture_count".into(), json!(cur_scan.wiki_lecture_count)); }
            if !cur_scan.spoiler_hits.is_empty() { issues.insert("forbidden_spoilers".into(), json!(cur_scan.spoiler_hits)); }
            if !cur_scan.opening_premature_terms.is_empty() { issues.insert("ch1_opening_forbidden".into(), json!(cur_scan.opening_premature_terms)); }
            if cur_scan.dense_simile_para_count > 0 { issues.insert("dense_simile_para_count".into(), json!(cur_scan.dense_simile_para_count)); }
            if !cur_scan.stray_english_words.is_empty() { issues.insert("stray_english_words".into(), json!(cur_scan.stray_english_words)); }
            if cur_scan.ai_flavor_score >= 4.0 && !cur_scan.ai_risk_hints.is_empty() {
                issues.insert("ai_flavor_risk_hints".into(), json!(cur_scan.ai_risk_hints));
            }
            if bloated {
                issues.insert("trim_bloated_water".into(), json!(format!("当前 {} 字偏长，请删减重复解释与注水段，精炼回 {}~{} 字", cur_scan.char_count, target_words, (target_words as f64 * 1.2) as u32)));
            }
        }
        if issues.is_empty() {
            break;
        }
        let skills_block = build_active_skills_prompt_block(&client.workspace_root, proj_dir, &["rewrite"], &[]);
        let fix_sys = format!(
            "你是顶流商业连载主编兼连续性校对总监（目标语种：{lang}）。{skills_block}请对本章正文做精准局部手术刀精修：\n\
1. 彻底修干净 `continuity_and_logic_bugs_MUST_FIX` 里的规则断言、合同算术、物理空间、时间线与重复台词穿帮；\n\
2. **【核心情节保护锁】绝不允许删毁或平庸化 `PROTECTED_STORY_BEATS` 里规定的核心社死爆点、趣味机制、核心情感台词与章末钩子！** 只能修正逻辑与时空衔接漏洞；\n\
3. 顺手清零清单里的 AI 八股、百科旁白、章末预告腔与注水段，切忌把句子全砍成无连接词的碎句“电报体”，中文统一弯引号“”，只输出纯正文不加标题。"
        );
        let fix_user = format!(
            "【PROTECTED_STORY_BEATS（不可删毁的核心情节点）】：\n{}\n\n【待精修问题与穿帮清单】：\n{}\n\n【待精修原文】：\n{cur_txt}",
            serde_json::to_string_pretty(&protected).unwrap_or_default(),
            serde_json::to_string_pretty(&Value::Object(issues)).unwrap_or_default()
        );
        let tag = if pass == 0 { step_tag.to_string() } else { format!("{step_tag}_p2") };
        let Ok(raw) = client.call_text("prose", &tag, &fix_sys, &fix_user, Some(6200)).await else { break };
        let stripped = strip_chapter_heading(&raw);
        let cand = if is_zh { normalize_cn_quotes(&stripped) } else { stripped };
        let cand_scan = scan_readability_for_lang(&cand, bible, is_chapter_1, lang);
        if cand_scan.char_count < min_len {
            break;
        }
        if !high_bugs.is_empty() {
            let new_cont = audit_continuity_flash(client, &format!("{tag}_re"), ch_num, &cand, bible, prior_summary, prior_tail).await;
            let new_cnt = new_cont.get("high_bugs").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
            if new_cnt < high_bugs.len() || (new_cnt == high_bugs.len() && cand_scan.error_weight < cur_scan.error_weight) {
                cur_txt = cand;
                cur_scan = cand_scan;
                cur_cont = new_cont;
            }
            if new_cnt == 0 && cur_scan.error_weight <= 1.5 {
                break;
            }
        } else {
            if cand_scan.error_weight < cur_scan.error_weight || (bloated && cand_scan.char_count < cur_scan.char_count) {
                cur_txt = cand;
                cur_scan = cand_scan;
            }
            break;
        }
    }
    (cur_txt, cur_scan, cur_cont)
}

/// 计算单章候选稿的 `(pass_gate, zero_high_bugs, score)` 综合排序键（0 穿帮永远压过带穿帮稿）。
pub fn rank_candidate_v31(dec: &Value, scan: &ReadabilityReport, cont_audit: &Value) -> (u8, u8, f64) {
    let high_cnt = cont_audit.get("high_bugs").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let zero_bugs: u8 = if high_cnt == 0 { 1 } else { 0 };
    if dec.get("degraded").and_then(Value::as_bool) == Some(true) {
        return (if zero_bugs == 1 && scan.error_weight <= 1.5 { 1 } else { 0 }, zero_bugs, 8.0 - scan.error_weight * 0.4 - (high_cnt as f64) * 2.5);
    }
    let voice = dec.get("living_voice_and_immersion").and_then(Value::as_f64).unwrap_or(0.0);
    let unp = dec.get("unpredictability_and_logic").and_then(Value::as_f64).unwrap_or(0.0);
    let hook = dec.get("page_turner_hook_pull").and_then(Value::as_f64).unwrap_or(0.0);
    let risk = dec.get("formulaic_or_loredump_risk").and_then(Value::as_f64).unwrap_or(0.5);
    let verdict = dec.get("verdict").and_then(Value::as_str).unwrap_or("revise");
    let comp = dec.get("composite").and_then(Value::as_f64).unwrap_or(voice * 1.4 + unp * 1.4 + hook * 1.4 - risk * 3.5);
    let pass_gate = if zero_bugs == 1
        && scan.error_weight <= 1.5
        && verdict == "pass"
        && comp >= 9.0
        && voice >= 2.15
        && unp >= 2.15
        && hook >= 2.2
        && risk <= 0.12
    {
        1
    } else {
        0
    };
    (pass_gate, zero_bugs, comp - scan.error_weight * 0.35 - (high_cnt as f64) * 2.5)
}

/// 保存用户手动改稿或按导演指令执行单章 AI 精修，并同步重跑机检、场记与合集原稿。
pub async fn save_or_polish_chapter(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    new_text: &str,
    instruction: Option<&str>,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    crate::novel::workspace_descriptor::ensure_workspace_action(&proj_dir, "edit_chapters")?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));

    let raw_final = if let Some(inst) = instruction.map(str::trim).filter(|s| !s.is_empty()) {
        let skills_block = build_active_skills_prompt_block(workspace_root, &proj_dir, &["rewrite"], &[]);
        let sys = format!(
            "你是资深小说精修责编。请严格按照导演指令修改本章正文，保持活人感与节奏张力，严禁添加 AI 套话或标题。\n{}{skills_block}",
            build_profile_prompt_directives(&profile)
        );
        let user = format!("【导演修改要求】：{inst}\n\n【当前章节正文】：\n{new_text}");
        let res = client.call_text("prose", &format!("manual_polish_ch{chapter_num:02}"), &sys, &user, Some(5500)).await?;
        strip_chapter_heading(&res)
    } else {
        strip_chapter_heading(new_text)
    };
    let final_text = if is_chinese_content(&profile.content_language) { normalize_cn_quotes(&raw_final) } else { raw_final };

    crate::novel::workspace_descriptor::ensure_workspace_action(&proj_dir, "edit_chapters")?;
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    let old_text = fs::read_to_string(&ch_path).unwrap_or_default();
    atomic_write_text(&ch_path, &format!("{final_text}\n"))?;
    let eval = evaluate_chapter(&client, chapter_num, &final_text, &bible, &profile.content_language).await;
    atomic_write_json(&proj_dir.join("chapters").join(format!("ch_{chapter_num:03}_eval.json")), &eval)?;
    record_chapter_edit_and_detect_role_diff(&proj_dir, &[chapter_num], &old_text);
    rebuild_manuscripts(&proj_dir)?;
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_self_contradictory_flash_bugs() {
        let raw = vec![
            json!({"severity": "high", "fix_suggestion": "此条不构成bug，应删除此条误报"}),
            json!({"severity": "high", "fix_suggestion": "修正未验收试睡费误算余额"}),
        ];
        let out = filter_self_contradictory_bugs(&raw);
        assert_eq!(out.len(), 1);
    }
}
