//! 单章后置精修工坊 —— 一键深度去 AI 味（含改前/改后量化对比与快照备份）+ 平台投稿错别字与敏感词体检。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::novel::auditor::{normalize_cn_quotes, scan_readability_for_lang, strip_chapter_heading};
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::languages::is_chinese_content;
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::load_creation_profile;
use crate::novel::rewriter::backup_chapter_snapshot;
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{atomic_write_json, atomic_write_text, read_json_opt, rebuild_manuscripts};
use crate::novel::sync_guard::record_chapter_edit_and_detect_role_diff;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 单章一键去 AI 味精修回执（含改前/改后 AI 味指数与快照文件名）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeAiPolishResult {
    pub detail: ProjectDetail,
    pub before_score: f64,
    pub after_score: f64,
    pub before_hints: Vec<String>,
    pub after_hints: Vec<String>,
    pub backup_file: Option<String>,
    pub kept_original: bool,
    pub summary: String,
}

/// 错别字/标点校对条目（支持前端一键替换到正文）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofreadTypo {
    pub original: String,
    pub suggested: String,
    pub reason: String,
    pub excerpt: String,
}

/// 平台敏感/违禁/体例风险条目（启发式自检）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofreadSensitive {
    pub snippet: String,
    pub category: String,
    pub risk_level: String,
    pub suggestion: String,
}

/// 投稿前错别字与过审体检报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofreadReport {
    pub chapter_num: u32,
    pub platform: String,
    pub char_count: usize,
    pub typos: Vec<ProofreadTypo>,
    pub sensitive_flags: Vec<ProofreadSensitive>,
    pub disclaimer: String,
}

/// 对指定章节执行一键去 AI 味（`gentle` 轻度保原貌 / `deep` 深度人味改写），自动备份快照。
pub async fn de_ai_polish_chapter(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    mode: &str,
) -> AppResult<DeAiPolishResult> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    let orig_txt = fs::read_to_string(&ch_path)
        .map_err(|_| AppError::not_found(format!("找不到第 {chapter_num} 章正文")))?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let is_zh = is_chinese_content(&profile.content_language);
    let before_scan = scan_readability_for_lang(&orig_txt, &bible, chapter_num == 1, &profile.content_language);
    let is_deep = mode.eq_ignore_ascii_case("deep");

    emit_progress(
        app,
        slug,
        "running",
        &format!("正在备份第 {chapter_num} 章并执行{}去 AI 味精修...", if is_deep { "深度" } else { "轻度" }),
        25,
    );
    let backup_file = backup_chapter_snapshot(&proj_dir, chapter_num)?;
    let skills_block = build_active_skills_prompt_block(workspace_root, &proj_dir, &["rewrite"], &["AI", "去味"]);
    let mode_rule = if is_deep {
        "【深度去 AI 味模式】：\n\
1. 打破均匀段落与等长句分布：让 1–2 句短段（25%–40%）与中长段自然交错，严禁大部分段落都齐刷刷停在 3–5 句；\n\
2. 彻底清零引号外叙述的 AI 套话（不是A而是B、是A不是B、声音不大却、眼中闪过、嘴角微勾、不由得、这意味着、章末预告/命运齿轮等），叙述破折号「——」全章 ≤1 处；\n\
3. 注入真人有限视角与 1–2 处克制的错位反应或留白，把“解释情绪”改成可感动作与物件；\n\
4. **严防电报体**：绝不把全文砍成无连接词的 5 字碎句，保留自然口语连接与原稿 85%–110% 字数，总删改比例控制在 30% 以内。"
    } else {
        "【轻度保原貌模式】：\n\
1. 严格保留原段落顺序与原声线，仅针对下方诊断清单定位的高危句做最小局部改写；\n\
2. 清零引号外叙述的 AI 套话、重复微动作与章末预告腔，不动正常句子与角色台词；\n\
3. 严禁砍成碎句电报体，总删改比例控制在 15% 以内。"
    };
    let sys = format!(
        "你是顶流中文网文去 AI 味润色主编（目标语种：{}）。{skills_block}\n\
{mode_rule}\n\
【不可违背底线】：绝不改动任何核心剧情事件、人名、时间线、伏笔、爽点与章末钩子；中文统一弯引号“”；只输出润色后的完整纯正文，不加章节标题、不加任何解释或备注。",
        profile.content_language
    );
    let user = format!(
        "【当前机检 AI 味指数】：{:.1} / 10.0（句长标准差 {:.1} 字，3-5句均匀段占比 {:.0}%）\n\
【优先处理诊断清单】：\n{}\n\n\
【待去味原文（第 {chapter_num} 章）】：\n{orig_txt}",
        before_scan.ai_flavor_score,
        before_scan.sentence_len_std,
        before_scan.para_uniformity_ratio * 100.0,
        if before_scan.ai_risk_hints.is_empty() {
            "（表层套话较少，请重点打磨段落节奏波动与深层活人质感，切勿过度删改）".to_string()
        } else {
            before_scan.ai_risk_hints.iter().enumerate().map(|(i, h)| format!("{}. {h}", i + 1)).collect::<Vec<_>>().join("\n")
        }
    );

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let raw = client
        .call_text("prose", &format!("de_ai_ch{chapter_num:02}"), &sys, &user, Some(6800))
        .await?;
    let stripped = strip_chapter_heading(&raw);
    let cand = if is_zh { normalize_cn_quotes(&stripped) } else { stripped };
    let after_scan = scan_readability_for_lang(&cand, &bible, chapter_num == 1, &profile.content_language);
    let min_keep = ((before_scan.char_count as f64) * 0.72) as usize;
    if cand.trim().is_empty() || after_scan.char_count < min_keep.min(500) {
        let detail = get_project_detail(workspace_root, slug)?;
        emit_progress(app, slug, "idle", "模型返回过短，已自动保留原稿", 100);
        return Ok(DeAiPolishResult {
            detail,
            before_score: before_scan.ai_flavor_score,
            after_score: before_scan.ai_flavor_score,
            before_hints: before_scan.ai_risk_hints,
            after_hints: vec!["模型返回字数异常缩短，已触发保护锁保留原稿".into()],
            backup_file,
            kept_original: true,
            summary: "触发防截断保护，已保留原稿，请重试".into(),
        });
    }

    atomic_write_text(&ch_path, &format!("{cand}\n"))?;
    let eval_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}_eval.json"));
    let mut eval = read_json_opt(&eval_path).unwrap_or_else(|| json!({"chapter_num": chapter_num}));
    if let Some(obj) = eval.as_object_mut() {
        obj.insert("readability".into(), serde_json::to_value(&after_scan).unwrap_or_else(|_| json!({})));
    }
    atomic_write_json(&eval_path, &eval)?;
    record_chapter_edit_and_detect_role_diff(&proj_dir, &[chapter_num], &orig_txt);
    rebuild_manuscripts(&proj_dir)?;
    let detail = get_project_detail(workspace_root, slug)?;
    let summary = format!(
        "AI 味指数 {:.1} → {:.1}（旧版已自动备份，可随时一键回滚）",
        before_scan.ai_flavor_score, after_scan.ai_flavor_score
    );
    emit_progress(app, slug, "idle", &format!("第 {chapter_num} 章去 AI 味完成：{summary}"), 100);
    Ok(DeAiPolishResult {
        detail,
        before_score: before_scan.ai_flavor_score,
        after_score: after_scan.ai_flavor_score,
        before_hints: before_scan.ai_risk_hints,
        after_hints: after_scan.ai_risk_hints,
        backup_file,
        kept_original: false,
        summary,
    })
}

/// 面向网文平台的错别字与敏感/体例风险启发式体检（仅输出报告，不擅自改稿）。
pub async fn proofread_chapter_for_platform(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    platform: &str,
) -> AppResult<ProofreadReport> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    let text = fs::read_to_string(&ch_path)
        .map_err(|_| AppError::not_found(format!("找不到第 {chapter_num} 章正文")))?;
    let plat_label = match platform {
        "tomato" => "番茄小说（严查正文夹带非剧情/导流/低俗与不规范标点）",
        "qidian" => "起点中文网（严查涉政/血腥细节/真实商标与错别字）",
        "zhihu" => "知乎盐选（严查真实人名品牌侵权/导流与敏感社会事件影射）",
        _ => "通用中文网文平台",
    };
    emit_progress(app, slug, "running", &format!("正在对第 {chapter_num} 章执行错别字与投稿合规体检..."), 35);

    let mut typos = Vec::new();
    for (bad, good, why) in [
        ("...", "……", "英文三点省略号建议统一为中文六点省略号"),
        ("。。。", "……", "连续句号建议规范为中文六点省略号"),
    ] {
        if text.contains(bad) {
            typos.push(ProofreadTypo {
                original: bad.into(),
                suggested: good.into(),
                reason: why.into(),
                excerpt: format!("文中出现不规范标点「{bad}」"),
            });
        }
    }

    let sys = format!(
        "你是中文网文投稿审校编辑（目标平台：{plat_label}）。请对正文执行两项严格检查并输出纯 JSON：\n\
1. `typos`：按上下文语义找出确凿错别字（的/地/得、在/再、做/作、需/须、即/既、形近字、多字漏字重字、成语误写）；每条 `original` 必须是原文中精确存在的 2～12 字短语，`suggested` 是替换后的等长短语，绝不凭空编造！\n\
2. `sensitiveFlags`：按公开平台审核常识排查疑似踩雷（涉政、色情擦边、暴恐违法细节、现实真实品牌商标/药名广告嫌疑、正文内求过审/加群导流等）；不误伤正常虚构修真/悬疑设定。\n\
返回严格 JSON：{{\"typos\":[{{\"original\":\"\",\"suggested\":\"\",\"reason\":\"\",\"excerpt\":\"\"}}],\"sensitiveFlags\":[{{\"snippet\":\"\",\"category\":\"\",\"riskLevel\":\"high|medium|low\",\"suggestion\":\"\"}}]}}。若无问题对应数组留空。"
    );
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let val = client
        .call_json("reasoning", &format!("proofread_ch{chapter_num:02}"), &sys, &text, Some(2600))
        .await?;

    if let Some(arr) = val.get("typos").and_then(Value::as_array) {
        for item in arr.iter().take(20) {
            let orig = item.get("original").and_then(Value::as_str).unwrap_or("").trim();
            let sugg = item.get("suggested").and_then(Value::as_str).unwrap_or("").trim();
            if !orig.is_empty() && !sugg.is_empty() && orig != sugg && text.contains(orig) {
                typos.push(ProofreadTypo {
                    original: orig.into(),
                    suggested: sugg.into(),
                    reason: item.get("reason").and_then(Value::as_str).unwrap_or("语义错别字").into(),
                    excerpt: item.get("excerpt").and_then(Value::as_str).unwrap_or(orig).into(),
                });
            }
        }
    }
    let mut sensitive_flags = Vec::new();
    if let Some(arr) = val.get("sensitiveFlags").and_then(Value::as_array) {
        for item in arr.iter().take(15) {
            let snippet = item.get("snippet").and_then(Value::as_str).unwrap_or("").trim();
            if !snippet.is_empty() {
                sensitive_flags.push(ProofreadSensitive {
                    snippet: snippet.into(),
                    category: item.get("category").and_then(Value::as_str).unwrap_or("合规风险").into(),
                    risk_level: item.get("riskLevel").and_then(Value::as_str).unwrap_or("medium").into(),
                    suggestion: item.get("suggestion").and_then(Value::as_str).unwrap_or("建议改为虚构表述").into(),
                });
            }
        }
    }

    let char_count = text.chars().filter(|c| !c.is_whitespace()).count();
    emit_progress(app, slug, "idle", &format!("第 {chapter_num} 章投稿体检完成"), 100);
    Ok(ProofreadReport {
        chapter_num,
        platform: platform.into(),
        char_count,
        typos,
        sensitive_flags,
        disclaimer: "本检出基于公开网文审校常识与启发式规则，各平台内部词库动态变化，最终以平台实际审核结果为准。".into(),
    })
}
