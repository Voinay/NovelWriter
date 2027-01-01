//! 统一单集父关系解析、有效时长上限归一化与跨入口上下文构造。
//!
//! 关键不变量：
//! 1. 顺叙父集严格按 `ep_num - 1` 查找，绝不借用批量列表中不相邻的上一元素（如选 1、3 时第 3 集绝不接第 1 集）；
//! 2. 已有上集时仅提取末任务真实出场状态与末镜摘要，不截取 H3 正文头部 260 字；
//! 3. 缺上集时回退为前章尾段只读前情，并显式标明无可用尾帧；默认不注入下一章正文以防秘密泄露。

use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::VideoModelSpec;
use crate::novel::presets::{build_profile_prompt_directives, build_screenplay_profile_directives, CreationProfile};
use crate::novel::skills_routing::{build_role_skills_prompt_block, SkillInjectionManifest, SkillRole};
use crate::novel::skills_store::build_active_skills_prompt_block;

/// 项目级单次生成时长硬上限（秒），优先于任何渠道更高硬件上限。
pub const PROJECT_MAX_CLIP_SEC: u32 = 15;

/// 计算单集实际生效的单段时长上限；当历史配置超过项目上限时返回显式说明，避免静默钳制。
pub fn resolve_effective_clip_ceiling(
    cfg: &ScriptCompileConfig,
    spec: VideoModelSpec,
) -> (u32, Option<String>) {
    let cap = spec.max_sec.min(PROJECT_MAX_CLIP_SEC);
    let eff = cfg.block_duration_sec.clamp(spec.min_sec, cap);
    if cfg.block_duration_sec > cap {
        let note = format!(
            "历史配置单段上限 {}s 超出当前项目/模型生效上限 {}s，已按 {}s 执行",
            cfg.block_duration_sec, cap, eff
        );
        return (eff, Some(note));
    }
    if cfg.block_duration_sec < spec.min_sec {
        let note = format!(
            "配置单段上限 {}s 低于模型最低 {}s，已按 {}s 执行",
            cfg.block_duration_sec, spec.min_sec, eff
        );
        return (eff, Some(note));
    }
    (eff, None)
}

/// 标识当前采用的 Rust 编译器版本，供回执与离线回归区分入口。
pub fn compiler_engine_tag(cfg: &ScriptCompileConfig) -> &'static str {
    if cfg.screenplay_first && cfg.screenplay_v2 {
        "rust_screenplay_first_v2"
    } else if cfg.screenplay_first {
        "rust_screenplay_first_v1"
    } else {
        "rust_desktop_legacy_v1"
    }
}

fn find_compiled_episode<'a>(
    ep_num: u32,
    current_batch: &'a [Value],
    existing_pack_eps: &'a [Value],
) -> Option<&'a Value> {
    current_batch
        .iter()
        .find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(ep_num as u64))
        .or_else(|| {
            existing_pack_eps
                .iter()
                .find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(ep_num as u64))
        })
}

fn summarize_parent_exit(parent_ep: &Value) -> Option<String> {
    let last = parent_ep
        .get("video_15s_blocks")
        .and_then(Value::as_array)
        .and_then(|a| a.last())?;
    let mut parts: Vec<String> = Vec::new();
    if let Some(es) = last.get("exit_state").filter(|v| v.is_object()) {
        if let Ok(s) = serde_json::to_string(es) {
            if s != "{}" {
                parts.push(format!("末态={}", s.chars().take(240).collect::<String>()));
            }
        }
    }
    if let Some(frame) = last
        .get("camera_shots")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|s| s.get("frame"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("末镜={}", frame.chars().take(180).collect::<String>()));
    } else if let Some(goal) = last
        .get("beat_summary")
        .or_else(|| last.get("beat_goal"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("末段={}", goal.chars().take(180).collect::<String>()));
    }
    (!parts.is_empty()).then(|| parts.join("；"))
}

/// 统一解析顺叙父集上下文（全编、单集重编、续跑与批处理共用）。
pub fn resolve_parent_context(
    proj_dir: &Path,
    ep_num: u32,
    current_batch: &[Value],
    existing_pack_eps: &[Value],
) -> String {
    if ep_num <= 1 {
        return String::new();
    }
    let prev_num = ep_num - 1;
    if let Some(parent_ep) = find_compiled_episode(prev_num, current_batch, existing_pack_eps) {
        if let Some(summary) = summarize_parent_exit(parent_ep) {
            return format!(
                "\n\n【上一集 EP{prev_num:03} 出场状态只读参考（仅作顺叙衔接，非已绑定实拍尾帧）】：{summary}"
            );
        }
    }
    let prev_path = proj_dir.join("chapters").join(format!("ch_{prev_num:03}.md"));
    if let Ok(raw) = fs::read_to_string(prev_path) {
        let tail: String = raw
            .trim()
            .chars()
            .rev()
            .take(260)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if !tail.is_empty() {
            return format!(
                "\n\n【前章第 {prev_num} 章尾段只读前情（EP{prev_num:03} 尚未编译，无可用尾帧）】：{tail}"
            );
        }
    }
    format!("\n\n【前置状态说明】：第 {prev_num} 集与对应前章均缺失，本集须独立建立地点与在场状态，禁止猜测未给前情。")
}

/// 角色隔离的改编指令包（分别投递编剧、导演与方言转写环节，并留存可审计清单）。
#[derive(Debug, Clone)]
pub struct RoleDirectiveBundle {
    /// 编剧环节使用的精简题材投影 + Writer 专属 Skills。
    pub writer_directives: String,
    /// 导演环节使用的 Director 专属 Skills（不含声线 7D 与网文字数配额）。
    pub director_skills: String,
    /// Pass-2B 方言转写环节使用的目标模型专属 Skills。
    pub translator_skills: String,
    /// 兼容旧 legacy 路径的指令文本。
    pub legacy_directives: String,
    /// 各角色 Skills 注入审计清单。
    pub manifests: Value,
    /// Empty on the unchanged novel path.
    pub review: String,
    /// Selected adaptations use the same director guidance on either route.
    pub planner: String,
}

/// 统一构造分环节隔离的改编指令与 Skills 清单（不污染普通小说写作指令）。
pub fn build_role_directive_bundle(
    workspace_root: &Path,
    proj_dir: &Path,
    profile: &CreationProfile,
    cfg: &ScriptCompileConfig,
) -> RoleDirectiveBundle {
    let hints = crate::drama::screenplay::model_skill_hints(&cfg.target_video_model);
    let sp_profile = build_screenplay_profile_directives(profile);
    let (w_sk, w_man) = build_role_skills_prompt_block(workspace_root, proj_dir, SkillRole::Writer, &[]);
    let (d_sk, d_man) = build_role_skills_prompt_block(workspace_root, proj_dir, SkillRole::Director, &[]);
    let (t_sk, t_man) = build_role_skills_prompt_block(workspace_root, proj_dir, SkillRole::Translator, hints);
    let treatment = cfg.adaptation_goal.or(profile.adaptation_goal)
        .and_then(|goal| goal.treatment().map(|plan| (goal, plan)));
    let base = match &treatment {
        Some((goal, _)) if goal.source_led() => crate::novel::languages::build_content_language_directives(&profile.content_language),
        _ => sp_profile,
    };
    let legacy_writer = if treatment.is_some() {
        format!("{base}{w_sk}")
    } else {
        let original = build_profile_prompt_directives(profile);
        let storyboard = build_active_skills_prompt_block(workspace_root, proj_dir, &["storyboard"], hints);
        format!("{original}{storyboard}")
    };
    let manifests = json!({
        "writer": w_man,
        "director": d_man,
        "translator": t_man,
    });
    let mut bundle = RoleDirectiveBundle {
        planner: String::new(), review: String::new(),
        writer_directives: format!("{base}{w_sk}"),
        director_skills: d_sk,
        translator_skills: t_sk,
        legacy_directives: legacy_writer,
        manifests,
    };
    if let Some((_, plan)) = treatment {
        bundle.writer_directives.push_str(&plan.writer);
        bundle.legacy_directives.push_str(&plan.writer);
        bundle.director_skills.push_str(&plan.director);
        bundle.planner = bundle.director_skills.clone();
        bundle.translator_skills.push_str(&plan.translator);
        bundle.review = plan.critic;
    }
    bundle
}

/// 为音色选角环节构造专属 VoiceCasting Skills 块与清单（零开销：未启用时返回空串）。
pub fn build_voice_casting_skills(
    workspace_root: &Path,
    proj_dir: &Path,
) -> (String, SkillInjectionManifest) {
    build_role_skills_prompt_block(workspace_root, proj_dir, SkillRole::VoiceCasting, &[])
}
