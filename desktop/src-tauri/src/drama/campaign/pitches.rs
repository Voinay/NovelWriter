//! 活动三案比稿生成、已有选稿导入、不可变批次存档与所见即所改并发校验。
//!
//! 关键不变量：
//! 1. 每批提案拥有独立 `batch_id` 与不可变存档，绝不建三本书、不注册正式角色、不写 `ch_001.md`；
//! 2. 候选草稿修订与批准均须在项目写锁内校验 `expected_batch_id`、`expected_candidate_rev` 与 `expected_content_sha256`；
//! 3. 支持零费用导入已有选稿为可编辑工作稿（无需重抽三案），同样经显式批准后落正式来源。

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use tauri::AppHandle;

pub use super::approval::{approve_pitch, read_current_approval, revoke_approval};
use super::brief::{read_brief_revision, read_latest_brief, validate_brief};
use super::checks::{check_pitch_against_brief, check_pitch_non_empty};
use super::locks::{read_json_object_strict, with_project_lock};
use super::prompt::{build_sanitized_creative_prompt, pitch_content_sha256};
use super::{BriefRevisionRecord, CampaignBrief, PitchCandidate, PitchMatchGuard, PitchPack};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::storage::{atomic_write_json, list_chapter_numbers, read_json_opt, utc_now_iso};
use crate::novel::workspace_descriptor::describe_workspace;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 在项目写锁内严格校验当前可见批次、候选修订号与内容摘要，防止旧窗口批准或覆盖新稿。
pub(crate) fn verify_pitch_match_strict(
    pack: &PitchPack,
    pitch: &PitchCandidate,
    guard: &PitchMatchGuard,
) -> AppResult<()> {
    let exp_batch = guard
        .expected_batch_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::invalid("缺少当前可见批次标识 expectedBatchId，请先刷新提案列表"))?;
    if pack.batch_id != exp_batch {
        return Err(AppError::invalid(format!(
            "提案批次已更新（你看到的批次为 {exp_batch}，磁盘最新为 {}），请先刷新查看新批次差异后再操作",
            pack.batch_id
        )));
    }
    let exp_rev = guard
        .expected_candidate_rev
        .ok_or_else(|| AppError::invalid("缺少当前可见候选修订号 expectedCandidateRev，请先刷新提案列表"))?;
    if pitch.candidate_rev != exp_rev {
        return Err(AppError::invalid(format!(
            "该候选提案已被修订至 rev {}（你看到的是 rev {exp_rev}），请先刷新查看最新稿件差异后再操作",
            pitch.candidate_rev
        )));
    }
    let exp_sha = guard
        .expected_content_sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::invalid("缺少当前可见正文摘要 expectedContentSha256，请先刷新提案列表"))?;
    let actual_sha = pitch_content_sha256(pitch);
    if actual_sha != exp_sha {
        return Err(AppError::invalid(
            "你看到的候选内容摘要与磁盘当前内容不一致，请先刷新核对差异后再操作",
        ));
    }
    Ok(())
}

/// 校验并归一化模型返回的三案比稿 JSON，附带逐案差异与风险提示。
pub fn parse_and_validate_pitches(raw: &Value, brief: &CampaignBrief) -> AppResult<Vec<PitchCandidate>> {
    let arr = raw
        .get("candidates")
        .or_else(|| raw.get("pitches"))
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::llm("提案生成未返回 candidates 数组"))?;
    if arr.len() != 3 {
        return Err(AppError::llm(format!("一份 Brief 需返回 3 份候选提案，实际返回 {} 份", arr.len())));
    }
    let mut seen_ids = HashSet::new();
    let mut out = Vec::with_capacity(3);
    for (idx, item) in arr.iter().enumerate() {
        let mut cand: PitchCandidate = serde_json::from_value(item.clone()).unwrap_or_default();
        if cand.pitch_id.trim().is_empty() || !seen_ids.insert(cand.pitch_id.clone()) {
            cand.pitch_id = format!("pitch-{}", idx + 1);
            seen_ids.insert(cand.pitch_id.clone());
        }
        if cand.working_title.trim().is_empty() {
            return Err(AppError::llm(format!("第 {} 份提案缺少标题", idx + 1)));
        }
        if let Some(empty_err) = check_pitch_non_empty(&cand, &brief.duration_budget.delivery_kind) {
            return Err(AppError::llm(format!("提案《{}》不符合交付要求：{empty_err}", cand.working_title)));
        }
        cand.candidate_rev = 1;
        cand.content_sha256 = pitch_content_sha256(&cand);
        let (hard, warn) = check_pitch_against_brief(&cand, brief);
        cand.check_findings = hard.into_iter().map(|h| format!("[阻断] {h}")).chain(warn).collect();
        out.push(cand);
    }
    Ok(out)
}

/// 读取某版 Brief 当前最新的提案批次集合。
pub fn read_pitch_pack(proj_dir: &Path, brief_rev: u32) -> Option<PitchPack> {
    let p = proj_dir.join("state").join("pitches").join(format!("rev_{brief_rev:04}.json"));
    read_json_opt(&p).and_then(|v| serde_json::from_value(v).ok())
}

fn persist_batch_locked(
    proj_dir: &Path,
    brief_rec: &BriefRevisionRecord,
    mut candidates: Vec<PitchCandidate>,
    model_label: &str,
    independent_read: Option<String>,
) -> AppResult<PitchPack> {
    let mut blind_labels = BTreeMap::new();
    let labels = ["甲", "乙", "丙"];
    for (idx, c) in candidates.iter_mut().enumerate() {
        c.candidate_rev = 1;
        c.content_sha256 = pitch_content_sha256(c);
        let (hard, warn) = check_pitch_against_brief(c, &brief_rec.brief);
        c.check_findings = hard.into_iter().map(|h| format!("[阻断] {h}")).chain(warn).collect();
        let lbl = labels.get(idx).copied().unwrap_or("选");
        blind_labels.insert(c.pitch_id.clone(), format!("盲读方案 {lbl}"));
    }
    let batch_id = format!("batch-r{:04}-{}", brief_rec.revision, &uuid::Uuid::new_v4().to_string()[..8]);
    let pack = PitchPack {
        batch_id: batch_id.clone(),
        brief_rev: brief_rec.revision,
        brief_hash: brief_rec.brief_hash.clone(),
        generated_at: utc_now_iso(),
        model_label: model_label.to_string(),
        blind_labels, independent_read,
        candidates,
    };
    let dir = proj_dir.join("state").join("pitches");
    let batches_dir = dir.join("batches");
    fs::create_dir_all(&batches_dir).map_err(|e| AppError::io(e.to_string()))?;
    let pack_val = serde_json::to_value(&pack).unwrap();
    atomic_write_json(&batches_dir.join(format!("{batch_id}.json")), &pack_val)?;
    atomic_write_json(&dir.join(format!("rev_{:04}.json", brief_rec.revision)), &pack_val)?;
    let meta_path = proj_dir.join("project.json");
    if let Some(mut meta) = read_json_object_strict(&meta_path, "project.json")? {
        if meta["workflow_state"].as_str() == Some("draft") {
            meta["workflow_state"] = json!("pitches_ready");
            meta["updated_at"] = json!(utc_now_iso());
            atomic_write_json(&meta_path, &meta)?;
        }
    }
    Ok(pack)
}

/// 纯离线持久化不可变三案比稿批次（绝不创建新书，不写 `ch_001.md`）。
pub fn store_pitch_pack_for_brief(
    proj_dir: &Path,
    brief_rec: &BriefRevisionRecord,
    candidates: Vec<PitchCandidate>,
    model_label: &str,
) -> AppResult<PitchPack> {
    if candidates.len() != 3 {
        return Err(AppError::invalid("提案包必须包含 3 份独立候选"));
    }
    with_project_lock(proj_dir, || persist_batch_locked(proj_dir, brief_rec, candidates, model_label,None))
}

/// 零费用沿用已有选稿/历史试读卡作为可编辑工作稿（无需重抽三案，不自动批准、不授予任何授权）。
#[allow(clippy::too_many_arguments)]
pub fn seed_working_draft_pitch(
    workspace_root: &Path,
    slug: &str,
    brief_rev: Option<u32>,
    working_title: String,
    story_draft: String,
    promo_copy: String,
    source_note: String,
    preserved_facts: Vec<String>,
    estimated_sec: u32,
) -> AppResult<PitchPack> {
    if working_title.trim().is_empty() {
        return Err(AppError::invalid("请填写已有选稿的作品标题"));
    }
    if story_draft.trim().is_empty() && promo_copy.trim().is_empty() {
        return Err(AppError::invalid("请至少提供故事正文或宣发文案"));
    }
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        let meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?.unwrap_or_else(|| json!({}));
        let bible = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?.unwrap_or_else(|| json!({}));
        let ws = describe_workspace(&proj_dir, &meta, &bible, list_chapter_numbers(&proj_dir).len());
        if ws.metadata_conflict || ws.project_mode == "unknown_readonly" || ws.project_mode == "serial_novel" {
            return Err(AppError::invalid("当前项目轨道不支持导入活动工作稿"));
        }
        let brief_rec = match brief_rev {
            Some(r) => read_brief_revision(&proj_dir, r),
            None => read_latest_brief(&proj_dir),
        }
        .ok_or_else(|| AppError::not_found("尚未保存活动 Brief，请先填写并保存需求"))?;
        let _ = validate_brief(&brief_rec.brief)?;

        let prov = source_note.trim();
        let cand = PitchCandidate {
            pitch_id: "draft-1".into(),
            angle: "沿用选稿工作稿".into(),
            source_note: (!prov.is_empty()).then(|| prov.to_string()),
            story_summary: None,
            working_title: working_title.trim().to_string(),
            recommended: false,
            preserved_facts: if preserved_facts.is_empty() { brief_rec.brief.locked_story_facts.clone() } else { preserved_facts },
            creative_changes: vec!["沿用现有选稿作为可编辑工作稿，尚未批准".into()],
            risk_notes: vec![],
            required_refs: vec![],
            estimated_sec,
            story_draft,
            promo_copy,
            ..Default::default()
        };
        persist_batch_locked(&proj_dir, &brief_rec, vec![cand], "imported_working_draft",None)
    })
}

/// 依据最新版（或指定版）Brief 发起单次请求，使用脱敏创作投影生成 3 份不同角度提案。
pub async fn generate_campaign_pitches(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    brief_rev: Option<u32>,
) -> AppResult<PitchPack> {
    generate_with_reader(app,workspace_root,slug,brief_rev,false).await
}

/// 由制片人单次启用独立读稿。只比较正文或文案，不能替用户选择批准。
pub async fn generate_with_reader(
    app:Option<&AppHandle>,workspace_root:&Path,slug:&str,brief_rev:Option<u32>,independent:bool,
)->AppResult<PitchPack>{
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?.unwrap_or_else(|| json!({}));
    let bible = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?.unwrap_or_else(|| json!({}));
    let ws = describe_workspace(&proj_dir, &meta, &bible, list_chapter_numbers(&proj_dir).len());
    if ws.metadata_conflict || ws.project_mode == "unknown_readonly" || ws.project_mode == "serial_novel" {
        return Err(AppError::invalid("当前项目轨道不支持活动比稿，请先核对项目模式"));
    }
    let brief_rec = match brief_rev {
        Some(r) => read_brief_revision(&proj_dir, r),
        None => read_latest_brief(&proj_dir),
    }
    .ok_or_else(|| AppError::not_found("尚未保存活动 Brief，请先填写并保存需求"))?;
    let _ = validate_brief(&brief_rec.brief)?;

    emit_progress(app, slug, "campaign_pitch", "正在按脱敏结构化 Brief 一次生成 3 套差异化提案...", 35);
    let b = &brief_rec.brief;
    let lang = if b.identity.content_language.is_empty() { "zh-CN" } else { &b.identity.content_language };
    let sys = format!(
        "你为这份委托创作三种不同的短作品方案（目标语种：{lang}）。\n\
请严格围绕给定 Brief 一次输出 3 份**共享全部硬事实与禁令、但在创作切入点上明显拉开差异**的候选提案，严禁把未授权品牌或竞品混入。\n\
若要求无对白，正文不得出现角色出声台词，但除非勾选无音效，仍允许自然环境声与器物声（如摇铃声、风声）；若要求无角色发声，避免笑声/鸣叫；若为 copy_only，重点输出可直接发布的宣发文案。\n\
严格输出单个 JSON Object：\n\
{{\"candidates\": [{{\"pitchId\": \"pitch-1\", \"angle\": \"切入点\", \"workingTitle\": \"标题\", \"recommended\": bool, \"preservedFacts\": [str], \"creativeChanges\": [str], \"riskNotes\": [str], \"requiredRefs\": [str], \"estimatedSec\": int, \"storyDraft\": str, \"promoCopy\": str}}]}}"
    );
    use crate::novel::adaptation_goal::AdaptationGoal;
    let goal = AdaptationGoal::for_project(b.adaptation_goal, &b.identity.story_type);
    let sys = if goal == Some(AdaptationGoal::Ad) && b.duration_budget.delivery_kind != "copy_only" {
        use crate::novel::adaptation_goal::{PRODUCT_REVIEW, PRODUCT_STORY};
        format!("{sys}\n{PRODUCT_STORY}\n{PRODUCT_REVIEW}")
    } else { sys };
    let sys = format!("{sys}\n先按需求选写法。三案尝试改变受众首先知道什么、谁在看或如何呈现，避免只替换人名和场地。资料与用户指定的表达优先。以下技巧可不用，选贴合的就好。\n{}",crate::novel::story_room::menu(goal));
    let sys=if independent {format!("{sys}\n不自荐，各案 recommended 为 false。")}else{sys};
    let sanitized = build_sanitized_creative_prompt(workspace_root, &brief_rec.brief);
    let user = serde_json::to_string_pretty(&sanitized).unwrap_or_default();
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "campaign_pitch", 55);
    let raw = client.call_json("reasoning", &format!("campaign_pitch_r{}", brief_rec.revision), &sys, &user, Some(5500)).await?;
    let mut candidates = parse_and_validate_pitches(&raw, &brief_rec.brief)?;
    let note=if independent {
        emit_progress(app, slug, "campaign_pitch", "正在匿名试读三案，保留全部候选…", 78);
        let pages:Vec<_>=candidates.iter().map(|c|match b.duration_budget.delivery_kind.as_str(){
            "copy_only"=>c.promo_copy.clone(),
            _=>format!("{}\n{}",c.story_draft,c.promo_copy)
        }).collect();
        let texts:Vec<_>=pages.iter().map(String::as_str).collect();
        for c in &mut candidates {c.recommended=false;}
        let result=crate::novel::story_room::choose(&client,"campaign_blind_read",&user,&texts,false).await;
        Some(match result {
            Ok(vote) if vote.tied=>"试读未分出优先次序，三案均保留。".into(),
            Ok(vote)=>match vote.pick {
                Some(i) if check_pitch_against_brief(&candidates[i],b).0.is_empty()=>{
                    candidates[i].recommended=true;
                    format!("建议读《{}》。{}",candidates[i].working_title,vote.reason)
                }
                Some(_)=>"试读偏好的候选仍有阻断项，不予推荐。".into(),
                None=>format!("三案均未获推荐。{}",vote.reason)
            },
            Err(_)=>"独立试读未完成，请核对请求记录。保留三案，未自动推荐。".into()
        })
    }else{None};
    let pack=with_project_lock(&proj_dir,||persist_batch_locked(&proj_dir,&brief_rec,candidates,"reasoning",note))?;
    emit_progress(app, slug, "idle", "3 份候选提案已就绪，请对照差异与风险后拍板！", 100);
    Ok(pack)
}

/// 批准前由作者修订某份提案正文或宣发文案（在写锁内先校验可见批次/修订号/摘要，绝不静默覆盖他人改动）。
#[allow(clippy::too_many_arguments)]
pub fn update_pitch_draft(
    workspace_root: &Path,
    slug: &str,
    brief_rev: u32,
    pitch_id: &str,
    story_draft: String,
    promo_copy: String,
    guard: &PitchMatchGuard,
) -> AppResult<PitchPack> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    with_project_lock(&proj_dir, || {
        let brief_rec = read_brief_revision(&proj_dir, brief_rev)
            .ok_or_else(|| AppError::not_found("找不到对应版本的 Brief"))?;
        let mut pack = read_pitch_pack(&proj_dir, brief_rev)
            .ok_or_else(|| AppError::not_found("找不到对应版本的提案包"))?;
        let idx = pack
            .candidates
            .iter()
            .position(|c| c.pitch_id == pitch_id)
            .ok_or_else(|| AppError::not_found("找不到指定的候选提案"))?;
        verify_pitch_match_strict(&pack, &pack.candidates[idx], guard)?;
        let item = &mut pack.candidates[idx];
        item.story_draft = story_draft;
        item.promo_copy = promo_copy;
        item.candidate_rev = item.candidate_rev.saturating_add(1);
        item.content_sha256 = pitch_content_sha256(item);
        let (hard, warn) = check_pitch_against_brief(item, &brief_rec.brief);
        item.check_findings = hard.into_iter().map(|h| format!("[阻断] {h}")).chain(warn).collect();
        if pack.independent_read.take().is_some() { for c in &mut pack.candidates {c.recommended=false;} }
        atomic_write_json(
            &proj_dir.join("state").join("pitches").join(format!("rev_{brief_rev:04}.json")),
            &serde_json::to_value(&pack).unwrap(),
        )?;
        Ok(pack)
    })
}
