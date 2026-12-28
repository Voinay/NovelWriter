//! v3.2 双维分流连载主笔管线 —— 创作做减法、校验放下游 + 防剧透单章隔离 + Flash 穿帮审计 + Decision 盲读闭环。
//!
//! 关键不变量：
//! 1. 主笔提示极简减负（仅注入 1 套引擎声线 + 1 条曲线提示 + 简短规则硬断言 + 4 条底线），严禁堆砌负面禁令压垮文笔；
//! 2. 每章走「静态机检 + Flash 规则/空间/合同审计 → 核心情节保护精修 → 曲线差异化 Decision 盲读」双轮择优闭环；
//! 3. 长程连载自动维护去毒场记卡、每 3 章滚动硬账本与专职场记入账。
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tauri::AppHandle;
use crate::drama::archivist::sync_single_chapter_archivist;
use crate::novel::auditor::{normalize_cn_quotes, scan_readability_for_lang, strip_chapter_heading};
use crate::novel::bible_v31::{compile_bible_v31, normalize_bible_v31, plan_batch_v31};
use crate::novel::continuity_flash::{audit_continuity_flash, rank_candidate_v31, surgical_polish_v31};
pub use crate::novel::continuity_flash::save_or_polish_chapter;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::director_router::format_director_plan_prompt;
use crate::novel::greenlight::compile_user_intent;
use crate::novel::languages::{format_chapter_length_target, is_chinese_content};
use crate::novel::ledger_sync::{
    build_prior_summary, evaluate_chapter_decision_only, extract_mini_continuity, pick_chapter_plan,
    refresh_rolling_ledger,
};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::{build_finale_chapter_directive_with_mode, build_profile_prompt_directives, load_creation_profile, CreationProfile};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, init_project_dir, list_chapter_numbers, read_json_opt,
    rebuild_manuscripts, utc_now_iso,
};
use crate::novel::writing_rules::{
    resolve_engine_playbook, resolve_opening_curve, sanitize_bible_spoilers,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;
/// 按章号 `ch_num` 严格做防剧透隔离，撰写单章并完成 v3.2 双审精修与盲读门控。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn write_single_chapter(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    profile: &CreationProfile,
    ch_plan: &Value,
    next_ch_title: Option<&str>,
    ch_num: u32,
    prior_tail: &str,
    prior_summary: &str,
) -> AppResult<String> {
    let mut local_plan = ch_plan.clone();
    let guest = crate::drama::actor_launch::guest::brief(proj_dir,ch_num)?;
    if !guest.is_empty() { local_plan["guest_appearance"] = json!(guest); }
    if let Some(note) = bible["creative_intent"].as_str() { local_plan["creative_intent"] = json!(note); }
    let ch_plan = &local_plan;
    let is_zh = is_chinese_content(&profile.content_language);
    let len_rule = format_chapter_length_target(&profile.content_language, profile.target_chapter_words);
    let skill_scopes: &[&str] = if ch_plan.get("rewrite_director_brief").is_some() { &["writing", "rewrite"] } else { &["writing"] };
    let skills_block = build_active_skills_prompt_block(&client.workspace_root, proj_dir, skill_scopes, &[]);
    let director_block = profile.director_plan.as_ref().or_else(|| bible.get("director_plan")).map(format_director_plan_prompt).unwrap_or_default();
    let directives = format!("{}{director_block}{skills_block}", build_profile_prompt_directives(profile));
    let (dna, engine_label, anti_rules, rhythm_rules) = resolve_engine_playbook(Some(&client.workspace_root), bible, &profile.genre_id);
    let curve = resolve_opening_curve(Some(&client.workspace_root), bible, &[], "", &dna);
    let voice_guide = bible.get("narrative_voice_guide").and_then(Value::as_str).unwrap_or("");
    let anchor = bible.get("core_ability_and_upgrade_anchor").or_else(|| bible.get("logline")).and_then(Value::as_str).unwrap_or("");
    let assertions_str: String = bible.get("rule_assertions").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).take(5).collect::<Vec<_>>().join("；")).unwrap_or_default();
    let assert_line = if assertions_str.is_empty() { String::new() } else { format!("规则硬断言（严禁违背）：{assertions_str}\n") };
    let spoilers = bible.get("forbidden_premature_spoilers").cloned().unwrap_or_else(|| json!([]));
    let sys = format!(
        "你是顶流商业连载小说主笔（基调参考：{engine_label}）。\n\
{directives}\n叙事声线：{voice_guide}\n\n{anti_rules}\n节奏呼吸：{rhythm_rules}\n{}\n{assert_line}\n\
【四条核心准则】：\n\
1. 禁输出章节标题行，目标体量 {len_rule}；场景随剧情呼吸自然切换，开篇允许冷开场后轻倒叙或自然补叙人物来历；\n\
2. 零门槛常识落地与活人沉浸：前 500 字禁堆陌生行业黑话，用生活常识写清奇观与危机；保留主角鲜活内心吐槽（MRU）与情绪喘息场，让读者先爱上活人再追剧情；\n\
3. 斩断科普问答对白 + 演透反转：严禁两人一问一答互相解释机械或设定原理；每章须演出真实的价值翻转与意料之外的反转钩子，奇观高光要写透写爽；\n\
4. 客观底线：严守前文硬事实与伏笔账本，禁 AI 八股、禁分镜/镜头词、剧透词 `{spoilers}`；中文统一弯引号“”，只输出纯正文。",
        curve.ch_focus_hint
    );
    let filter_by_ch = |arr_key: &str, ch_key: &str| -> Vec<Value> {
        bible.get(arr_key).and_then(Value::as_array).map(|arr| {
            arr.iter()
                .filter(|it| it.get(ch_key).and_then(Value::as_u64).unwrap_or(1) <= ch_num as u64)
                .cloned()
                .collect()
        }).unwrap_or_default()
    };
    let visible_chars = filter_by_ch("characters", "first_appear_ch");
    let active_loops = filter_by_ch("open_loops_plan", "plant_in_ch");
    let playbook_sd = bible.get("show_dont_tell_playbook").cloned().unwrap_or_else(|| json!([]));
    let end_hook = ch_plan.get("chapter_end_strong_hook").or_else(|| ch_plan.get("chapter_end_hook")).and_then(Value::as_str).unwrap_or("章末悬念瞬间");
    let next_anchor = ch_plan.get("next_chapter_opening_anchor").and_then(Value::as_str).unwrap_or("");
    let anchor_note = if next_anchor.is_empty() { String::new() } else { format!("\n【下一章既定开头（重写收尾务必自然对接）】：\n{next_anchor}") };
    let finale_dir = build_finale_chapter_directive_with_mode(ch_num, profile.planned_total_chapters, &profile.ending_mode);
    let bound_note = if profile.planned_total_chapters > 0 && ch_num >= profile.planned_total_chapters {
        finale_dir
    } else {
        let base = match next_ch_title {
            Some(nt) => format!("【断章红线】写到「{end_hook}」瞬间立刻收刀！下一章才写《{nt}》，严禁抢跑！{anchor_note}"),
            None => format!("【收尾强钩】精准刹在「{end_hook}」的悬念瞬间！{anchor_note}"),
        };
        if finale_dir.is_empty() { base } else { format!("{finale_dir}\n{base}") }
    };
    let tail_block = if prior_tail.trim().is_empty() { "（全书第1章开篇：按 opening_300_hook 直接进戏！）" } else { prior_tail };
    let entry_mode = ch_plan.get("chapter_entry_mode").and_then(Value::as_str).unwrap_or("").trim();
    let pacing_mood = ch_plan.get("pacing_mood").and_then(Value::as_str).unwrap_or("").trim();
    let sig_moment = ch_plan.get("signature_visual_moment").and_then(Value::as_str).unwrap_or("").trim();
    let craft_anchor = [
        (!entry_mode.is_empty()).then(|| format!("章首切入：{entry_mode}")),
        (!pacing_mood.is_empty()).then(|| format!("气质档位：{pacing_mood}")),
        (!sig_moment.is_empty()).then(|| format!("本章最该被记住的可见瞬间（允许多给笔墨）：{sig_moment}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("；");
    let craft_block = if craft_anchor.is_empty() { String::new() } else { format!("【本章镜头锚点与呼吸档位】：{craft_anchor}\n\n") };
    let user = format!(
        "{}{craft_block}【截至第 {ch_num} 章已出场人物档案】：\n{}\n\n\
【只演不讲转化手册】：\n{}\n\n\
【本章悄悄藏在物件里的跨章盲盒（绝不说破）】：\n{}\n\n\
{}【上一章末尾衔接】：\n{tail_block}\n\n\
【第 {ch_num} 章细纲】：\n{}\n\n\
{bound_note}\n请直接写出第 {ch_num} 章完整纯正文（不要标题）：",
        if anchor.is_empty() { String::new() } else { format!("【本书核心能力与升级锚点】：{anchor}\n\n") },
        serde_json::to_string_pretty(&visible_chars).unwrap_or_default(),
        serde_json::to_string_pretty(&playbook_sd).unwrap_or_default(),
        serde_json::to_string_pretty(&active_loops).unwrap_or_default(),
        if prior_summary.trim().is_empty() { String::new() } else { format!("【前文硬事实与防吃书承接账本】：\n{prior_summary}\n\n") },
        serde_json::to_string_pretty(ch_plan).unwrap_or_default()
    );
    let mut best_txt = String::new();
    let mut best_scan = scan_readability_for_lang("", bible, ch_num == 1, &profile.content_language);
    let mut best_cont = json!({"has_high_bugs": false, "high_bugs": [], "all_bugs": []});
    let mut best_dec = json!({"degraded": true, "verdict": "degraded_unverified", "composite": 0.0});
    let mut best_rank: (u8, u8, f64) = (0, 0, -999.0);
    for attempt in 0..2 {
        let raw = if attempt == 0 {
            client.call_text("prose", &format!("v31_write_ch{ch_num:02}_r0"), &sys, &user, Some(6200)).await?
        } else {
            let retry_u = format!(
                "{user}\n\n【主编盲读与穿帮打回反馈（上版评分：{}；必须清零的残留穿帮：{}）】：\n最高准则：若残留穿帮指出细纲局部细节与前文规则断言/时间线/合同算术冲突，以彻底清零穿帮和逻辑自洽为最高优先级！请同步提升活人声音、喜剧/戏剧张力与章末克制钩子！",
                serde_json::to_string(&best_dec).unwrap_or_default(),
                serde_json::to_string(&best_cont["high_bugs"]).unwrap_or_default()
            );
            client.call_text("prose", &format!("v31_write_ch{ch_num:02}_r1"), &sys, &retry_u, Some(6200)).await?
        };
        let stripped = strip_chapter_heading(&raw);
        let cand0 = if is_zh { normalize_cn_quotes(&stripped) } else { stripped };
        let scan0 = scan_readability_for_lang(&cand0, bible, ch_num == 1, &profile.content_language);
        let cont0 = audit_continuity_flash(client, &format!("v31_flash_ch{ch_num:02}_r{attempt}"), ch_num, &cand0, bible, prior_summary, prior_tail).await;
        let (cand_txt, cand_scan, cont) = surgical_polish_v31(
            client, proj_dir, &format!("v31_fix_ch{ch_num:02}_r{attempt}"), ch_num, &cand0, &scan0, &cont0, bible, ch_plan, prior_summary, prior_tail, &profile.content_language, profile.target_chapter_words,
        ).await;
        let cand_dec = evaluate_chapter_decision_only(client, ch_num, &engine_label, &curve.id, &cand_txt).await;
        let rank = rank_candidate_v31(&cand_dec, &cand_scan, &cont);
        if best_txt.is_empty() || rank >= best_rank {
            (best_txt, best_scan, best_cont, best_dec, best_rank) = (cand_txt, cand_scan, cont, cand_dec, rank);
        }
        if best_rank.0 == 1 {
            break;
        }
    }
    atomic_write_text(&proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md")), &format!("{best_txt}\n"))?;
    let eval = json!({
        "chapter_num": ch_num,
        "readability": best_scan,
        "continuity_audit": best_cont,
        "decision": best_dec
    });
    atomic_write_json(&proj_dir.join("chapters").join(format!("ch_{ch_num:03}_eval.json")), &eval)?;
    let ch_title = ch_plan.get("title").and_then(Value::as_str).unwrap_or("新章节");
    let _ = sync_single_chapter_archivist(client, proj_dir, ch_num, ch_title, &best_txt).await;
    Ok(best_txt)
}
/// 省心一键直出开篇或整季（默认推导 `engine_dna`）。
pub async fn express_create(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    raw_idea: &str,
    num_chapters: u32,
    profile: CreationProfile,
) -> AppResult<ProjectDetail> {
    express_create_with_engine(app, workspace_root, slug, raw_idea, num_chapters, profile, "", false, &[], None).await
}
/// 携带明确 `engine_dna` 与口味合同直出前 1～12 章正文（设定工坊模式跳过多余 IntentCompiler）。
#[allow(clippy::too_many_arguments)]
pub async fn express_create_with_engine(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    raw_idea: &str,
    num_chapters: u32,
    profile: CreationProfile,
    engine_dna_hint: &str,
    skip_intent_compile: bool,
    flavor_ids: &[String],
    mut launch: Option<crate::drama::actor_launch::Invitation>,
) -> AppResult<ProjectDetail> {
    if raw_idea.trim().is_empty() {
        return Err(AppError::invalid("请输入故事灵感后再启动开篇创作"));
    }
    let brief = crate::drama::actor_launch::prepare(workspace_root, slug, &mut launch)?;
    let count = num_chapters.clamp(1, 12);
    let proj_dir = init_project_dir(workspace_root, slug)?;
    if !list_chapter_numbers(&proj_dir).is_empty() {
        return Err(AppError::exists("该项目已有正文，已阻止覆盖重开；如需开新书请点击左侧「新书」。"));
    }
    let mut meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({"slug": slug}));
    meta["creation_profile"] = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("project.json"), &meta)?;
    atomic_write_text(&proj_dir.join("raw_user_spark.txt"), &format!("{}\n", raw_idea.trim()))?;
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    crate::drama::actor_launch::save(&proj_dir, &launch)?;
    let writing_idea = format!("{raw_idea}{brief}");
    let raw_idea = writing_idea.as_str();
    let compiled_sheet = if skip_intent_compile {
        String::new()
    } else {
        emit_progress(app, slug, "intent", "总编室正在编译分幕戏剧执行单...", 15);
        compile_user_intent(&client, &proj_dir, raw_idea, &profile, "pilot", "").await?.0
    };
    emit_progress(app, slug, "bible", &format!("正在编译并体检前 {count} 章 v3.2 故事圣经..."), 24);
    let approved = skip_intent_compile.then(|| read_json_opt(&proj_dir.join("premise_session.json"))).flatten();
    let intent = approved.as_ref().and_then(|s|s["writing_note"].as_str()).unwrap_or_default();
    let bible = compile_bible_v31(&client, &proj_dir, raw_idea, &compiled_sheet, count, &profile, engine_dna_hint, flavor_ids, intent).await?;
    let plans = bible.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default();
    let anchor = bible.get("core_ability_and_upgrade_anchor").or_else(|| bible.get("logline")).and_then(Value::as_str).unwrap_or("");

    let mut prior_tail = String::new();
    let mut base_ledger = String::new();
    let mut mini_cards: Vec<Value> = Vec::new();
    for idx in 1..=count {
        if idx > 1 && (idx - 1) % 3 == 0 {
            emit_progress(app, slug, "ledger", &format!("正在锁定前 {} 章防吃书硬账本...", idx - 1), 26 + ((idx * 65) / count) as u8);
            if let Ok(ldg) = refresh_rolling_ledger(&client, &proj_dir, &(1..idx).collect::<Vec<_>>()).await {
                base_ledger = serde_json::to_string_pretty(&ldg).unwrap_or(base_ledger);
                mini_cards.clear();
            }
        }
        let prior_summary = build_prior_summary(&base_ledger, &mini_cards);
        emit_progress(app, slug, "writing", &format!("正在撰写、穿帮审计并盲读定稿第 {idx}/{count} 章..."), 28 + ((idx * 68) / count) as u8);
        let (mut ch_plan, next_title) = pick_chapter_plan(&plans, idx, (idx - 1) as usize);
        if !brief.is_empty() && ch_plan.is_object() { ch_plan["acting_note"] = json!(brief); }
        let written = write_single_chapter(&client, &proj_dir, &bible, &profile, &ch_plan, next_title, idx, &prior_tail, &prior_summary).await?;
        let chars: Vec<char> = written.chars().collect();
        prior_tail = chars[chars.len().saturating_sub(1500)..].iter().collect();
        if idx < count && idx % 3 != 0 {
            if let Some(card) = extract_mini_continuity(&client, idx, &written, anchor).await {
                mini_cards.push(card);
            }
        }
    }

    if count >= 3 {
        let _ = refresh_rolling_ledger(&client, &proj_dir, &(1..=count).collect::<Vec<_>>()).await;
    }
    rebuild_manuscripts(&proj_dir)?;
    emit_progress(app, slug, "idle", "全部章节正文、穿帮审计、场记入账与合集原稿已生成完毕！", 100);
    get_project_detail(workspace_root, slug)
}

/// 连载续写或中途混搭大改向（单章防剧透隔离 + v3.2 闭环）。
pub async fn continue_or_pivot(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    mode: &str,
    num_new_chapters: u32,
    user_brief: &str,
    target_words_override: Option<u32>,
) -> AppResult<ProjectDetail> {
    let count = num_new_chapters.clamp(1, 6);
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let mut bible = read_json_opt(&proj_dir.join("story_bible.json"))
        .ok_or_else(|| AppError::not_found("找不到 story_bible.json，请先完成立项"))?;
    let mut profile = load_creation_profile(&proj_dir, &bible);
    if let Some(tw) = target_words_override {
        profile.target_chapter_words = tw.clamp(1500, 5000);
    }

    let existing = list_chapter_numbers(&proj_dir);
    let last_ch = *existing.last().ok_or_else(|| AppError::invalid("尚无已写章节，无法续写"))?;
    let start_ch = last_ch + 1;
    let end_ch = start_ch + count - 1;
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));

    emit_progress(app, slug, "ledger", "正在提取前文防吃书硬账本...", 15);
    let ledger = refresh_rolling_ledger(&client, &proj_dir, &existing).await?;
    let mut effective_brief = user_brief.trim().to_string();
    if mode == "pivot" && !effective_brief.is_empty() {
        emit_progress(app, slug, "intent", "正在通过 IntentCompiler 转译无吃书混搭执行单...", 28);
        let (sheet, _) = compile_user_intent(
            &client, &proj_dir, &effective_brief, &profile, &format!("pivot_ch{start_ch}"),
            &serde_json::to_string_pretty(&ledger).unwrap_or_default(),
        ).await?;
        effective_brief = sheet;
    }

    effective_brief.push_str(&crate::drama::actor_launch::guest::brief(&proj_dir,start_ch)?);
    let preplanned = bible.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default();
    let has_pre = mode == "continue" && (start_ch..=end_ch).all(|n| preplanned.iter().any(|p| p.get("chapter_num").and_then(Value::as_u64) == Some(n as u64)));
    let plans = if has_pre {
        preplanned
    } else {
        emit_progress(app, slug, "plan", &format!("正在规划第 {start_ch}～{end_ch} 章 v3.2 细纲..."), 40);
        let batch = plan_batch_v31(&client, &proj_dir, &bible, &ledger, mode, start_ch, end_ch, &effective_brief, &profile).await?;
        if let Some(new_chars) = batch.get("new_characters").and_then(Value::as_array) {
            if let Some(bc) = bible.get_mut("characters").and_then(Value::as_array_mut) {
                for nc in new_chars {
                    let nm = nc.get("name").and_then(Value::as_str).unwrap_or("").trim();
                    if !nm.is_empty() && !bc.iter().any(|c| c.get("name").and_then(Value::as_str).unwrap_or("").trim() == nm) {
                        bc.push(nc.clone());
                    }
                }
            }
        }
        batch.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default()
    };

    let (dna, _, _, _) = resolve_engine_playbook(Some(workspace_root), &bible, &profile.genre_id);
    normalize_bible_v31(&mut bible, &dna, end_ch);
    sanitize_bible_spoilers(&mut bible, end_ch);
    atomic_write_json(&proj_dir.join("story_bible.json"), &bible)?;
    let anchor = bible.get("core_ability_and_upgrade_anchor").or_else(|| bible.get("logline")).and_then(Value::as_str).unwrap_or("");

    let last_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{last_ch:03}.md"))).unwrap_or_default();
    let lc: Vec<char> = last_txt.chars().collect();
    let mut prior_tail: String = lc[lc.len().saturating_sub(1500)..].iter().collect();
    let base_ledger = serde_json::to_string_pretty(&ledger).unwrap_or_default();
    let mut mini_cards: Vec<Value> = Vec::new();

    for (offset, ch_num) in (start_ch..=end_ch).enumerate() {
        let prior_summary = build_prior_summary(&base_ledger, &mini_cards);
        emit_progress(app, slug, "writing", &format!("正在续写第 {ch_num} 章（本批 {}/{count}）...", offset + 1), 45 + (((offset as u32 + 1) * 50) / count) as u8);
        let (ch_plan, next_title) = pick_chapter_plan(&plans, ch_num, offset);
        let written = write_single_chapter(&client, &proj_dir, &bible, &profile, &ch_plan, next_title, ch_num, &prior_tail, &prior_summary).await?;
        let wc: Vec<char> = written.chars().collect();
        prior_tail = wc[wc.len().saturating_sub(1500)..].iter().collect();
        if ch_num < end_ch {
            if let Some(card) = extract_mini_continuity(&client, ch_num, &written, anchor).await {
                mini_cards.push(card);
            }
        }
    }

    rebuild_manuscripts(&proj_dir)?;
    emit_progress(app, slug, "idle", "连载续写、穿帮审计与合集更新已完成！", 100);
    get_project_detail(workspace_root, slug)
}
