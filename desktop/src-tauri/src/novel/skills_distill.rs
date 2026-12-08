//! 小说提炼创作 Skill 引擎 —— 交由 LLM 从用户已写小说章节中提炼可跨作品复用的创作 Skill。
//!
//! 关键边界：
//! 1. 仅读取用户选定的章节（默认取前 3 章或均匀采样至多 ~20,000 字）与故事圣经风格摘要；
//! 2. 强约束 LLM 抽离具体人名/地名/剧透情节，提炼为纯可复用的写法、对白节奏、钩子结构与镜头规范；
//! 3. 落盘至 `<workspace>/skills/user/<id>/SKILL.md`，标注 `source: distilled` 与 `source_project`，并可一键对当前项目启用。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::skills_store::{
    save_user_skill, set_project_enabled_skills, SaveSkillInput, SkillDetail,
};
use crate::novel::storage::{list_chapter_numbers, read_json_opt};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

const MAX_SAMPLE_CHARS: usize = 20_000;

/// 从小说提炼创作 Skill 的请求参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistillSkillRequest {
    pub slug: String,
    #[serde(default)]
    pub chapter_nums: Vec<u32>,
    #[serde(default)]
    pub skill_name: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub focus_mode: String, // "comprehensive" | "style_dialogue" | "pacing_hooks" | "cinematic"
    #[serde(default)]
    pub custom_note: String,
    #[serde(default)]
    pub auto_enable: bool,
}

fn focus_directive(mode: &str) -> (&'static str, Vec<String>) {
    match mode.trim() {
        "style_dialogue" => (
            "重点提炼：叙事视角与声线质感、句子长短律动、人物潜台词与对白节奏、描写克制方式与高频避坑项。",
            vec!["writing".into(), "rewrite".into()],
        ),
        "pacing_hooks" => (
            "重点提炼：开篇 300 字入戏机制、中段阻力与反转设计、爽点/情绪兑现节奏、章末断章钩子模板。",
            vec!["premise".into(), "writing".into(), "rewrite".into()],
        ),
        "cinematic" => (
            "重点提炼：画面构图与视觉质感偏好、动作因果表达、场景氛围调度、角色外观与道具的镜头语言特征。",
            vec!["storyboard".into(), "assets".into()],
        ),
        _ => (
            "全维度综合提炼：叙事文风声线、对白潜台词规则、章节节奏与反转钩子、画面动作表达习惯、以及该作者最鲜明的个人风格护城河。",
            vec!["premise".into(), "writing".into(), "rewrite".into()],
        ),
    }
}

fn collect_sampled_manuscript(proj_dir: &Path, requested: &[u32]) -> AppResult<(Vec<u32>, String)> {
    let available = list_chapter_numbers(proj_dir);
    if available.is_empty() {
        return Err(AppError::invalid("当前项目还没有小说正文，无法提炼创作 Skill"));
    }
    let chosen: Vec<u32> = if requested.is_empty() {
        available.iter().copied().take(4).collect()
    } else {
        requested.iter().copied().filter(|n| available.contains(n)).collect()
    };
    if chosen.is_empty() {
        return Err(AppError::invalid("所选章节不存在，请重新选择有效章节"));
    }
    let per_ch_budget = (MAX_SAMPLE_CHARS / chosen.len()).clamp(2500, 9000);
    let mut parts = Vec::new();
    for ch in &chosen {
        let p = proj_dir.join("chapters").join(format!("ch_{ch:03}.md"));
        if let Ok(txt) = fs::read_to_string(&p) {
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                let slice: String = trimmed.chars().take(per_ch_budget).collect();
                parts.push(format!("### 第 {ch} 章节选\n{slice}"));
            }
        }
    }
    if parts.is_empty() {
        return Err(AppError::invalid("所选章节正文为空，无法提炼 Skill"));
    }
    Ok((chosen, parts.join("\n\n")))
}

/// 调用 `reasoning` 模型，从指定作品章节中提炼可复用的 `SKILL.md` 创作规范。
pub async fn distill_skill_from_novel(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    req: &DistillSkillRequest,
) -> AppResult<SkillDetail> {
    let proj_dir = resolve_project_dir(workspace_root, &req.slug, true)?;
    let (used_chs, manuscript) = collect_sampled_manuscript(&proj_dir, &req.chapter_nums)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json"));
    let meta = read_json_opt(&proj_dir.join("project.json"));
    let series_title = bible
        .as_ref()
        .and_then(|b| b.get("series_title").and_then(Value::as_str))
        .or_else(|| meta.as_ref().and_then(|m| m.get("series_title").and_then(Value::as_str)))
        .unwrap_or(&req.slug)
        .to_string();
    let voice_guide = bible
        .as_ref()
        .and_then(|b| b.get("narrative_voice_guide").and_then(Value::as_str))
        .unwrap_or("");

    let (focus_hint, default_scopes) = focus_directive(&req.focus_mode);
    let scopes = if req.scopes.is_empty() { default_scopes } else { req.scopes.clone() };
    let extra_note = if req.custom_note.trim().is_empty() {
        String::new()
    } else {
        format!("\n用户额外提炼要求：{}", req.custom_note.trim())
    };

    emit_progress(
        app,
        &req.slug,
        "skills",
        &format!("正在分析《{series_title}》第 {:?} 章，提炼可复用创作 Skill...", used_chs),
        35,
    );

    let sys = format!(
        "你是顶级文学风格分析师与 AI 创作工作流架构师。请深度拆解用户提供的小说正文，提炼成一份**可直接注入给后续 AI 写作/编剧执行的《创作 Skill 规范（Markdown）》**。\n\
{focus_hint}{extra_note}\n\n\
【硬性铁律】：\n\
1. **彻底去剧情化（可跨书复用）**：严禁照搬原书的具体角色姓名、专有地名、法宝名或剧透情节！把所有亮点抽象成通用的“技法规则 + 正/反例写法模式”；\n\
2. **高度可执行**：拒绝空洞褒奖（如“文笔生动、节奏紧凑”），每条规则必须写清“怎么写、何时触发、严禁什么”，控制在 600～1400 字 Markdown，结构清晰（可用 `## 1. ...` 分节与编号要点）；\n\
3. 严格输出单个 JSON Object：\n\
{{\"name\": \"简短精炼的 Skill 名称（<=18字）\", \"description\": \"一句话说明该 Skill 的适用场景与核心效果（<=60字）\", \"rules_markdown\": \"完整的 Markdown 规则正文\"}}"
    );
    let user = format!(
        "【参考原书】：《{series_title}》\n【既有叙事声线备注】：{}\n\n【待提炼原文章节】：\n{manuscript}",
        if voice_guide.is_empty() { "（无）" } else { voice_guide }
    );

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let raw = client.call_json("reasoning", "distill_skill", &sys, &user, Some(3600)).await?;

    let final_name = if !req.skill_name.trim().is_empty() {
        req.skill_name.trim().to_string()
    } else {
        raw.get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{series_title} · 创作技法"))
    };
    let description = raw
        .get("description")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("从用户已写小说提炼出的可复用个人创作风格与节奏规范")
        .to_string();
    let rules_md = raw
        .get("rules_markdown")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::llm("模型未返回有效的 Skill 规则正文，请重试"))?
        .to_string();

    let saved = save_user_skill(
        workspace_root,
        &SaveSkillInput {
            id: None,
            name: final_name,
            category: None,
            description,
            scopes,
            body: rules_md,
            source: Some("distilled".into()),
            source_project: Some(series_title.clone()),
        },
        Some(&req.slug),
    )?;

    if req.auto_enable {
        let mut enabled: Vec<String> = crate::novel::skills_store::list_skills(workspace_root, Some(&req.slug))?
            .into_iter()
            .filter(|s| s.enabled_for_project)
            .map(|s| s.id)
            .collect();
        if !enabled.contains(&saved.summary.id) {
            enabled.push(saved.summary.id.clone());
            let _ = set_project_enabled_skills(workspace_root, &req.slug, &enabled);
        }
    }
    emit_progress(app, &req.slug, "idle", &format!("已从《{series_title}》成功提炼 Skill！"), 100);
    crate::novel::skills_store::read_skill_detail(workspace_root, &saved.summary.id, Some(&req.slug))
}
