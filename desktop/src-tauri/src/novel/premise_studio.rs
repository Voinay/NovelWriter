//! 普通人 2×2 设定工坊（Premise Studio）—— 零幻觉对标 + Decision 二维路由 + 防坍塌 3 档设定卡 + 静默红队排雷。
//!
//! 关键边界：
//! 1. 共享 `shared/writing_rules/seed_bank.json`，点击“换一批”自动排除上一批已抽职业与规则牙齿种子；
//! 2. 严禁覆盖已有章节（`chapters/ch_*.md` 非空时锁定禁止重开）；
//! 3. 选卡后自动静默执行 1 次 5 毒刺红队排雷，并将补丁合入 v3.1 `Story Bible` 直通开篇写作。

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use tauri::AppHandle;

use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::{load_creation_profile, CreationProfile};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, init_project_dir, list_chapter_numbers, read_json_opt,
    utc_now_iso,
};
use crate::novel::writer::express_create_with_engine;
use crate::novel::writing_rules::{
    build_tone_and_payoff_contract, get_flavor_menu, resolve_seed_domain_data,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 零幻觉对标作品熟知度自检（冷门/重名短剧坦诚拒绝瞎编，知名大 IP 抽底层爽感基因）。
pub async fn check_reference_familiarity(workspace_root: &Path, ref_title: &str) -> AppResult<Value> {
    let clean_ref = ref_title.trim().trim_matches(|c| c == '《' || c == '》');
    if clean_ref.is_empty() {
        return Err(AppError::invalid("请输入想对标的作品名"));
    }
    let client = LLMClient::new(workspace_root, None);
    let dec_q = json!({
        "truly_well_known_ip": {
            "type": "choice",
            "instructions": format!("用户提到想对标作品《{clean_ref}》。请极度诚实地判断：这部作品是否是广为人知、有唯一公认原作剧情与核心设定的知名经典/现象级作品（如《哈利波特》《盗墓笔记》《诡秘之主》《凡人修仙传》）？若是冷门、新出或重名泛滥的短剧/网文（如《最强武者》《巷口杂货铺》），必须选 `unknown_or_ambiguous`，严禁瞎编！"),
            "criteria": {
                "well_known_canonical": "广为人知且剧情唯一明确，可准确拆解其核心爽感基因",
                "unknown_or_ambiguous": "冷门、近期新剧、泛称重名或无法确证原著剧情，必须向用户坦白并请其补充简介/点选配方"
            }
        }
    });
    let dec = client.decide("ref_check", &format!("待对标作品名：《{clean_ref}》"), &dec_q).await;
    let choice = dec
        .pointer("/answers/truly_well_known_ip/choice")
        .and_then(Value::as_str)
        .unwrap_or("unknown_or_ambiguous");
    if choice != "well_known_canonical" {
        return Ok(json!({
            "ref_title": clean_ref,
            "known": false,
            "honest_reply": format!("我这边没有读过《{clean_ref}》的原著（或该片名/书名存在多个不同版本），为了不瞎编跑偏，你可以把它的 100～300 字简介贴进来，或者直接从下方「爽感配方菜单」点 1～2 个你最爱的味道！"),
            "suggested_flavor_menu": get_flavor_menu(Some(workspace_root))
        }));
    }
    let sys_p = "请只提取该知名作品最让人上头的底层叙事与情绪爽感基因（严禁照搬其专有名词/角色名/学校名），输出 JSON Object：{\"ref_title\": str, \"confirm_one_liner\": str, \"extracted_dna\": [str, str, str], \"anti_copy_guard\": str}";
    let dna = client
        .call_json("fast", "ref_dna", sys_p, &format!("作品：《{clean_ref}》"), Some(800))
        .await
        .unwrap_or_else(|_| json!({}));
    let mut out = dna.as_object().cloned().unwrap_or_default();
    out.insert("ref_title".into(), json!(clean_ref));
    out.insert("known".into(), json!(true));
    Ok(Value::Object(out))
}

/// Decision 二维诊断路由（完整度 × 俗套度 × 独创火花 → 四象限分流）。
pub async fn route_premise_2d(client: &LLMClient, tag: &str, raw_input: &str) -> Value {
    let questions = json!({
        "completeness": {
            "type": "score",
            "instructions": "评估这份输入的【具象完整度】：是否已经写出鲜活主角处境、具体第1场戏画面、清晰规则案例与多章推进脉络？",
            "criteria": [
                "极简模糊想法或仅几个标签，缺少具体人物与第一场戏",
                "有初步方向或单点脑洞，但缺少具体搭档/规则边界/分章事件",
                "有较完整人物与剧情主干，局部细节可加深",
                "极其完整丰满，自带鲜活名场面、具体规则案例与长线脉络"
            ]
        },
        "cliche_mass_market_prob": {
            "type": "noul",
            "instructions": "这份设定是否高度落入网文大基数平庸套路（例如：废脉退婚+戒指老爷爷+境界表、无脑签到系统、冷酷龙傲天装逼、缺乏独特反差机制或生活质感）？若自带独特反差规则与烟火细节则风险极低。"
        },
        "distinctive_spark_score": {
            "type": "score",
            "instructions": "这份输入里是否已经存在让人眼前一亮的【独创反差机制或记忆点场景】？",
            "criteria": [
                "纯大基数常见套路或空泛题材词，无独特记忆点",
                "略有小亮点但整体仍偏常规",
                "有清晰好玩的核心反差机制或高辨识度切入点",
                "极具辨识度的爆款级原创戏核（如独特的跨界交易规则、极具烟火气的奇绝反差）"
            ]
        }
    });
    let dec = client.decide(&format!("premise_2d_{tag}"), raw_input, &questions).await;
    let degraded = dec.get("degraded").and_then(Value::as_bool) == Some(true);
    let (comp, cliche, spark) = if degraded {
        let len = raw_input.trim().chars().count();
        let c = if len >= 900 { 2.3 } else if len >= 260 { 1.6 } else { 0.6 };
        let cl = if ["退婚", "废脉", "签到系统", "龙傲天"].iter().any(|w| raw_input.contains(w)) { 0.68 } else { 0.25 };
        let sp = if len >= 900 && cl < 0.35 { 2.2 } else { 1.2 };
        (c, cl, sp)
    } else {
        let r = |p: &str, def: f64| dec.pointer(p).and_then(Value::as_f64).map(|v| (v * 1000.0).round() / 1000.0).unwrap_or(def);
        (
            r("/answers/completeness/score", 0.5),
            r("/answers/cliche_mass_market_prob/noul", 0.5),
            r("/answers/distinctive_spark_score/score", 0.5),
        )
    };
    let quadrant = if comp >= 2.1 && cliche < 0.30 && spark >= 2.0 {
        "Q4_PRESERVE_ORIGINAL"
    } else if comp >= 1.5 && (cliche >= 0.45 || spark < 1.6) {
        "Q2_CLICHE_MUTATE"
    } else if comp < 1.5 && spark >= 1.8 && cliche < 0.35 {
        "Q3_SHARP_SPARK_EXPAND"
    } else {
        "Q1_VAGUE_GENERATE"
    };
    json!({
        "degraded": degraded,
        "completeness": comp,
        "cliche_mass_market_prob": cliche,
        "distinctive_spark_score": spark,
        "quadrant": quadrant
    })
}

fn json_str_vec(val: Option<&Value>, key: &str) -> Vec<String> {
    val.and_then(|v| v.get(key))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

fn sample_fresh_seeds(pool: &[String], excluded: &HashSet<String>, count: usize, offset: usize) -> Vec<String> {
    let mut avail: Vec<String> = pool.iter().filter(|x| !excluded.contains(*x)).cloned().collect();
    if avail.len() < count {
        avail = pool.to_vec();
    }
    if avail.is_empty() {
        return Vec::new();
    }
    let start = (offset.saturating_mul(3)) % avail.len();
    (0..count.min(avail.len())).map(|i| avail[(start + i) % avail.len()].clone()).collect()
}

/// 设定工坊主入口：二维分流 + 生成防坍塌 3 档设定卡（支持换一批自动继承上次输入与可选调整意见）。
#[allow(clippy::too_many_arguments)]
pub async fn diagnose_premise_cards(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    raw_idea: &str,
    profile: CreationProfile,
    flavor_ids: Vec<String>,
    ref_title: String,
    refresh_cards: bool,
    refresh_feedback: String,
) -> AppResult<ProjectDetail> {
    let proj_dir = init_project_dir(workspace_root, slug)?;
    if !list_chapter_numbers(&proj_dir).is_empty() {
        return Err(AppError::exists("该项目已有正文，已锁死设定重开；请点击左侧「新书」创建新项目。"));
    }

    let prev = if refresh_cards { read_json_opt(&proj_dir.join("premise_session.json")) } else { None };
    let base_idea = if !raw_idea.trim().is_empty() {
        raw_idea.trim().to_string()
    } else {
        prev.as_ref()
            .and_then(|p| p.get("original_raw_idea").or_else(|| p.get("raw_input")).and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let eff_flavors = if !flavor_ids.is_empty() { flavor_ids } else { json_str_vec(prev.as_ref(), "flavor_ids") };
    let fb = refresh_feedback.trim().to_string();
    if base_idea.is_empty() && eff_flavors.is_empty() && fb.is_empty() {
        return Err(AppError::invalid("请至少输入一句话灵感，或点选 1～2 个爽感口味标签"));
    }

    let mut meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({"slug": slug}));
    meta["creation_profile"] = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("project.json"), &meta)?;

    let mut used_jobs = json_str_vec(prev.as_ref(), "used_jobs");
    let mut used_teeth = json_str_vec(prev.as_ref(), "used_rule_teeth");
    let batch_no = prev.as_ref().and_then(|p| p.get("batch_no")).and_then(Value::as_u64).unwrap_or(0) as usize + 1;

    let menu = get_flavor_menu(Some(workspace_root));
    let flavor_labels: Vec<String> = menu.iter().filter(|m| eff_flavors.contains(&m.id)).map(|m| m.label.clone()).collect();
    let mut effective_input = base_idea.clone();
    if !flavor_labels.is_empty() && !effective_input.contains("【点选爽感配方：") {
        let prefix = format!("【点选爽感配方：{}】", flavor_labels.join(" + "));
        effective_input = if effective_input.is_empty() { prefix } else { format!("{prefix}\n{effective_input}") };
    }

    let ref_check = if !ref_title.trim().is_empty() {
        emit_progress(app, slug, "premise", "正在核验对标作品熟知度...", 15);
        let rc = check_reference_familiarity(workspace_root, &ref_title).await?;
        if rc.get("known").and_then(Value::as_bool) == Some(true) && !effective_input.contains("爽感基因（禁照搬专名）") {
            effective_input.push_str(&format!("\n\n【对标《{}》爽感基因（禁照搬专名）】：{}", rc["ref_title"].as_str().unwrap_or(""), rc["extracted_dna"]));
        }
        Some(rc)
    } else {
        prev.as_ref().and_then(|p| p.get("reference_check")).filter(|v| !v.is_null()).cloned()
    };

    atomic_write_text(&proj_dir.join("raw_input.txt"), &format!("{effective_input}\n"))?;
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));

    emit_progress(app, slug, "premise", "正在分析设定完整度与原创度...", 30);
    let route = route_premise_2d(&client, slug, &effective_input).await;
    let quadrant = route.get("quadrant").and_then(Value::as_str).unwrap_or("Q1_VAGUE_GENERATE");

    if quadrant == "Q4_PRESERVE_ORIGINAL" && !refresh_cards {
        let session = json!({
            "status": "PRESERVE_READY",
            "original_raw_idea": base_idea,
            "raw_input": effective_input,
            "flavor_ids": eff_flavors,
            "reference_check": ref_check,
            "route": route,
            "batch_no": batch_no,
            "cards_pack": Value::Null,
            "used_jobs": used_jobs,
            "used_rule_teeth": used_teeth
        });
        atomic_write_json(&proj_dir.join("premise_session.json"), &session)?;
        emit_progress(app, slug, "idle", "检测到高原创成熟原稿，已锁定 100% 原味保护直通！", 100);
        return get_project_detail(workspace_root, slug);
    }

    emit_progress(app, slug, "premise", "正在注入全新灵感种子生成 3 套候选故事方案...", 60);
    let (domain_key, bank) = resolve_seed_domain_data(Some(workspace_root), &profile.genre_id, &effective_input);
    let jobs_pool = json_str_vec(Some(&bank), "jobs");
    let teeth_pool = json_str_vec(Some(&bank), "rule_teeth");
    let jobs = sample_fresh_seeds(&jobs_pool, &used_jobs.iter().cloned().collect(), 4, batch_no);
    let teeth = sample_fresh_seeds(&teeth_pool, &used_teeth.iter().cloned().collect(), 4, batch_no);
    let tone_contract = build_tone_and_payoff_contract(&eff_flavors, &effective_input);
    let skills_block = build_active_skills_prompt_block(workspace_root, &proj_dir, &["premise"], &[]);

    let q_hint = match quadrant {
        "Q2_CLICHE_MUTATE" => "用户给的是传统大基数套路，绝不贬低其爽感母核！卡A做原味防踩坑精修；卡B做【80%保核+20%黄金异化】；卡C做【底层世界观颠覆】。",
        "Q3_SHARP_SPARK_EXPAND" => "用户给了一句很亮眼的核心脑洞，3张卡全部锁死该脑洞，只在切入风味（轻喜/悬疑/暗黑规则）上拉开差异。",
        _ => "用户给的是极泛方向/爽感配方，请用完全不同的机制造出 3 个梯度鲜明的爆款候选！",
    };
    let sys = format!(
        "你是白金总编兼剧集策划「高概念设定工坊总监」。当前象限：{quadrant}。\n{q_hint}\n{tone_contract}{skills_block}\n\
每张卡必须咬死四齿轮模型（贴合用户设定身份的接地气日常细节+带牙齿死角的规则+不断粮单元引擎+前3章禁说破的冰山底牌），且 `opening_150_scene_slice` **必须直接发生在第 1 章主冲突现场**（严禁拍 MV 式校外/无关过场）。\n\
种子本土化铁律：参考种子职业={:?}/{:?} 与规则牙齿={:?}/{:?}，**若种子与用户明确指定的身份/场景冲突（如大学生/校园），必须自然改造成贴合该身份的日常兼职/校内场景，严禁硬焊违和职业**；禁碰黑名单：{}。\n\
严格输出单个 JSON Object：{{\"detected_emotional_core\": str, \"friendly_opening_note\": str, \"cards\": [{{\"tier\": \"A_STEADY\"|\"B_GOLDEN_MUTATION\"|\"C_BREAKTHROUGH\", \"tier_label\": str, \"recommended\": bool, \"working_title\": str, \"engine_dna\": \"COMEDY_MISUNDERSTANDING_GROWTH\"|\"SLICE_COMEDY_RULE\"|\"SPECTACLE_ACTION\"|\"MYSTERY_RULE_HORROR\"|\"EMOTION_COUNTERATTACK\", \"one_line_irony\": str, \"protagonist_job_and_plight\": str, \"rule_teeth_and_loophole\": str, \"iceberg_secret_do_not_dump_early\": str, \"opening_150_scene_slice\": str, \"future_3_distinct_cases\": [str, str, str]}}]}}",
        jobs.get(0..2).unwrap_or(&jobs),
        jobs.get(2..4).unwrap_or(&jobs),
        teeth.get(0..2).unwrap_or(&teeth),
        teeth.get(2..4).unwrap_or(&teeth),
        bank["cliche_blacklist"]
    );
    let prev_titles: Vec<String> = prev.as_ref().and_then(|p| p.pointer("/cards_pack/cards")).and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|c| {
            let t = c.get("working_title").and_then(Value::as_str)?;
            Some(format!("《{t}》（{}）", c.get("one_line_irony").and_then(Value::as_str).unwrap_or("")))
        }).collect()).unwrap_or_default();
    let prev_note = if prev_titles.is_empty() { String::new() } else { format!("\n\n【上一批已看过但想换掉的方案（严禁重复相同套路/职业/书名）】：\n{}", prev_titles.join("\n")) };
    let fb_note = if fb.is_empty() { String::new() } else { format!("\n\n【创作者本轮换一批的明确调整意见（务必重点响应）】：\n{fb}") };
    let user = format!("【用户原始输入】：\n{effective_input}{prev_note}{fb_note}\n\n请生成 3 张全新且梯度分明的高概念设定卡 JSON Object：");
    let cards_pack = match client.call_json("reasoning", &format!("premise_cards_b{batch_no}"), &sys, &user, Some(5500)).await {
        Ok(v) if v.get("cards").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) => v,
        _ => client.call_json("prose", &format!("premise_cards_fix_b{batch_no}"), &sys, &user, Some(5500)).await?,
    };
    for j in jobs { if !used_jobs.contains(&j) { used_jobs.push(j); } }
    for t in teeth { if !used_teeth.contains(&t) { used_teeth.push(t); } }
    let session = json!({
        "status": "CARDS_READY", "original_raw_idea": base_idea, "raw_input": effective_input,
        "domain": domain_key, "flavor_ids": eff_flavors, "reference_check": ref_check,
        "route": route, "batch_no": batch_no, "last_refresh_feedback": fb,
        "cards_pack": cards_pack, "used_jobs": used_jobs, "used_rule_teeth": used_teeth
    });
    atomic_write_json(&proj_dir.join("premise_session.json"), &session)?;
    emit_progress(app, slug, "idle", "3 套候选故事方案已生成，请直接读试读切片拍板！", 100);
    get_project_detail(workspace_root, slug)
}

/// 选卡后 1 步静默「红队 5 毒刺排雷」，并立即编译 v3.1 故事圣经直出开篇章节。
pub async fn confirm_premise_and_write(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    selected_tier: &str,
    mix_note: &str,
    num_chapters: u32,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let mut session = read_json_opt(&proj_dir.join("premise_session.json"))
        .ok_or_else(|| AppError::not_found("尚未运行 2×2 设定工坊，请先生成设定卡"))?;
    let bible_existing = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible_existing);
    let raw_input = session.get("raw_input").and_then(Value::as_str).unwrap_or("").to_string();
    let tier_u = selected_tier.trim().to_uppercase();
    let picked = if tier_u != "ORIGINAL" {
        session.pointer("/cards_pack/cards").and_then(Value::as_array).and_then(|arr| {
            arr.iter()
                .find(|c| c.get("tier").and_then(Value::as_str).unwrap_or("").to_uppercase().starts_with(&tier_u[..1.min(tier_u.len())]))
                .or_else(|| arr.get(1).or_else(|| arr.first()))
                .cloned()
        })
    } else {
        None
    };

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let eff_flavors = json_str_vec(Some(&session), "flavor_ids");
    let tone_contract = build_tone_and_payoff_contract(&eff_flavors, &raw_input);
    let mut combined = raw_input.clone();
    let mut engine_dna = String::new();

    if let Some(card) = picked {
        engine_dna = card.get("engine_dna").and_then(Value::as_str).unwrap_or("").to_string();
        emit_progress(app, slug, "redteam", "正在后台静默运行「红队 5 毒刺逻辑排雷」...", 12);
        let rt_sys = format!(
            "你是「故事逻辑红队审计官」。请在不破坏核心爽感与用户口味的前提下，找出 5 个逻辑漏洞并修补成带感戏剧补丁：\n{tone_contract}\n\
严格输出单个 JSON Object：{{\"logic_patches\": [{{\"attack_type\": str, \"sharp_question\": str, \"dramatic_patch\": str}}], \"mandatory_chekhov_setups\": [str, str, str], \"world_gray_market_hook\": str, \"information_withhold_lock\": [str, str]}}"
        );
        let rt_user = format!("【原始输入】：{raw_input}\n\n【选定设定卡】：\n{}", serde_json::to_string_pretty(&card).unwrap_or_default());
        let redteam = client.call_json("reasoning", "premise_redteam", &rt_sys, &rt_user, Some(2800)).await.unwrap_or_else(|_| json!({}));
        session["selected_tier"] = json!(tier_u);
        session["selected_card"] = card.clone();
        session["redteam"] = redteam.clone();
        session["status"] = json!("CONFIRMED");
        atomic_write_json(&proj_dir.join("premise_session.json"), &session)?;
        combined = format!(
            "【用户原始创意】：\n{raw_input}\n\n【拍板高概念设定卡】：\n{}\n{}\n【红队 5 毒刺逻辑排雷补丁】：\n{}",
            serde_json::to_string_pretty(&card).unwrap_or_default(),
            if mix_note.trim().is_empty() { String::new() } else { format!("\n【创作者混搭/补充要求】：{}\n", mix_note.trim()) },
            serde_json::to_string_pretty(&redteam).unwrap_or_default()
        );
    } else if !mix_note.trim().is_empty() {
        combined.push_str(&format!("\n\n【创作者补充要求】：{}", mix_note.trim()));
    }

    express_create_with_engine(app, workspace_root, slug, &combined, num_chapters, profile, &engine_dna, true, &eff_flavors).await
}
