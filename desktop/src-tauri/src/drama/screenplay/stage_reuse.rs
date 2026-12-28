//! 分工序阶段复用守卫：严格区分编剧原始输入与已验证剧本，复用前核验版本、审核指纹、待审状态与剧本/分镜对白一致性。
//!
//! 关键不变量：
//! 1. 绝不放宽外部模型编剧校验（`evidence::resolve` 仍禁止模型写 `evidence_line_id`）；复用已验证剧本时走独立只读一致性校验；
//! 2. 任何单任务未知版本、集/任务混版、缺失 `director_review_key`、存在未清 `director_review_tasks`、审核指纹失配或剧本与分镜对白漂移，
//!    在未显式指定 `force_full_recompile` 时均提前拦截并保留原稿，绝不静默全量重编或重新盖章。

use serde_json::{json, Value};
use std::path::Path;

use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::{AppError, AppResult};

use super::{cache, contract, direction, is_supported_version, required, target_version, unknown_version_error};

/// 落盘配置剥离一次性强制重编标志，防止后续普通重编或桌面加载继承 `forceFullRecompile: true`。
pub(in crate::drama) fn persisted_compile_config(cfg: &ScriptCompileConfig) -> ScriptCompileConfig {
    let mut clean = cfg.clone();
    clean.force_full_recompile = false;
    clean
}

/// 强制全量重编前必先成功写入可恢复备份；若写入失败（如目标被目录占用或只读），立即返回错误并保留原包。
pub(in crate::drama) fn backup_episode_before_force(proj_dir: &Path, ep_num: u32, prev_ep: &Value) -> AppResult<()> {
    let drama_dir = proj_dir.join("drama");
    let backup_path = drama_dir.join(format!("ep{ep_num:03}_manual_backup.json"));
    if backup_path.is_dir() {
        return Err(AppError::io(format!(
            "强制全量重编前备份旧稿失败：备份路径 {} 被目录占用（已保留原稿，未调用模型）",
            backup_path.display()
        )));
    }
    if backup_path.is_file() {
        let prev_path = drama_dir.join(format!("ep{ep_num:03}_manual_backup_prev.json"));
        let _ = std::fs::copy(&backup_path, &prev_path);
    }
    atomic_write_json(
        &backup_path,
        &json!({"backed_up_at": utc_now_iso(), "episode": prev_ep}),
    )
    .map_err(|e| AppError::io(format!("强制全量重编前备份旧稿失败（已保留原稿，未调用模型）：{}", e.message)))
}

/// 分工序阶段复用决策（按完整上游依赖与产物完整性判定）。
pub(in crate::drama) enum StageReuse {
    None,
    /// 编剧与导演锁定输入及产物均一致（仅转写/方言/静音锁变更）：跳过编剧与导演，仅重跑 Pass-2B 与终审。
    DirectionLocked(Value, Value),
    /// 编剧输入及已验证剧本均一致（导演技能/画幅/时长变更）：跳过编剧，直接以已验证剧本与脚本文本进入导演。
    ScreenplayLocked { doc: Value, script_text: String },
}

fn check_episode_versions(prev: &Value) -> Result<(), String> {
    if let Some(err) = unknown_version_error(&prev["director_version"]) {
        return Err(err);
    }
    let ep_ver = prev["director_version"].as_str().map(str::trim).filter(|s| !s.is_empty());
    for (i, blk) in prev["video_15s_blocks"].as_array().into_iter().flatten().enumerate() {
        if let Some(err) = unknown_version_error(&blk["director_version"]) {
            return Err(format!("S{:02} {err}", i + 1));
        }
        let bv = blk["director_version"].as_str().map(str::trim).filter(|s| !s.is_empty());
        if ep_ver != bv {
            return Err(format!(
                "整集版本({})与 S{:02} 任务版本({})不一致，拒绝沿用或覆盖",
                ep_ver.unwrap_or("legacy"),
                i + 1,
                bv.unwrap_or("legacy")
            ));
        }
    }
    Ok(())
}

/// 核验已验证剧本的对白列表与所有分镜任务 `dialogue_lines` 及 `camera_shots.voices` 拼合文本严格一致，防止剧本与分镜漂移。
pub(in crate::drama) fn screenplay_matches_blocks(ep: &Value) -> Result<(), String> {
    let sp_lines: Vec<(u64, &str, &str)> = ep["screenplay"]["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|b| b["lines"].as_array().into_iter().flatten())
        .map(|l| {
            (
                l["line_id"].as_u64().unwrap_or(0),
                l["speaker"].as_str().unwrap_or(""),
                l["line"].as_str().unwrap_or(""),
            )
        })
        .collect();
    let mut blk_lines: Vec<(u64, &str, &str)> = Vec::new();
    let mut voice_buf: std::collections::BTreeMap<u64, String> = std::collections::BTreeMap::new();
    for blk in ep["video_15s_blocks"].as_array().into_iter().flatten() {
        for l in blk["dialogue_lines"].as_array().into_iter().flatten() {
            blk_lines.push((
                l["line_id"].as_u64().unwrap_or(0),
                l["speaker"].as_str().unwrap_or(""),
                l["line"].as_str().unwrap_or(""),
            ));
        }
        for s in blk["camera_shots"].as_array().into_iter().flatten() {
            for v in s["voices"].as_array().into_iter().flatten() {
                if let (Some(lid), Some(txt)) = (v["line_id"].as_u64(), v["text"].as_str()) {
                    voice_buf.entry(lid).or_default().push_str(txt);
                }
            }
        }
    }
    if sp_lines != blk_lines {
        return Err("缓存剧本对白与分镜任务 dialogue_lines 不一致（已发生漂移），拒绝沿用锁稿".into());
    }
    for (lid, _, text) in &sp_lines {
        if voice_buf.get(lid).map(String::as_str) != Some(*text) {
            return Err(format!("缓存剧本对白 {lid} 与分镜 voices 实际发声文本不一致，拒绝沿用锁稿"));
        }
    }
    Ok(())
}

/// 对阶段复用的已验证剧本执行只读完整性核验（不重新调用模型入参 `evidence::resolve`，但确保原文定位、控制符、证据与回扣全部合法）。
pub(in crate::drama) fn verify_locked_screenplay(doc: &Value, chapter: &str) -> Result<(), String> {
    contract::writing(doc)?;
    let beats = doc["beats"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("缓存剧本为空")?;
    let mut next_line_id = 0u64;
    for (i, b) in beats.iter().enumerate() {
        let bid = (i + 1) as u64;
        if b["beat_id"].as_u64() != Some(bid) {
            return Err(format!("缓存剧本节拍 {bid} 编号异常"));
        }
        required(b, "scene")?;
        required(b, "action")?;
        required(b, "audience")?;
        let src = required(b, "source")?;
        if !chapter.contains(src) {
            return Err(format!("缓存剧本节拍 {bid} 引文不在当前章原文中"));
        }
        for l in b["lines"].as_array().into_iter().flatten() {
            next_line_id += 1;
            if l["line_id"].as_u64() != Some(next_line_id) {
                return Err(format!("缓存剧本台词编号 {next_line_id} 不连续"));
            }
            let words = required(l, "line")?;
            if words.contains(['<', '>', '\n', '\r']) || words.contains("@drama") || words.contains("[Shot") {
                return Err(format!("缓存剧本台词 {next_line_id} 含非法控制符"));
            }
        }
        direction::verify_beat(b, i + 1)?;
    }
    direction::check_setups(beats)?;
    Ok(())
}

/// 按版本、审核指纹、人工待审状态与剧本/分镜一致性决定阶段复用；发现损坏、未审或人工改动时保护原稿并提前拦截。
pub(in crate::drama) fn resolve_stage_reuse(
    prev_ep: Option<&Value>,
    new_keys: &Value,
    cfg: &ScriptCompileConfig,
) -> AppResult<StageReuse> {
    if !cfg.screenplay_first {
        return Ok(StageReuse::None);
    }
    let Some(prev) = prev_ep else {
        return Ok(StageReuse::None);
    };
    // 1. 未知版本或集/任务混版一律提前拦截（除非显式 --force-full 主动全量覆盖）
    if !cfg.force_full_recompile {
        if let Err(reason) = check_episode_versions(prev) {
            return Err(AppError::invalid(format!("旧分集协议版本异常：{reason}（已保留原稿，未发起模型请求）")));
        }
    }
    if cfg.force_full_recompile {
        return Ok(StageReuse::None);
    }
    let has_pending_tasks = prev["director_review_tasks"]
        .as_array()
        .is_some_and(|a| !a.is_empty());
    let tasks_drifted = prev
        .get("director_review_key")
        .filter(|v| v.is_object())
        .is_some_and(|old_rk| cache::review_keys(prev)["tasks"] != old_rk["tasks"]);
    // 2. 单任务待审或分镜人工改稿未结算时，即使同时存在整集重审标记（both），也绝不静默覆盖人工稿
    if has_pending_tasks || tasks_drifted {
        return Err(AppError::invalid("旧分集存在待复核分镜或人工修改的镜头稿，已保留原稿未覆盖；如需覆盖重编请显式确认强制全量重编（--force-full，系统将自动保存可恢复副本）"));
    }
    // 3. 仅故事/剧本变动标记全集重审且无单任务待审人工稿（story_changed）允许从编剧起全量重编
    if prev["director_review_required"] == true {
        return Ok(StageReuse::None);
    }
    let want_ver = target_version(cfg);
    if !is_supported_version(&prev["director_version"]) || prev["director_version"].as_str() != Some(want_ver) {
        return Ok(StageReuse::None);
    }
    // 4. 核验审核指纹、终审门禁与剧本/分镜一致性：严禁对缺键、待审或漂移的人工稿静默复写或重新盖章
    let Some(old_rk) = prev.get("director_review_key").filter(|v| v.is_object()) else {
        return Err(AppError::invalid("旧分集缺少可信审核指纹 director_review_key，禁止锁定方向或静默覆盖；已保留原稿，如需全量重编请显式指定 --force-full"));
    };
    if prev["quality_gate_status"].as_str() == Some("needs_review") {
        return Err(AppError::invalid("旧分集未通过终审门禁，已保留原稿未覆盖；如需覆盖重编请显式指定 --force-full"));
    }
    let cur_rk = cache::review_keys(prev);
    if cur_rk["story"] != old_rk["story"] || cur_rk["tasks"] != old_rk["tasks"] {
        return Err(AppError::invalid("旧分集剧本或分镜已相对审核指纹发生改动，禁止复用锁稿或静默覆盖；已保留原稿，如需重编请显式指定 --force-full"));
    }
    if let Err(reason) = screenplay_matches_blocks(prev) {
        return Err(AppError::invalid(format!("{reason}；已保留原稿，如需重编请显式指定 --force-full")));
    }

    let old_keys = &prev["stage_cache_keys"];
    let has_valid_sp = prev.pointer("/screenplay/beats").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    if !has_valid_sp {
        return Ok(StageReuse::None);
    }
    // 4. 编剧与导演依赖均未变 -> 复用锁定导演稿（跳过编剧与导演）
    if old_keys["direction_key"].is_string()
        && old_keys["direction_key"] == new_keys["direction_key"]
        && prev["video_15s_blocks"].as_array().is_some_and(|b| !b.is_empty())
        && prev["video_15s_blocks"].as_array().unwrap().iter().all(|b| b["camera_shots"].as_array().is_some_and(|s| !s.is_empty()))
    {
        let mut reused_ep = prev.clone();
        if let Some(o) = reused_ep.as_object_mut() {
            for k in ["screenplay_review", "director_checks", "clock_review", "structural_verification", "qa_warnings", "compile_errors"] {
                o.remove(k);
            }
        }
        if let Some(blks) = reused_ep["video_15s_blocks"].as_array_mut() {
            for b in blks.iter_mut() {
                if let Some(o) = b.as_object_mut() {
                    for k in ["prompt", "prompt_variants", "prompt_dialect"] { o.remove(k); }
                }
            }
        }
        let mut compat = reused_ep["video_15s_blocks"].as_array().cloned().unwrap_or_default();
        for b in &mut compat {
            if let Some(o) = b.as_object_mut() {
                for k in ["beat_context", "camera_shots", "dialogue_lines", "direction_review"] { o.remove(k); }
            }
        }
        let bp = json!({
            "lighting_color_bible": reused_ep["lighting_color_bible"],
            "bgm_cue_sheet": reused_ep["bgm_cue_sheet"],
            "block_blueprints": compat,
        });
        reused_ep["stage_reuse_mode"] = json!("direction_locked");
        return Ok(StageReuse::DirectionLocked(reused_ep, bp));
    }
    // 5. 编剧依赖未变，但导演依赖变化（如启用新导演技能或改画幅）-> 复用已验证剧本，跳过编剧，重跑导演/转写/终审
    if old_keys["screenplay_key"].is_string() && old_keys["screenplay_key"] == new_keys["screenplay_key"] {
        let script_text = prev["episode_script"].as_str().unwrap_or("").to_string();
        if !script_text.trim().is_empty() {
            return Ok(StageReuse::ScreenplayLocked {
                doc: prev["screenplay"].clone(),
                script_text,
            });
        }
    }
    Ok(StageReuse::None)
}
