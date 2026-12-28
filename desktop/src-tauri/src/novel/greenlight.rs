//! 灵感转译与双轨立项室 —— 融合正交 `CreationProfile` 并强制保护已有小说不被重开覆盖。
//!
//! 关键安全边界：
//! 1. 一旦目标项目已存在任何已落盘章节（`chapters/ch_*.md`），严禁原位重跑立项覆盖；
//! 2. `compile_user_intent` 与 `diagnose_idea` 均严格读取用户选定的题材与「AI视觉/真人细腻」导向。

use serde_json::{json, Value};
use std::path::Path;
use tauri::AppHandle;

use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::{
    build_profile_prompt_directives, load_creation_profile, CreationProfile,
};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, init_project_dir, list_chapter_numbers, read_json_opt,
    utc_now_iso,
};
use crate::novel::writer::express_create_with_engine;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 将口语化灵感或改向口令结合 `CreationProfile` 转译为《0+5步具象戏剧执行单》。
pub async fn compile_user_intent(
    client: &LLMClient,
    proj_dir: &Path,
    raw_idea: &str,
    profile: &CreationProfile,
    mode: &str,
    prior_context: &str,
) -> AppResult<(String, Value)> {
    let pre_q = json!({
        "needs_expansion_prob": {
            "type": "noul",
            "instructions": "这段用户输入是否只是简短口语想法，需要总编按所选题材与呈现导向扩充具象细节与场面调度？"
        }
    });
    let pre_dec = client.decide(&format!("ic_preroute_{mode}"), raw_idea, &pre_q).await;
    let expand_prob = pre_dec
        .pointer("/answers/needs_expansion_prob/noul")
        .and_then(Value::as_f64)
        .unwrap_or(if raw_idea.chars().count() < 400 { 0.85 } else { 0.35 });

    let directives = format!(
        "{}{}",
        build_profile_prompt_directives(profile),
        build_active_skills_prompt_block(&client.workspace_root, proj_dir, &["premise"], &[])
    );
    if expand_prob < 0.28 && raw_idea.chars().count() > 650 {
        let pass_sheet = format!("## 创作者详尽原案直通执行单\n\n{directives}\n\n{}", raw_idea.trim());
        atomic_write_text(&proj_dir.join(format!("compiled_execution_sheet_{mode}.md")), &pass_sheet)?;
        return Ok((pass_sheet, json!({"route": "preserve_rich_synopsis", "expand_prob": expand_prob})));
    }

    let sys = format!(
        "你是顶级商业小说与影视漫剧双栖总编（Intent Compiler）。\n\
请严格遵循以下【项目创作基线】把创作者口语脑洞扩充为《0+5步戏剧执行单》（Markdown）：\n\
{directives}\n\n\
必须包含：\n\
- 第零步：核心高概念钩子与读者/观众爽点预期；\n\
- 第一步：主角核心处境、利益/生存痛点与标志性随身物件或能力外观；\n\
- 第二步：核心搭档/对手反差关系与说话腔调标签；\n\
- 第三步：2 条“只演不讲”硬边界规则（写成具象动作或冲突现场，严禁百科说明书）；\n\
- 第四步：开篇切入点 + 本轮层层升级的事件与反转（每章场景严控 ≤ 2 个地点，禁止走马灯水过场，第 1～2 章必须落地核心爽点）；\n\
- 第五步：章末留钩与后续长线造戏引擎（简洁完整收尾，严禁写超长截断）。"
    );

    let user = if prior_context.trim().is_empty() {
        format!("【创作者原始灵感】：\n{raw_idea}")
    } else {
        format!("【前文连载硬账本摘要】：\n{prior_context}\n\n【创作者本轮中途大改向/混搭新想法】：\n{raw_idea}")
    };

    let sheet = client
        .call_text("reasoning", &format!("ic_compile_{mode}"), &sys, &user, Some(4800))
        .await?;
    atomic_write_text(
        &proj_dir.join(format!("compiled_execution_sheet_{mode}.md")),
        &format!("{}\n", sheet.trim()),
    )?;
    let meta = json!({"mode": mode, "expand_prob": expand_prob, "compiled_chars": sheet.chars().count()});
    atomic_write_json(&proj_dir.join(format!("intent_compile_{mode}.json")), &meta)?;
    Ok((sheet, meta))
}

/// 运行双轨立项体检（仅限 0 章新建项目，严禁覆盖已有正文）。
pub async fn diagnose_idea(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    raw_idea: &str,
    profile: CreationProfile,
    mut launch: Option<crate::drama::actor_launch::Invitation>,
) -> AppResult<ProjectDetail> {
    let brief = crate::drama::actor_launch::prepare(workspace_root, slug, &mut launch)?;
    if raw_idea.trim().is_empty() {
        return Err(AppError::invalid("请输入至少一句话的故事灵感或人物设定"));
    }
    let proj_dir = init_project_dir(workspace_root, slug)?;
    if !list_chapter_numbers(&proj_dir).is_empty() {
        return Err(AppError::exists(
            "该项目已包含正式小说章节，为防止误覆盖已锁死立项重开；请点击左侧「新书」创建新项目。",
        ));
    }

    let mut meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({"slug": slug}));
    meta["creation_profile"] = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("project.json"), &meta)?;
    atomic_write_text(&proj_dir.join("raw_input.txt"), &format!("{}\n", raw_idea.trim()))?;

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "diagnose", 65);
    emit_progress(app, slug, "diagnose", "正在结合所选题材与导向执行双轨风险探针...", 25);
    let probe_q = json!({
        "novel_world_tax_prob": {"type": "noul", "instructions": "这套设定是否有阅读门槛过高、生造词过多的风险？"},
        "series_exhaustion_prob": {"type": "noul", "instructions": "写完3章后是否有后续乏力风险？"},
        "visual_pacing_risk_prob": {"type": "noul", "instructions": "若改编为视听作品是否有节奏拖沓或视觉焦点模糊的风险？"}
    });
    let dec = client.decide("gl_probes", raw_idea, &probe_q).await;

    emit_progress(app, slug, "diagnose", "正在推演第 4~8 集续航力与首轮 A/B/C 拍板卡...", 65);
    let directives = format!(
        "{}{}",
        build_profile_prompt_directives(&profile),
        build_active_skills_prompt_block(workspace_root, &proj_dir, &["premise"], &[])
    );
    let sys = format!(
        "你是顶级主编兼影视漫剧总制片人。请基于用户选定的创作基线执行双轨体检并生成第 1 轮单题选择题（A/B/C 三选一，A 为最契合当前导向的推荐项）。\n\
{directives}\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"working_title\": str,\n\
  \"editor_honest_summary\": str,\n\
  \"dual_track_verdict\": {{\n\
    \"novel_track\": {{\"grade\": \"S|A|B\", \"strengths\": str, \"risks\": str}},\n\
    \"drama_canvas_track\": {{\"grade\": \"S|A|B\", \"strengths\": str, \"risks\": str}}\n\
  }},\n\
  \"hypothetical_ep4_to_8\": [str, str, str],\n\
  \"pending_question\": {{\n\
    \"round\": 1,\n\
    \"total_planned_rounds\": 2,\n\
    \"focus_gap\": str,\n\
    \"question_to_user\": str,\n\
    \"options\": [\n\
      {{\"key\": \"A\", \"recommended\": true, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str}},\n\
      {{\"key\": \"B\", \"recommended\": false, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str}},\n\
      {{\"key\": \"C\", \"recommended\": false, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str}}\n\
    ]\n\
  }}\n\
}}"
    );
    let user = format!(
        "【原始创意】：\n{raw_idea}{brief}\n\n【探针参考】：{}",
        serde_json::to_string(&dec["answers"]).unwrap_or_default()
    );
    let audit = client.call_json("reasoning", "gl_audit", &sys, &user, Some(3500)).await?;

    let session = json!({
        "launchCast": launch, "raw_input": raw_idea,
        "probes": dec["answers"],
        "audit": audit,
        "current_round": 1,
        "max_rounds": 2,
        "qa_history": [],
        "pending_question": audit.get("pending_question").cloned().unwrap_or(Value::Null),
        "status": "IN_CONSULTATION"
    });
    atomic_write_json(&proj_dir.join("greenlight_session.json"), &session)?;
    emit_progress(app, slug, "idle", "双轨立项体检已就绪", 100);
    get_project_detail(workspace_root, slug)
}

/// 提交立项选择题拍板结果；完成问答后自动按当前 `CreationProfile` 立项开写。
pub async fn answer_greenlight_and_maybe_write(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    choice: &str,
    chapters_to_write: u32,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let mut session = read_json_opt(&proj_dir.join("greenlight_session.json"))
        .ok_or_else(|| AppError::not_found("该项目尚未运行双轨体检"))?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "diagnose", 50);

    let mut launch = crate::drama::actor_launch::restore(&session)?;
    let brief = crate::drama::actor_launch::prepare(workspace_root, slug, &mut launch)?;
    let cur_round = session.get("current_round").and_then(Value::as_u64).unwrap_or(1);
    let max_rounds = session.get("max_rounds").and_then(Value::as_u64).unwrap_or(2);
    let q_text = session
        .pointer("/pending_question/question_to_user")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    if let Some(hist) = session.get_mut("qa_history").and_then(Value::as_array_mut) {
        hist.push(json!({"round": cur_round, "question": q_text, "user_choice": choice.trim()}));
    }

    if cur_round < max_rounds {
        emit_progress(app, slug, "diagnose", "正在根据你的拍板生成最后一轮定调卡...", 50);
        let q_directives = format!(
            "{}{}",
            build_profile_prompt_directives(&profile),
            build_active_skills_prompt_block(workspace_root, &proj_dir, &["premise"], &[])
        );
        let q_sys = format!(
            "你是双栖总编。请按以下基线生成最后一轮单题选择题（A/B/C 三选一，敲定开篇切入场面与核心规则）：\n{q_directives}\n\
严格输出 JSON Object：{{\"round\": 2, \"total_planned_rounds\": 2, \"focus_gap\": str, \"question_to_user\": str, \"options\": [{{\"key\":\"A\",\"recommended\":true,\"title\":str,\"concrete_detail\":str,\"tradeoff_note\":str}},{{\"key\":\"B\",\"recommended\":false,\"title\":str,\"concrete_detail\":str,\"tradeoff_note\":str}},{{\"key\":\"C\",\"recommended\":false,\"title\":str,\"concrete_detail\":str,\"tradeoff_note\":str}}]}}"
        );
        let q_user = format!(
            "【原始创意】：{}\n【已拍板记录】：{}",
            format_args!("{}{brief}", session.get("raw_input").and_then(Value::as_str).unwrap_or("")),
            serde_json::to_string(&session["qa_history"]).unwrap_or_default()
        );
        let next_q = client.call_json("fast", "gl_next_q", &q_sys, &q_user, Some(2200)).await?;
        session["current_round"] = json!(cur_round + 1);
        session["pending_question"] = next_q;
        atomic_write_json(&proj_dir.join("greenlight_session.json"), &session)?;
        emit_progress(app, slug, "idle", "请完成最后一项拍板", 100);
        return get_project_detail(workspace_root, slug);
    }

    session["status"] = json!("GREENLIT");
    session["pending_question"] = Value::Null;
    atomic_write_json(&proj_dir.join("greenlight_session.json"), &session)?;

    let combined_brief = format!(
        "{}\n\n【立项拍板决议】：\n{}",
        session.get("raw_input").and_then(Value::as_str).unwrap_or(""),
        serde_json::to_string_pretty(&session["qa_history"]).unwrap_or_default()
    );
    express_create_with_engine(app, workspace_root, slug, &combined_brief, chapters_to_write, profile, "", false, &[], launch).await
}
