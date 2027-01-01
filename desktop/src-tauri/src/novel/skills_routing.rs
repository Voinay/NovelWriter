//! 角色化 Skills 路由与注入审计清单。
//!
//! 职责边界（不修改用户磁盘上的任意 Skill 原文件）：
//! - `Writer`：仅接收改编、对白、潜台词、节奏、观众预期类技能，剥离声线 7D、摄影机位、打戏调度与模型方言技能；
//! - `Director`：接收摄影调度、动作分镜与视听叙事技能，剥离纯网文写作与声线 7D 技能；
//! - `VoiceCasting`：接收 `voice-design-acoustic-7d` 与声音/资产类技能；
//! - `Translator`（Pass-2B 方言转写）：仅接收匹配目标视频模型方言关键词的转写技能；
//! - 所有环节统一记录 `SkillInjectionManifest`（注入清单、跳过原因、字数与是否截断）。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::novel::llm_log::emit_runtime_log;
use crate::novel::skills_parser::{collect_all_skills, LoadedSkill};
use crate::novel::skills_store::load_project_enabled_ids;

const MAX_ROLE_INJECT_CHARS: usize = 8400;

/// 编译器各工序角色枚举（用于隔离不同 Agent 的 Skills 注入面）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillRole {
    Writer,
    Director,
    VoiceCasting,
    Translator,
}

impl SkillRole {
    /// 返回用于日志与审计清单的角色标签。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Writer => "writer",
            Self::Director => "director",
            Self::VoiceCasting => "voice_casting",
            Self::Translator => "translator",
        }
    }
}

/// 单条未注入或被角色过滤的 Skill 审计记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillSkipEntry {
    pub id: String,
    pub reason: String,
}

/// 角色级 Skills 注入审计清单（随编译产物落盘，便于离线复验与排障）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillInjectionManifest {
    pub role: String,
    pub injected_ids: Vec<String>,
    pub truncated_ids: Vec<String>,
    pub skipped: Vec<SkillSkipEntry>,
    pub total_chars: usize,
    pub truncated: bool,
}

const VOICE_ONLY_IDS: &[&str] = &["voice-design-acoustic-7d"];
const CAMERA_DIRECTOR_IDS: &[&str] = &[
    "cinematic-blocking",
    "fight-scene-director",
    "visual-storytelling-beats",
    "us-high-concept-hero-shot",
];
const MODEL_SYNTAX_TOKENS: &[&str] = &["minimax", "h3", "seedance", "happywan", "wan2", "kling", "vidu"];

fn is_model_syntax_skill(sk: &LoadedSkill) -> bool {
    let low = format!("{} {}", sk.id, sk.name).to_ascii_lowercase();
    MODEL_SYNTAX_TOKENS.iter().any(|tok| low.contains(tok))
}

fn has_any_scope(sk: &LoadedSkill, scopes: &[&str]) -> bool {
    sk.scopes.iter().any(|s| s == "all" || scopes.contains(&s.as_str()))
}

/// 供独立委托复用角色过滤规则，无须修改项目或全局技能选择。
pub(crate) fn evaluate_skill_for_role(
    sk: &LoadedSkill,
    role: SkillRole,
    hint_keywords: &[&str],
) -> Result<(), &'static str> {
    let id = sk.id.as_str();
    match role {
        SkillRole::Writer => {
            if VOICE_ONLY_IDS.contains(&id) {
                return Err("excluded_voice_skill_for_writer");
            }
            if CAMERA_DIRECTOR_IDS.contains(&id) || sk.category == "cinema" {
                return Err("excluded_camera_skill_for_writer");
            }
            if is_model_syntax_skill(sk) {
                return Err("excluded_model_syntax_for_writer");
            }
            if has_any_scope(sk, &["writing", "screenplay", "adaptation", "dialogue", "polish"]) {
                Ok(())
            } else {
                Err("scope_mismatch_writer")
            }
        }
        SkillRole::Director => {
            if VOICE_ONLY_IDS.contains(&id) {
                return Err("excluded_voice_skill_for_director");
            }
            if is_model_syntax_skill(sk) {
                return Err("excluded_model_syntax_for_director");
            }
            if CAMERA_DIRECTOR_IDS.contains(&id)
                || has_any_scope(sk, &["storyboard", "directing", "cinema"])
            {
                Ok(())
            } else {
                Err("scope_mismatch_director")
            }
        }
        SkillRole::VoiceCasting => {
            if CAMERA_DIRECTOR_IDS.contains(&id) {
                return Err("excluded_camera_skill_for_voice");
            }
            if VOICE_ONLY_IDS.contains(&id) || has_any_scope(sk, &["assets", "voice", "audio"]) {
                Ok(())
            } else {
                Err("scope_mismatch_voice")
            }
        }
        SkillRole::Translator => {
            if VOICE_ONLY_IDS.contains(&id) || CAMERA_DIRECTOR_IDS.contains(&id) {
                return Err("excluded_non_dialect_skill_for_translator");
            }
            let low = format!("{} {} {}", sk.id, sk.name, sk.description).to_ascii_lowercase();
            let kw_hit = !hint_keywords.is_empty()
                && hint_keywords
                    .iter()
                    .filter(|kw| !kw.is_empty() && **kw != "storyboard")
                    .any(|kw| low.contains(&kw.to_ascii_lowercase()));
            if kw_hit || (!sk.builtin && has_any_scope(sk, &["translator", "dialect"])) {
                Ok(())
            } else {
                Err("scope_mismatch_translator")
            }
        }
    }
}

/// 按角色隔离并组装 Skills 提示词块，同时返回可审计的 `SkillInjectionManifest`。
/// 未启用任何匹配 Skill 时返回空串（零开销）。
pub fn build_role_skills_prompt_block(
    workspace_root: &Path,
    proj_dir: &Path,
    role: SkillRole,
    hint_keywords: &[&str],
) -> (String, SkillInjectionManifest) {
    let mut manifest = SkillInjectionManifest {
        role: role.as_str().into(),
        ..Default::default()
    };
    let enabled: HashSet<String> = load_project_enabled_ids(workspace_root, Some(proj_dir))
        .into_iter()
        .collect();
    if enabled.is_empty() {
        return (String::new(), manifest);
    }
    let mut matched = Vec::new();
    for sk in collect_all_skills(workspace_root) {
        if !enabled.contains(&sk.id) {
            continue;
        }
        match evaluate_skill_for_role(&sk, role, hint_keywords) {
            Ok(()) => matched.push(sk),
            Err(reason) => manifest.skipped.push(SkillSkipEntry {
                id: sk.id,
                reason: reason.into(),
            }),
        }
    }
    if matched.is_empty() {
        return (String::new(), manifest);
    }
    let per_skill_budget = (MAX_ROLE_INJECT_CHARS / matched.len()).clamp(1200, 3600);
    let mut chunks = Vec::new();
    let mut names = Vec::new();
    let mut used_chars = 0usize;
    for sk in matched {
        let sep_cost = if chunks.is_empty() { 0 } else { 2 };
        let remaining = MAX_ROLE_INJECT_CHARS.saturating_sub(used_chars + sep_cost);
        if remaining < 64 {
            manifest.truncated = true;
            manifest.skipped.push(SkillSkipEntry {
                id: sk.id,
                reason: "budget_exhausted".into(),
            });
            continue;
        }
        let header = format!("### Skill：{}\n", sk.name);
        let head_len = header.chars().count();
        let body_allow = remaining.saturating_sub(head_len).min(per_skill_budget);
        let body_len = sk.body.chars().count();
        let mut was_trunc = body_len > body_allow;
        let mut section = format!("{header}{}", sk.body.chars().take(body_allow).collect::<String>());
        if let Some(ref dp) = sk.dir_path {
            if !sk.references.is_empty() && !hint_keywords.is_empty() {
                for rname in &sk.references {
                    let low = rname.to_ascii_lowercase();
                    if hint_keywords
                        .iter()
                        .any(|kw| !kw.is_empty() && low.contains(&kw.to_ascii_lowercase()))
                    {
                        if let Ok(rtxt) = fs::read_to_string(dp.join("references").join(rname)) {
                            let ref_allow = remaining.saturating_sub(section.chars().count()).min(1600);
                            if ref_allow >= 64 {
                                let excerpt: String = rtxt.chars().take(ref_allow).collect();
                                if rtxt.chars().count() > ref_allow { was_trunc = true; }
                                section.push_str(&format!("\n[附带参考 {rname} 节选]\n{excerpt}"));
                            }
                            break;
                        }
                    }
                }
            }
        }
        let sec_len = section.chars().count();
        if sec_len > remaining {
            section = section.chars().take(remaining).collect();
            was_trunc = true;
        }
        used_chars += sep_cost + section.chars().count();
        if was_trunc {
            manifest.truncated = true;
            manifest.truncated_ids.push(sk.id.clone());
        }
        manifest.injected_ids.push(sk.id.clone());
        names.push(sk.name.clone());
        chunks.push(section);
    }
    if chunks.is_empty() {
        return (String::new(), manifest);
    }
    let combined = chunks.join("\n\n");
    manifest.total_chars = combined.chars().count();
    let log_dir = proj_dir.join("logs");
    emit_runtime_log(
        None,
        Some(&log_dir),
        "",
        "skills",
        "info",
        &format!(
            "✨ [{}] 注入 {} 个角色专属 Skills：{}（共 {} 字，跳过 {} 个）",
            role.as_str(),
            names.len(),
            names.join("、"),
            manifest.total_chars,
            manifest.skipped.len()
        ),
    );
    (
        format!("\n\n【用户已启用的本环节专属 Skills（按角色隔离，必须遵循）】：\n{combined}\n"),
        manifest,
    )
}
