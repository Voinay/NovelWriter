//! v3.2 双维精准分流故事圣经与滚动细纲编译器。
//!
//! 关键不变量：
//! 1. 按 `engine_dna × opening_curve` 精准注入唯一匹配的声线与开篇成长曲线；
//! 2. 要求输出 `core_ability_and_upgrade_anchor` 与 3～5 条原子 `rule_assertions`（供下游 Flash 逐条严查）；
//! 3. 自动执行 `sanitize_bible_spoilers` 与动笔前蓝图物理审计及修后复审。

use serde_json::{json, Value};
use std::path::Path;

use crate::novel::blueprint_audit::audit_and_repair_bible_blueprint;
use crate::novel::director_router::{ensure_director_plan, format_director_plan_prompt};
use crate::novel::llm::LLMClient;
use crate::novel::presets::{build_profile_prompt_directives, CreationProfile};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::atomic_write_json;
use crate::novel::writing_rules::{
    build_tone_and_payoff_contract_for_curve, resolve_engine_playbook,
    resolve_engine_playbook_with_flavors, resolve_opening_curve, sanitize_bible_spoilers,
};
use crate::response::{AppError, AppResult};

const REQUIRED_CH_KEYS: &[&str] = &[
    "chapter_num",
    "title",
    "scene_locations",
    "opening_300_hook",
    "obvious_cliche_blacklisted",
    "chekhov_setups",
    "scene_1_setup",
    "unexpected_complication",
    "asymmetric_payoff_and_cost",
    "information_withheld",
    "chapter_end_strong_hook",
];

/// 校验故事圣经是否严格包含全部 `num_chapters` 章与 11 个必需章细纲键。
pub fn bible_schema_valid_v31(bible: &Value, num_chapters: usize) -> bool {
    let Some(plans) = bible.get("chapters_plan").and_then(Value::as_array) else {
        return false;
    };
    if plans.len() < num_chapters {
        return false;
    }
    plans.iter().take(num_chapters).all(|cp| {
        cp.as_object()
            .is_some_and(|obj| REQUIRED_CH_KEYS.iter().all(|k| obj.contains_key(*k)))
    })
}

/// 为历史项目或兜底圣经补齐 v3.2 必备槽位并清洗剧透词表。
pub fn normalize_bible_v31(bible: &mut Value, engine_dna: &str, max_chapter_in_batch: u32) {
    let curve_fallback = resolve_opening_curve(None, bible, &[], "", engine_dna).id;
    if let Some(obj) = bible.as_object_mut() {
        if obj.get("engine_dna").and_then(Value::as_str).unwrap_or("").is_empty() {
            obj.insert("engine_dna".into(), json!(engine_dna));
        }
        let cur_curve = obj.get("opening_curve").and_then(Value::as_str).unwrap_or("");
        if !matches!(cur_curve, "NOVICE_AWAKENING_GROWTH" | "SLICE_COMEDY_DISCOVERY" | "SLICE_MANAGEMENT" | "VETERAN_DIRECT_ACTION") {
            obj.insert("opening_curve".into(), json!(curve_fallback));
        }
        if obj.get("core_ability_and_upgrade_anchor").and_then(Value::as_str).unwrap_or("").is_empty() {
            let ll = obj.get("logline").and_then(Value::as_str).unwrap_or("").to_string();
            obj.insert("core_ability_and_upgrade_anchor".into(), json!(ll));
        }
        if !obj.get("rule_assertions").is_some_and(Value::is_array) {
            obj.insert("rule_assertions".into(), json!([]));
        }
        if !obj.contains_key("open_loops_plan") {
            obj.insert("open_loops_plan".into(), json!([]));
        }
        if let Some(chars) = obj.get_mut("characters").and_then(Value::as_array_mut) {
            for (idx, c) in chars.iter_mut().enumerate() {
                if let Some(co) = c.as_object_mut() {
                    if !co.contains_key("first_appear_ch") {
                        let def_ch = if idx < 2 { 1 } else { (idx as u32).min(max_chapter_in_batch.max(1)) };
                        co.insert("first_appear_ch".into(), json!(def_ch));
                    }
                    if !co.contains_key("name_introduced_how") {
                        co.insert("name_introduced_how".into(), json!("通过现场对话称呼或工牌/契据自然引入姓名"));
                    }
                }
            }
        }
        if let Some(plans) = obj.get_mut("chapters_plan").and_then(Value::as_array_mut) {
            for (idx, cp) in plans.iter_mut().enumerate() {
                if let Some(po) = cp.as_object_mut() {
                    if !po.contains_key("chapter_num") {
                        po.insert("chapter_num".into(), json!(idx + 1));
                    }
                    let s1 = po.get("scene_1_setup").or_else(|| po.get("scene_1_detail")).and_then(Value::as_str).unwrap_or("").to_string();
                    let s2 = po.get("scene_2_detail").and_then(Value::as_str).unwrap_or("").to_string();
                    let payoff = po.get("comedy_and_payoff_highlight").and_then(Value::as_str).unwrap_or("").to_string();
                    let hook = po.get("chapter_end_strong_hook").or_else(|| po.get("chapter_end_hook")).and_then(Value::as_str).unwrap_or("").to_string();
                    po.entry("scene_locations").or_insert_with(|| json!(["主冲突现场"]));
                    po.entry("opening_300_hook").or_insert_with(|| json!(if s1.is_empty() { "开场由主角日常窘境切入首个异常" } else { &s1 }));
                    po.entry("obvious_cliche_blacklisted").or_insert_with(|| json!("严禁回合制放技能与无脑站桩解说"));
                    po.entry("chekhov_setups").or_insert_with(|| json!(if s1.is_empty() { vec!["提前在日常动作中亮出关键物件或规则"] } else { vec![s1.as_str()] }));
                    po.entry("scene_1_setup").or_insert_with(|| json!(s1));
                    po.entry("unexpected_complication").or_insert_with(|| json!(if s2.is_empty() { "第一反应常规方案失灵或反噬" } else { &s2 }));
                    po.entry("asymmetric_payoff_and_cost").or_insert_with(|| json!(if payoff.is_empty() { "靠主角职业经验错位破局并付出真实代价" } else { &payoff }));
                    po.entry("information_withheld").or_insert_with(|| json!("严禁通过遗书或长对白倒完世界观底牌"));
                    po.entry("chapter_end_strong_hook").or_insert_with(|| json!(if hook.is_empty() { "章末落下具象物件异常强钩" } else { &hook }));
                }
            }
        }
    }
    sanitize_bible_spoilers(bible, max_chapter_in_batch);
}

/// 编译并强校验前 `count` 章 v3.2 双维分流故事圣经（含动笔前 Flash 蓝图体检与修后复审）。
#[allow(clippy::too_many_arguments)]
pub async fn compile_bible_v31(
    client: &LLMClient,
    proj_dir: &Path,
    raw_setting: &str,
    compiled_sheet: &str,
    count: u32,
    profile: &CreationProfile,
    engine_dna_hint: &str,
    flavor_ids: &[String],
    intent: &str,
) -> AppResult<Value> {
    let director_plan = ensure_director_plan(client, proj_dir, raw_setting, profile, flavor_ids).await;
    let plan_dna = director_plan
        .as_ref()
        .and_then(|p| p.get("engineDna").or_else(|| p.get("engine_dna")).and_then(Value::as_str))
        .unwrap_or(engine_dna_hint);
    let plan_curve = director_plan
        .as_ref()
        .and_then(|p| p.get("openingCurve").or_else(|| p.get("opening_curve")).and_then(Value::as_str))
        .unwrap_or("");
    let hint_val = json!({
        "engine_dna": plan_dna,
        "opening_curve": plan_curve,
        "genre_and_tone": profile.genre_label,
        "logline": raw_setting
    });
    let (dna, label, anti_rules, _) =
        resolve_engine_playbook_with_flavors(Some(&client.workspace_root), &hint_val, &profile.genre_id, flavor_ids);
    let curve = resolve_opening_curve(Some(&client.workspace_root), &hint_val, flavor_ids, raw_setting, &dna);
    let director_block = director_plan.as_ref().map(format_director_plan_prompt).unwrap_or_default();
    let skills_block = build_active_skills_prompt_block(&client.workspace_root, proj_dir, &["premise"], &[]);
    let directives = format!("{}{director_block}{skills_block}", build_profile_prompt_directives(profile));
    let mut tone_contract = build_tone_and_payoff_contract_for_curve(flavor_ids, raw_setting, &curve.id);
    if !intent.is_empty() {
        tone_contract.push_str("\n优先级：立项要求高于默认套路。已指定短篇或人物范围时，可用内心、环境或关系作阻力，允许不适用的长线伏笔或敌对势力留空，按要求闭合主事件。");
    }

    let sys = format!(
        "你是顶级商业连载总编剧（以读者极度上头、零门槛入戏、活人魅力与强反转为第一优先级）。\n\
参考基调：**{dna}（{label}）** | 开篇节奏参考：**{}（{}）**\n\
{directives}\n\n{anti_rules}\n\n{}\n\n{tone_contract}\n\n\
【故事圣经加厚铁律（字段精炼 1~3 句防截断，完整输出全部 {count} 章）】：\n\
1. **立体人物前史（绝不空降工具人）**：每个核心角色必须写清 `origin_and_backstory`（从哪来/以前干过什么/和搭档怎么凑一块的）、`want_vs_need`（表面欲求 vs 内心软肋）与 `save_the_cat_moment`（首次出场圈粉小瞬间）；\n\
2. **活人阻力与 B 线化学反应**：必须输出 `antagonist_and_friction_matrix`（真正制造麻烦/撒谎/隐瞒/对立的活人或势力，严禁全员好人修机器！）与 `b_story_chemistry`（主角团日常斗嘴、反差幽默与奇异伙伴互动线）；\n\
3. **三层挖坑填坑账本**：`open_loops_plan` 每条标清 `tier`（`micro`|`arc`|`mega`）、`misdirection`（前期如何误导读者）与 `payoff_ch`（计划填坑章）；\n\
4. **每章必有价值翻转与低门槛落地**：每章细纲补充 `value_shift_and_twist`（原以为 A → 结果居然是 B 的真实反转）与 `reader_grounding_note`（前 2 章明确如何用日常常识翻译陌生概念，并借轻倒叙/自然补叙交代人物来历）；奇观与异能高光必须写痛快，严禁为了所谓物理严谨把故事阉割成工业检修教程！\n\
5. `forbidden_premature_spoilers` 与 `ch1_opening_forbidden_terms` 仅写 2~8 字纯字面词且不含前 {count} 章角色名；每章补充 `chapter_entry_mode`、`signature_visual_moment` 与 `pacing_mood`。\n\n\
严格输出单个顶层 JSON Object（必须以 `{{` 开头）：\n\
{{\n\
  \"series_title\": str,\n\
  \"engine_dna\": \"{dna}\",\n\
  \"opening_curve\": \"{}\",\n\
  \"genre_and_tone\": str,\n\
  \"core_ability_and_upgrade_anchor\": str,\n\
  \"b_story_chemistry\": str,\n\
  \"antagonist_and_friction_matrix\": [str],\n\
  \"rule_assertions\": [str, str, str],\n\
  \"narrative_voice_guide\": str,\n\
  \"logline\": str,\n\
  \"ch1_opening_forbidden_terms\": [str],\n\
  \"forbidden_premature_spoilers\": [str],\n\
  \"open_loops_plan\": [{{\"loop_id\": \"L1\", \"tier\": \"micro|arc|mega\", \"question_in_reader_mind\": str, \"plant_in_ch\": int, \"payoff_ch\": int, \"misdirection\": str, \"clue_via_object_not_speech\": str, \"do_not_reveal_yet\": str}}],\n\
  \"show_dont_tell_playbook\": [{{\"rule_name\": str, \"forbid_wiki_tell\": str, \"must_act_out_as\": str}}],\n\
  \"characters\": [{{\"name\": str, \"first_appear_ch\": int, \"name_introduced_how\": str, \"role\": str, \"origin_and_backstory\": str, \"want_vs_need\": str, \"save_the_cat_moment\": str, \"vivid_traits\": str, \"surface_persona\": str, \"hidden_agenda_or_flaw\": str, \"speech_style\": str}}],\n\
  \"chapters_plan\": [{{\"chapter_num\": 1, \"title\": str, \"chapter_entry_mode\": str, \"pacing_mood\": str, \"signature_visual_moment\": str, \"scene_locations\": [\"主场景\"], \"reader_grounding_note\": str, \"opening_300_hook\": str, \"obvious_cliche_blacklisted\": str, \"chekhov_setups\": [str], \"scene_1_setup\": str, \"unexpected_complication\": str, \"value_shift_and_twist\": str, \"asymmetric_payoff_and_cost\": str, \"information_withheld\": str, \"chapter_end_strong_hook\": str}}]\n\
}}",
        curve.id, curve.label, curve.bible_pacing_rule, curve.id
    );
    let sheet_block = if compiled_sheet.trim().is_empty() { String::new() } else { format!("\n\n【总编戏剧执行单】：\n{compiled_sheet}") };
    let user = format!("【创作者原始设定、拍板方案与排雷补丁】：\n{raw_setting}{sheet_block}\n\n请输出前 {count} 章《v3.2 故事圣经》JSON Object：");

    let bible_max_tok = (5200 + count * 1200).clamp(7800, 18000);
    let mut bible = client
        .call_json("reasoning", "v31_pilot_bible", &sys, &user, Some(bible_max_tok))
        .await
        .unwrap_or(Value::Null);

    if !bible_schema_valid_v31(&bible, count as usize) {
        let fix_user = format!(
            "请严格按顶层 JSON Object（必须以 `{{` 开头！）精炼完整输出全部 {count} 章《v3.2 故事圣经》，每章必须包含全部必需键 `{:?}`：\n\n【设定】：\n{raw_setting}{sheet_block}",
            REQUIRED_CH_KEYS
        );
        if let Ok(repaired) = client.call_json("prose", "v31_pilot_bible_fix", &sys, &fix_user, Some(bible_max_tok)).await {
            bible = repaired;
        }
    }

    if !bible.is_object() || bible.get("chapters_plan").and_then(Value::as_array).is_none_or(|a| a.is_empty()) {
        return Err(AppError::llm("v3.2 故事圣经编译未返回有效 chapters_plan，请重试或检查模型槽位"));
    }

    normalize_bible_v31(&mut bible, &dna, count);
    if let Some(obj) = bible.as_object_mut() {
        obj.insert("opening_curve".into(), json!(curve.id));
        if let Some(dp) = director_plan {
            obj.insert("director_plan".into(), dp);
        }
    }
    if !intent.is_empty() {
        bible["creative_intent"] = json!(intent);
    }
    bible = audit_and_repair_bible_blueprint(
        client, proj_dir, bible, raw_setting, &tone_contract, &dna, &curve.bible_pacing_rule, count,
    )
    .await;
    // 作者要求不允许被模型的蓝图修复覆盖或凭空创建。
    if let Some(fields) = bible.as_object_mut() {
        if intent.is_empty() { fields.remove("creative_intent"); }
        else { fields.insert("creative_intent".into(),json!(intent)); }
    }
    atomic_write_json(&proj_dir.join("story_bible.json"), &bible)?;
    Ok(bible)
}

/// 规划续写/大改向批次的细纲（避免向模型倾倒冗余旧章）。
#[allow(clippy::too_many_arguments)]
pub async fn plan_batch_v31(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    ledger: &Value,
    mode: &str,
    start_ch: u32,
    end_ch: u32,
    effective_brief: &str,
    profile: &CreationProfile,
) -> AppResult<Value> {
    let (dna, label, anti_rules, _) = resolve_engine_playbook(Some(&client.workspace_root), bible, &profile.genre_id);
    let director_block = profile.director_plan.as_ref().or_else(|| bible.get("director_plan")).map(format_director_plan_prompt).unwrap_or_default();
    let skills_block = build_active_skills_prompt_block(&client.workspace_root, proj_dir, &["premise"], &[]);
    let directives = format!("{}{director_block}{skills_block}", build_profile_prompt_directives(profile));
    let sys = format!(
        "你是顶级商业连载总编（参考基调：{dna}/{label}）。请规划第 {start_ch} 至第 {end_ch} 章细纲：每章必须设计活人阻力与真实的 `value_shift_and_twist`（原以为 A → 结果居然是 B 的认知反转）、保留主角团 B 线互动化学反应、推进三层伏笔账本，严禁平铺直叙修设备或复读前文台词。\n\
{directives}\n{anti_rules}\n\
严格输出单个 JSON Object：\n\
{{\"new_characters\": [{{\"name\": str, \"first_appear_ch\": {start_ch}, \"name_introduced_how\": str, \"role\": str, \"origin_and_backstory\": str, \"vivid_traits\": str, \"speech_style\": str}}], \"chapters_plan\": [{{\"chapter_num\": {start_ch}, \"title\": str, \"chapter_entry_mode\": str, \"pacing_mood\": str, \"signature_visual_moment\": str, \"scene_locations\": [\"主场景\"], \"opening_300_hook\": str, \"obvious_cliche_blacklisted\": str, \"chekhov_setups\": [str], \"scene_1_setup\": str, \"unexpected_complication\": str, \"value_shift_and_twist\": str, \"asymmetric_payoff_and_cost\": str, \"information_withheld\": str, \"chapter_end_strong_hook\": str}}]}}"
    );
    let mut compact_bible = json!({
        "series_title": bible.get("series_title"),
        "engine_dna": dna,
        "opening_curve": bible.get("opening_curve"),
        "rule_assertions": bible.get("rule_assertions"),
        "genre_and_tone": bible.get("genre_and_tone"),
        "narrative_voice_guide": bible.get("narrative_voice_guide"),
        "logline": bible.get("logline"),
        "open_loops_plan": bible.get("open_loops_plan"),
        "characters": bible.get("characters"),
    });
    if let Some(note) = bible["creative_intent"].as_str() { compact_bible["creative_intent"] = json!(note); }
    let momentum = crate::novel::ledger_sync::build_serial_momentum_brief(bible, ledger, start_ch);
    let momentum_block = if momentum.is_empty() { String::new() } else { format!("\n\n{momentum}") };
    let user = format!(
        "【核心设定摘要】：\n{}\n\n【防吃书硬账本】：\n{}{momentum_block}\n\n【本轮导演要求（mode={mode}）】：\n{}",
        serde_json::to_string_pretty(&compact_bible).unwrap_or_default(),
        serde_json::to_string_pretty(ledger).unwrap_or_default(),
        if effective_brief.is_empty() { "顺接上一章悬念自然推进，升级机制博弈与反差钩子。" } else { effective_brief }
    );
    let batch_n = end_ch.saturating_sub(start_ch) + 1;
    let batch_max_tok = (4800 + batch_n * 1200).clamp(6400, 16000);
    let batch = client
        .call_json("reasoning", &format!("v31_batch_plan_{start_ch}_{end_ch}"), &sys, &user, Some(batch_max_tok))
        .await?;
    atomic_write_json(&proj_dir.join(format!("batch_plan_ch{start_ch:02}_to_{end_ch:02}.json")), &batch)?;
    Ok(batch)
}
