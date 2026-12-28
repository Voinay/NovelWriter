//! 创作者 Skills 仓库、本地导入器、项目启用开关与按需 Prompt 注入引擎。
//!
//! 关键不变量：
//! 1. 项目级启用表存放在 `projects/<slug>/skills_config.json`，新书默认启用表存放在 `skills/user/_defaults.json`；
//! 2. **零开销铁律**：若当前项目未启用任何匹配当前环节作用域的 Skill，`build_active_skills_prompt_block` 必须返回空串（0 token 注入）；
//! 3. 内置通用 Skill 为只读模板，支持按项目开关，禁止删除。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub use crate::novel::skills_parser::{SaveSkillInput, SkillDetail, SkillSummary};
use crate::novel::llm_log::emit_runtime_log;
use crate::novel::skills_parser::{
    collect_all_skills, compose_skill_markdown, parse_loaded_skill, sanitize_skill_id,
    user_skills_dir, LoadedSkill,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

const MAX_INJECT_CHARS: usize = 8400;
const MAX_REF_FILE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectSkillsConfig {
    #[serde(default)]
    enabled_skill_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefaultSkillsConfig {
    #[serde(default)]
    default_enabled_skill_ids: Vec<String>,
}

fn load_default_enabled_ids(workspace_root: &Path) -> Vec<String> {
    let path = user_skills_dir(workspace_root).join("_defaults.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<DefaultSkillsConfig>(&s).ok())
        .map(|c| c.default_enabled_skill_ids)
        .unwrap_or_default()
}

pub(crate) fn load_project_enabled_ids(workspace_root: &Path, proj_dir: Option<&Path>) -> Vec<String> {
    if let Some(pd) = proj_dir {
        let cfg_path = pd.join("skills_config.json");
        if cfg_path.is_file() {
            return fs::read_to_string(&cfg_path)
                .ok()
                .and_then(|s| serde_json::from_str::<ProjectSkillsConfig>(&s).ok())
                .map(|c| c.enabled_skill_ids)
                .unwrap_or_default();
        }
    }
    load_default_enabled_ids(workspace_root)
}

fn to_summary(sk: &LoadedSkill, proj_set: &HashSet<String>, def_set: &HashSet<String>) -> SkillSummary {
    SkillSummary {
        id: sk.id.clone(),
        name: sk.name.clone(),
        category: sk.category.clone(),
        description: sk.description.clone(),
        scopes: sk.scopes.clone(),
        source: sk.source.clone(),
        source_project: sk.source_project.clone(),
        builtin: sk.builtin,
        enabled_for_project: proj_set.contains(&sk.id),
        enabled_by_default: def_set.contains(&sk.id),
        reference_count: sk.references.len(),
        char_count: sk.body.chars().count(),
    }
}

/// 列出全部内置 + 用户 Skills，并标记当前项目与新书默认启用状态。
pub fn list_skills(workspace_root: &Path, slug: Option<&str>) -> AppResult<Vec<SkillSummary>> {
    let proj_dir = match slug.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => resolve_project_dir(workspace_root, s, true).ok(),
        None => None,
    };
    let def_set: HashSet<String> = load_default_enabled_ids(workspace_root).into_iter().collect();
    let proj_set: HashSet<String> = load_project_enabled_ids(workspace_root, proj_dir.as_deref()).into_iter().collect();
    Ok(collect_all_skills(workspace_root).iter().map(|sk| to_summary(sk, &proj_set, &def_set)).collect())
}

/// 读取指定 Skill 的完整正文与附属参考清单。
pub fn read_skill_detail(workspace_root: &Path, skill_id: &str, slug: Option<&str>) -> AppResult<SkillDetail> {
    let proj_dir = match slug.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => resolve_project_dir(workspace_root, s, true).ok(),
        None => None,
    };
    let def_set: HashSet<String> = load_default_enabled_ids(workspace_root).into_iter().collect();
    let proj_set: HashSet<String> = load_project_enabled_ids(workspace_root, proj_dir.as_deref()).into_iter().collect();
    let sk = collect_all_skills(workspace_root)
        .into_iter()
        .find(|s| s.id == skill_id)
        .ok_or_else(|| AppError::not_found(format!("找不到 Skill: {skill_id}")))?;
    Ok(SkillDetail {
        summary: to_summary(&sk, &proj_set, &def_set),
        body: sk.body,
        raw_markdown: sk.raw_markdown,
        references: sk.references,
    })
}

/// 创建或更新用户/提炼 Skill（落盘至 `skills/user/<id>/SKILL.md`）。
pub fn save_user_skill(workspace_root: &Path, input: &SaveSkillInput, slug: Option<&str>) -> AppResult<SkillDetail> {
    if input.name.trim().is_empty() || input.body.trim().is_empty() {
        return Err(AppError::invalid("Skill 名称与规范正文不能为空"));
    }
    let raw_id = input.id.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&input.name);
    let id = sanitize_skill_id(raw_id);
    if collect_all_skills(workspace_root).iter().any(|s| s.id == id && s.builtin) {
        return Err(AppError::invalid("内置通用 Skill 为只读模板，请改名另存为个人 Skill"));
    }
    let source = input.source.as_deref().filter(|s| matches!(*s, "imported" | "distilled")).unwrap_or("imported");
    let source_project = input.source_project.as_deref().unwrap_or("");
    let cat = input.category.as_deref().unwrap_or("");
    let md = compose_skill_markdown(&id, &input.name, cat, &input.description, &input.scopes, source, source_project, &input.body);
    let target_dir = user_skills_dir(workspace_root).join(&id);
    fs::create_dir_all(&target_dir).map_err(|e| AppError::io(e.to_string()))?;
    fs::write(target_dir.join("SKILL.md"), md).map_err(|e| AppError::io(e.to_string()))?;
    read_skill_detail(workspace_root, &id, slug)
}

/// 导入单个 Markdown 文本为个人 Skill（供文件选择上传使用）。
pub fn import_skill_markdown(workspace_root: &Path, file_name: &str, content: &str, slug: Option<&str>) -> AppResult<SkillDetail> {
    if content.trim().is_empty() {
        return Err(AppError::invalid("导入的 Markdown 文件内容为空"));
    }
    let stem = Path::new(file_name).file_stem().and_then(|s| s.to_str()).unwrap_or("imported-skill");
    let parsed = parse_loaded_skill(stem, content, false, None);
    let mut id = parsed.id.clone();
    if collect_all_skills(workspace_root).iter().any(|s| s.id == id && s.builtin) {
        id = format!("{id}-custom");
    }
    let md = compose_skill_markdown(&id, &parsed.name, &parsed.category, &parsed.description, &parsed.scopes, "imported", "", &parsed.body);
    let target_dir = user_skills_dir(workspace_root).join(&id);
    fs::create_dir_all(&target_dir).map_err(|e| AppError::io(e.to_string()))?;
    fs::write(target_dir.join("SKILL.md"), md).map_err(|e| AppError::io(e.to_string()))?;
    read_skill_detail(workspace_root, &id, slug)
}

/// 从本地文件或完整 Skill 目录（含 `SKILL.md` 与 `references/*.md`）导入为个人 Skill。
pub fn import_skill_from_path(workspace_root: &Path, raw_path: &str, slug: Option<&str>) -> AppResult<SkillDetail> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid("请填写要导入的 Skill 文件或文件夹路径"));
    }
    let cand = PathBuf::from(trimmed);
    let resolved = if cand.is_absolute() { cand } else { workspace_root.join(cand) };
    let canonical = fs::canonicalize(&resolved).map_err(|_| AppError::not_found(format!("找不到路径: {trimmed}")))?;
    if canonical.is_file() {
        let content = fs::read_to_string(&canonical).map_err(|e| AppError::io(e.to_string()))?;
        let fname = canonical.file_name().and_then(|s| s.to_str()).unwrap_or("SKILL.md");
        return import_skill_markdown(workspace_root, fname, &content, slug);
    }
    let skill_md = canonical.join("SKILL.md");
    if !skill_md.is_file() {
        return Err(AppError::invalid("该目录中未找到 SKILL.md 文件"));
    }
    let raw = fs::read_to_string(&skill_md).map_err(|e| AppError::io(e.to_string()))?;
    let folder_name = canonical.file_name().and_then(|s| s.to_str()).unwrap_or("imported-skill");
    let parsed = parse_loaded_skill(folder_name, &raw, false, Some(canonical.clone()));
    let mut id = parsed.id.clone();
    if collect_all_skills(workspace_root).iter().any(|s| s.id == id && s.builtin) {
        id = format!("{id}-custom");
    }
    let target_dir = user_skills_dir(workspace_root).join(&id);
    fs::create_dir_all(&target_dir).map_err(|e| AppError::io(e.to_string()))?;
    let md = compose_skill_markdown(&id, &parsed.name, &parsed.category, &parsed.description, &parsed.scopes, "imported", "", &parsed.body);
    fs::write(target_dir.join("SKILL.md"), md).map_err(|e| AppError::io(e.to_string()))?;
    let src_refs = canonical.join("references");
    if src_refs.is_dir() {
        let dst_refs = target_dir.join("references");
        fs::create_dir_all(&dst_refs).map_err(|e| AppError::io(e.to_string()))?;
        for ent in fs::read_dir(&src_refs).into_iter().flatten().flatten() {
            let p = ent.path();
            let ok_md = p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md"));
            let ok_sz = fs::metadata(&p).map(|m| m.len() <= MAX_REF_FILE_BYTES).unwrap_or(false);
            if ok_md && ok_sz {
                if let Some(fnm) = p.file_name() {
                    let _ = fs::copy(&p, dst_refs.join(fnm));
                }
            }
        }
    }
    read_skill_detail(workspace_root, &id, slug)
}

/// 删除个人导入或小说提炼的 Skill（禁止删除内置通用 Skill）。
pub fn delete_user_skill(workspace_root: &Path, skill_id: &str) -> AppResult<bool> {
    let safe_id = sanitize_skill_id(skill_id);
    if collect_all_skills(workspace_root).iter().any(|s| s.id == safe_id && s.builtin) {
        return Err(AppError::invalid("内置通用 Skill 不可删除，可在开关中关闭"));
    }
    let dir = user_skills_dir(workspace_root).join(&safe_id);
    if !dir.is_dir() {
        return Err(AppError::not_found("找不到要删除的个人 Skill"));
    }
    fs::remove_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
    Ok(true)
}

/// 保存指定项目的已启用 Skill ID 列表（支持新书尚未落盘前预先保存）。
pub fn set_project_enabled_skills(workspace_root: &Path, slug: &str, skill_ids: &[String]) -> AppResult<Vec<SkillSummary>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, false)?;
    fs::create_dir_all(&proj_dir).map_err(|e| AppError::io(e.to_string()))?;
    let cfg = ProjectSkillsConfig { enabled_skill_ids: skill_ids.to_vec() };
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| AppError::io(e.to_string()))?;
    fs::write(proj_dir.join("skills_config.json"), text).map_err(|e| AppError::io(e.to_string()))?;
    list_skills(workspace_root, Some(slug))
}

/// 保存新书默认启用的 Skill ID 列表。
pub fn set_default_enabled_skills(workspace_root: &Path, skill_ids: &[String], slug: Option<&str>) -> AppResult<Vec<SkillSummary>> {
    let udir = user_skills_dir(workspace_root);
    fs::create_dir_all(&udir).map_err(|e| AppError::io(e.to_string()))?;
    let cfg = DefaultSkillsConfig { default_enabled_skill_ids: skill_ids.to_vec() };
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| AppError::io(e.to_string()))?;
    fs::write(udir.join("_defaults.json"), text).map_err(|e| AppError::io(e.to_string()))?;
    list_skills(workspace_root, slug)
}

/// 按项目与当前环节作用域构造强制参考的 Skills 提示词块；若未启用匹配 Skill 则返回空串（零开销）。
pub fn build_active_skills_prompt_block(
    workspace_root: &Path,
    proj_dir: &Path,
    scopes: &[&str],
    hint_keywords: &[&str],
) -> String {
    skill_block(workspace_root, proj_dir, scopes, hint_keywords, false)
}

/// 场记只做资产清点。保留用户自定义资产规范，不加载内置声线设计及摄影编排。
pub(crate) fn archivist_skills(root: &Path, project: &Path) -> String {
    skill_block(root, project, &["assets"], &[], true)
}

fn skill_block(workspace_root: &Path, proj_dir: &Path, scopes: &[&str], hint_keywords: &[&str], ledger: bool) -> String {
    let enabled: HashSet<String> = load_project_enabled_ids(workspace_root, Some(proj_dir)).into_iter().collect();
    if enabled.is_empty() {
        return String::new();
    }
    let matched: Vec<LoadedSkill> = collect_all_skills(workspace_root)
        .into_iter()
        .filter(|sk| !ledger || !sk.builtin || !matches!(sk.id.as_str(),
            "voice-design-acoustic-7d" | "cinematic-blocking" | "fight-scene-director"
            | "visual-storytelling-beats" | "us-high-concept-hero-shot"))
        .filter(|sk| enabled.contains(&sk.id) && sk.scopes.iter().any(|s| s == "all" || scopes.contains(&s.as_str())))
        .collect();
    if matched.is_empty() {
        return String::new();
    }
    let per_skill_budget = (MAX_INJECT_CHARS / matched.len()).clamp(1200, 3600);
    let matched_names: Vec<String> = matched.iter().map(|s| s.name.clone()).collect();
    let mut chunks = Vec::new();
    for sk in matched {
        let mut section = format!("### Skill：{}\n{}", sk.name, sk.body.chars().take(per_skill_budget).collect::<String>());
        if let Some(ref dp) = sk.dir_path {
            if !sk.references.is_empty() && !hint_keywords.is_empty() {
                for rname in &sk.references {
                    let low = rname.to_ascii_lowercase();
                    if hint_keywords.iter().any(|kw| !kw.is_empty() && low.contains(&kw.to_ascii_lowercase())) {
                        if let Ok(rtxt) = fs::read_to_string(dp.join("references").join(rname)) {
                            let excerpt: String = rtxt.chars().take(1600).collect();
                            section.push_str(&format!("\n[附带参考 {rname} 节选]\n{excerpt}"));
                            break;
                        }
                    }
                }
            }
        }
        chunks.push(section);
    }
    let combined: String = chunks.join("\n\n").chars().take(MAX_INJECT_CHARS).collect();
    let log_dir = proj_dir.join("logs");
    emit_runtime_log(
        None,
        Some(&log_dir),
        "",
        "skills",
        "info",
        &format!(
            "✨ 已注入 {} 个创作 Skills [{}]：{}（共 {} 字）",
            matched_names.len(),
            scopes.join("/"),
            matched_names.join("、"),
            combined.chars().count()
        ),
    );
    format!("\n\n【用户已启用的创作 Skills（必须严格参考并执行以下规范）】：\n{combined}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skills_zero_injection_when_disabled_and_scoped_when_enabled() {
        let tmp = std::env::temp_dir().join(format!("nw_skills_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let proj = tmp.join("projects").join("demo_sk");
        fs::create_dir_all(&proj).unwrap();

        assert!(build_active_skills_prompt_block(&tmp, &proj, &["writing"], &[]).is_empty());

        let all_builtin = list_skills(&tmp, Some("demo_sk")).unwrap();
        assert_eq!(all_builtin.len(), 30);
        for cat in ["structure", "plot", "craft"] {
            assert_eq!(all_builtin.iter().filter(|s| s.category == cat).count(), 5, "category {cat} should have 5 built-ins");
        }
        assert_eq!(all_builtin.iter().filter(|s| s.category == "polish").count(), 3);
        assert_eq!(all_builtin.iter().filter(|s| s.category == "cinema").count(), 6);
        assert_eq!(all_builtin.iter().filter(|s| s.category == "commercial").count(), 6);

        set_project_enabled_skills(&tmp, "demo_sk", &["dialogue-subtext".into()]).unwrap();
        let w_block = build_active_skills_prompt_block(&tmp, &proj, &["writing"], &[]);
        assert!(w_block.contains("潜台词与活人对白精修"));
        assert!(build_active_skills_prompt_block(&tmp, &proj, &["storyboard"], &[]).is_empty());
        assert!(delete_user_skill(&tmp, "dialogue-subtext").is_err());

        set_project_enabled_skills(&tmp, "demo_sk", &["voice-design-acoustic-7d".into()]).unwrap();
        assert!(!build_active_skills_prompt_block(&tmp, &proj, &["assets"], &[]).is_empty());
        assert!(archivist_skills(&tmp, &proj).is_empty());

        let imp = import_skill_markdown(
            &tmp,
            "my-style.md",
            "---\nname: 极简冷峻文风\nscopes: [writing]\n---\n短句为主，禁形容词堆砌。",
            Some("demo_sk"),
        )
        .unwrap();
        assert_eq!(imp.summary.source, "imported");
        assert!(delete_user_skill(&tmp, &imp.summary.id).unwrap());
        let _ = fs::remove_dir_all(&tmp);
    }
}
