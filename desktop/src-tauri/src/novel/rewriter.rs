//! v3.2 章节推翻重写、连带重编（含下游状态同步刷新）、历史快照恢复与穿帮一键定点修复引擎。
//!
//! 关键安全不变量：
//! 1. 任何重写或修复落盘前，必须自动将原稿备份至 `chapters/history/`（每章最多保留最近 5 版）；
//! 2. 恢复历史版本严格校验文件名格式，彻底阻断路径穿越；
//! 3. 整本/连带重写自动清理过期摘要与滚动账本，并完整复用 v3.2 双维分流写作闭环。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

use crate::novel::auditor::{normalize_cn_quotes, scan_readability_for_lang};
use crate::novel::bible_v31::{compile_bible_v31, normalize_bible_v31, plan_batch_v31};
use crate::novel::continuity_flash::{audit_continuity_flash, surgical_polish_v31};
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::languages::is_chinese_content;
use crate::novel::ledger_sync::{
    build_prior_summary, evaluate_chapter_decision_only, extract_mini_continuity, pick_chapter_plan,
    refresh_rolling_ledger,
};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::load_creation_profile;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, list_chapter_numbers,
    read_json_opt, rebuild_manuscripts, utc_now_iso,
};
use crate::novel::sync_guard::record_chapter_edit_and_detect_role_diff;
use crate::novel::writer::write_single_chapter;
use crate::novel::writing_rules::{
    resolve_engine_playbook, resolve_opening_curve, sanitize_bible_spoilers,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 单章历史版本快照元数据（供阅读台“恢复上一版”下拉展示）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRevision {
    pub file_name: String,
    pub created_at_ts: u64,
    pub char_count: usize,
    pub preview: String,
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn clear_stale_downstream_state(proj_dir: &Path, from_chapter: u32) {
    let state_dir = proj_dir.join("state");
    if from_chapter <= 1 {
        let _ = fs::remove_file(state_dir.join("chapter_summaries.json"));
    }
    for dir in [state_dir, proj_dir.to_path_buf()] {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with("rolling_ledger_") && name.ends_with(".json") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

/// 将指定章号的当前正文备份到 `chapters/history/`，并自动裁剪超出 5 版的最旧备份。
pub fn backup_chapter_snapshot(proj_dir: &Path, ch_num: u32) -> AppResult<Option<String>> {
    let src = proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"));
    if !src.is_file() {
        return Ok(None);
    }
    let content = fs::read_to_string(&src).map_err(|e| AppError::io(format!("读取原章失败: {e}")))?;
    if content.trim().is_empty() {
        return Ok(None);
    }
    let hist_dir = proj_dir.join("chapters").join("history");
    fs::create_dir_all(&hist_dir).map_err(|e| AppError::io(format!("创建历史目录失败: {e}")))?;
    let name = format!("ch_{ch_num:03}_{}.md", unix_ms());
    atomic_write_text(&hist_dir.join(&name), &content)?;

    let prefix = format!("ch_{ch_num:03}_");
    let mut existing: Vec<String> = fs::read_dir(&hist_dir)
        .ok().into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| n.starts_with(&prefix) && n.ends_with(".md"))
        .collect();
    existing.sort();
    while existing.len() > 5 {
        if let Some(oldest) = existing.first().cloned() {
            let _ = fs::remove_file(hist_dir.join(oldest));
            existing.remove(0);
        }
    }
    Ok(Some(name))
}

/// 列出指定章节的所有历史备份快照（按最新倒序）。
pub fn list_chapter_revisions(workspace_root: &Path, slug: &str, ch_num: u32) -> AppResult<Vec<ChapterRevision>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let hist_dir = proj_dir.join("chapters").join("history");
    if !hist_dir.is_dir() {
        return Ok(Vec::new());
    }
    let prefix = format!("ch_{ch_num:03}_");
    let mut items = Vec::new();
    for entry in fs::read_dir(&hist_dir).into_iter().flatten().flatten() {
        let Some(name) = entry.file_name().to_str().map(String::from) else { continue };
        if !name.starts_with(&prefix) || !name.ends_with(".md") {
            continue;
        }
        let ts = name[prefix.len()..name.len() - 3].parse::<u64>().unwrap_or(0);
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        let char_count = text.chars().filter(|c| !c.is_whitespace()).count();
        let preview: String = text.trim().chars().take(60).collect();
        items.push(ChapterRevision { file_name: name, created_at_ts: ts, char_count, preview });
    }
    items.sort_by(|a, b| b.created_at_ts.cmp(&a.created_at_ts));
    Ok(items)
}

/// 将指定历史快照安全恢复为当前章节正文（恢复前先备份当前稿件防误触）。
pub fn restore_chapter_revision(workspace_root: &Path, slug: &str, ch_num: u32, file_name: &str) -> AppResult<ProjectDetail> {
    let prefix = format!("ch_{ch_num:03}_");
    if !file_name.starts_with(&prefix) || !file_name.ends_with(".md") || file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err(AppError::invalid("非法的历史快照文件名"));
    }
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let snap_path = proj_dir.join("chapters").join("history").join(file_name);
    if !snap_path.is_file() {
        return Err(AppError::not_found("找不到指定的历史快照文件"));
    }
    let ch_path = proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"));
    let old_txt = fs::read_to_string(&ch_path).unwrap_or_default();
    let restored = fs::read_to_string(&snap_path).map_err(|e| AppError::io(format!("读取历史快照失败: {e}")))?;
    let _ = backup_chapter_snapshot(&proj_dir, ch_num);
    atomic_write_text(&ch_path, &restored)?;
    record_chapter_edit_and_detect_role_diff(&proj_dir, &[ch_num], &old_txt);
    rebuild_manuscripts(&proj_dir)?;
    get_project_detail(workspace_root, slug)
}

/// 推翻重写单章，或从第 `from_chapter` 章起连带重编并重写至末章（自动备份旧稿并刷新下游状态）。
pub async fn rewrite_chapters(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    from_chapter: u32,
    brief: &str,
    cascade: bool,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let existing = list_chapter_numbers(&proj_dir);
    let max_ch = *existing.last().ok_or_else(|| AppError::invalid("尚无已写章节可供重写"))?;
    if from_chapter < 1 || from_chapter > max_ch {
        return Err(AppError::invalid(format!("章节号必须在 1～{max_ch} 之间")));
    }

    let mut bible = read_json_opt(&proj_dir.join("story_bible.json")).ok_or_else(|| AppError::not_found("找不到 story_bible.json"))?;
    let mut profile = load_creation_profile(&proj_dir, &bible);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let end_ch = if cascade { max_ch } else { from_chapter };

    emit_progress(app, slug, "rewrite", &format!("正在备份第 {from_chapter}～{end_ch} 章原稿..."), 10);
    let mut old_combined = String::new();
    for n in from_chapter..=end_ch {
        if let Ok(t) = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{n:03}.md"))) {
            old_combined.push_str(&t);
            old_combined.push('\n');
        }
        let _ = backup_chapter_snapshot(&proj_dir, n);
    }

    let session = read_json_opt(&proj_dir.join("premise_session.json"));
    let flavor_ids: Vec<String> = session
        .as_ref()
        .and_then(|s| s.get("flavor_ids").and_then(Value::as_array))
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();

    let mut base_ledger = String::new();
    let mut prior_tail = String::new();
    if from_chapter > 1 {
        emit_progress(app, slug, "ledger", &format!("正在提取第 1～{} 章真实硬事实账本...", from_chapter - 1), 22);
        if let Ok(ldg) = refresh_rolling_ledger(&client, &proj_dir, &(1..from_chapter).collect::<Vec<_>>()).await {
            base_ledger = serde_json::to_string_pretty(&ldg).unwrap_or_default();
        }
        let prev_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{:03}.md", from_chapter - 1))).unwrap_or_default();
        let pc: Vec<char> = prev_txt.chars().collect();
        prior_tail = pc[pc.len().saturating_sub(1500)..].iter().collect();
    }

    clear_stale_downstream_state(&proj_dir, from_chapter);
    if cascade && from_chapter == 1 {
        let old_title = bible.get("series_title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let hist_dir = proj_dir.join("chapters").join("history");
        let _ = fs::create_dir_all(&hist_dir);
        let _ = atomic_write_json(&hist_dir.join(format!("story_bible_{}.json", unix_ms())), &bible);
        let raw_spark = fs::read_to_string(proj_dir.join("raw_user_spark.txt"))
            .or_else(|_| fs::read_to_string(proj_dir.join("raw_input.txt")))
            .unwrap_or_else(|_| bible.get("logline").and_then(Value::as_str).unwrap_or("").to_string());
        let combined = if brief.trim().is_empty() { raw_spark } else { format!("{raw_spark}\n\n【整本重写导演要求（务必彻底落实现实修正）】：\n{}", brief.trim()) };
        if profile.genre_id == "urban_folklore" && ["校园", "大学", "校花", "异能"].iter().any(|w| combined.contains(w)) {
            profile.genre_id = "auto".into();
            profile.genre_label = "✨ 智能匹配（推荐）".into();
        }
        emit_progress(app, slug, "bible", &format!("正在按 v3.2 引擎重编并体检前 {max_ch} 章故事圣经..."), 30);
        bible = compile_bible_v31(&client, &proj_dir, &combined, "", max_ch, &profile, "", &flavor_ids, bible["creative_intent"].as_str().unwrap_or_default()).await?;
        if !old_title.is_empty() && brief.trim().is_empty() {
            if let Some(obj) = bible.as_object_mut() {
                obj.insert("series_title".into(), json!(old_title));
            }
            let _ = atomic_write_json(&proj_dir.join("story_bible.json"), &bible);
        }
    } else if cascade && from_chapter > 1 {
        emit_progress(app, slug, "plan", &format!("正在重规划第 {from_chapter}～{max_ch} 章细纲..."), 32);
        let ldg_val: Value = serde_json::from_str(&base_ledger).unwrap_or_else(|_| json!({}));
        let batch = plan_batch_v31(&client, &proj_dir, &bible, &ldg_val, "pivot", from_chapter, max_ch, brief, &profile).await?;
        let new_plans = batch.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default();
        if let Some(arr) = bible.get_mut("chapters_plan").and_then(Value::as_array_mut) {
            arr.retain(|p| p.get("chapter_num").and_then(Value::as_u64).unwrap_or(0) < from_chapter as u64);
            arr.extend(new_plans);
        }
        let (dna, _, _, _) = resolve_engine_playbook(Some(workspace_root), &bible, &profile.genre_id);
        normalize_bible_v31(&mut bible, &dna, max_ch);
        sanitize_bible_spoilers(&mut bible, max_ch);
        atomic_write_json(&proj_dir.join("story_bible.json"), &bible)?;
    }

    let plans = bible.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default();
    let anchor = bible.get("core_ability_and_upgrade_anchor").or_else(|| bible.get("logline")).and_then(Value::as_str).unwrap_or("");
    let total_steps = (end_ch - from_chapter + 1).max(1);
    let mut mini_cards: Vec<Value> = Vec::new();
    for (idx, ch_num) in (from_chapter..=end_ch).enumerate() {
        let pct = 35 + (((idx as u32 + 1) * 60) / total_steps) as u8;
        emit_progress(app, slug, "writing", &format!("正在按 v3.2 推翻重写并清零穿帮第 {ch_num} 章..."), pct);
        let prior_summary = build_prior_summary(&base_ledger, &mini_cards);
        let (mut ch_plan, next_title) = pick_chapter_plan(&plans, ch_num, (ch_num - 1) as usize);
        if let Some(obj) = ch_plan.as_object_mut() {
            if !brief.trim().is_empty() && !cascade {
                obj.insert("rewrite_director_brief".into(), json!(brief.trim()));
            }
            if !cascade && ch_num < max_ch {
                let next_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{:03}.md", ch_num + 1))).unwrap_or_default();
                let next_open: String = next_txt.trim().chars().take(550).collect();
                if !next_open.is_empty() {
                    obj.insert("next_chapter_opening_anchor".into(), json!(next_open));
                }
            }
        }
        let written = write_single_chapter(&client, &proj_dir, &bible, &profile, &ch_plan, next_title, ch_num, &prior_tail, &prior_summary).await?;
        let wc: Vec<char> = written.chars().collect();
        prior_tail = wc[wc.len().saturating_sub(1500)..].iter().collect();
        if ch_num < end_ch {
            if let Some(card) = extract_mini_continuity(&client, ch_num, &written, anchor).await {
                mini_cards.push(card);
            }
        }
    }

    if cascade && max_ch >= 2 {
        let _ = refresh_rolling_ledger(&client, &proj_dir, &(1..=max_ch).collect::<Vec<_>>()).await;
    }
    if let Some(mut meta) = read_json_opt(&proj_dir.join("project.json")) {
        if let Some(t) = bible.get("series_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            meta["series_title"] = json!(t.trim());
        }
        meta["updated_at"] = json!(utc_now_iso());
        let _ = atomic_write_json(&proj_dir.join("project.json"), &meta);
    }
    let changed_nums: Vec<u32> = (from_chapter..=end_ch).collect();
    record_chapter_edit_and_detect_role_diff(&proj_dir, &changed_nums, &old_combined);
    rebuild_manuscripts(&proj_dir)?;
    emit_progress(app, slug, "idle", &format!("第 {from_chapter}～{end_ch} 章已重写完成（原稿已自动备份）！"), 100);
    get_project_detail(workspace_root, slug)
}

/// 一键按 Flash 审计抓出的 `high_bugs` 清单对本章做定点手术刀修复（自动备份原稿）。
pub async fn quick_fix_chapter_bugs(app: Option<&AppHandle>, workspace_root: &Path, slug: &str, ch_num: u32) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ch_path = proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"));
    let orig_txt = fs::read_to_string(&ch_path).map_err(|e| AppError::not_found(format!("读取第 {ch_num} 章失败: {e}")))?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));

    let _ = backup_chapter_snapshot(&proj_dir, ch_num);
    emit_progress(app, slug, "fix", &format!("正在针对第 {ch_num} 章穿帮清单执行定点修复..."), 30);
    let prior_tail = if ch_num > 1 {
        let prev = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{:03}.md", ch_num - 1))).unwrap_or_default();
        let pc: Vec<char> = prev.chars().collect();
        pc[pc.len().saturating_sub(1500)..].iter().collect()
    } else {
        String::new()
    };
    let prior_summary = if ch_num > 1 {
        refresh_rolling_ledger(&client, &proj_dir, &(1..ch_num).collect::<Vec<_>>()).await
            .map(|v| serde_json::to_string_pretty(&v).unwrap_or_default())
            .unwrap_or_default()
    } else {
        String::new()
    };

    let plans = bible.get("chapters_plan").and_then(Value::as_array).cloned().unwrap_or_default();
    let (ch_plan, _) = pick_chapter_plan(&plans, ch_num, ch_num.saturating_sub(1) as usize);
    let scan0 = scan_readability_for_lang(&orig_txt, &bible, ch_num == 1, &profile.content_language);
    let cont0 = read_json_opt(&proj_dir.join("chapters").join(format!("ch_{ch_num:03}_eval.json")))
        .and_then(|e| e.get("continuity_audit").cloned())
        .filter(|c| c.get("has_high_bugs").and_then(Value::as_bool) == Some(true))
        .unwrap_or(
            audit_continuity_flash(&client, &format!("quick_audit_ch{ch_num:02}"), ch_num, &orig_txt, &bible, &prior_summary, &prior_tail).await,
        );
    let (fixed_raw, fixed_scan, fixed_cont) = surgical_polish_v31(
        &client, &proj_dir, &format!("quick_fix_ch{ch_num:02}"), ch_num, &orig_txt, &scan0, &cont0, &bible, &ch_plan, &prior_summary, &prior_tail, &profile.content_language, profile.target_chapter_words,
    ).await;
    let fixed_txt = if is_chinese_content(&profile.content_language) { normalize_cn_quotes(&fixed_raw) } else { fixed_raw };
    let (dna, engine_label, _, _) = resolve_engine_playbook(Some(workspace_root), &bible, &profile.genre_id);
    let curve = resolve_opening_curve(Some(workspace_root), &bible, &[], "", &dna);
    let dec = evaluate_chapter_decision_only(&client, ch_num, &engine_label, &curve.id, &fixed_txt).await;

    atomic_write_text(&ch_path, &format!("{fixed_txt}\n"))?;
    atomic_write_json(&proj_dir.join("chapters").join(format!("ch_{ch_num:03}_eval.json")), &json!({"chapter_num": ch_num, "readability": fixed_scan, "continuity_audit": fixed_cont, "decision": dec}))?;
    record_chapter_edit_and_detect_role_diff(&proj_dir, &[ch_num], &orig_txt);
    rebuild_manuscripts(&proj_dir)?;
    emit_progress(app, slug, "idle", &format!("第 {ch_num} 章穿帮定点修复完成（旧版已备份）！"), 100);
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_backup_and_traversal_block() {
        let tmp = std::env::temp_dir().join(format!("nw_rewriter_test_{}", unix_ms()));
        let proj = tmp.join("projects").join("demo_rw");
        fs::create_dir_all(proj.join("chapters")).unwrap();
        fs::write(proj.join("chapters").join("ch_001.md"), "第一版正文内容").unwrap();
        let snap = backup_chapter_snapshot(&proj, 1).unwrap().unwrap();
        assert!(snap.starts_with("ch_001_") && snap.ends_with(".md"));
        assert_eq!(list_chapter_revisions(&tmp, "demo_rw", 1).unwrap().len(), 1);
        assert!(restore_chapter_revision(&tmp, "demo_rw", 1, "../ch_001.md").is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}
