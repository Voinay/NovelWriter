//! 千章级轻量章节目录索引、单章剧情简要持久化与按需正文加载器。
//!
//! 专为 100～1000+ 章超长篇连载设计：
//! 1. 目录索引仅携带 `{ chapterNum, title, charCount, synopsis, hookNote, allClean }`，千章秒开不卡；
//! 2. 自动汇总 `state/chapter_summaries.json`、`story_bible` 与 `batch_plan_*.json` 的剧情简要；
//! 3. 支持按章号即时懒加载单章完整正文与用户手动修订本章剧情简要。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::novel::auditor::scan_readability_for_lang;
use crate::novel::detail::{get_project_detail, ChapterFull, ProjectDetail};
use crate::novel::languages::is_word_counted_language;
use crate::novel::presets::load_creation_profile;
use crate::novel::storage::{
    atomic_write_json, collect_chapter_titles, list_chapter_numbers, read_json_opt, utc_now_iso,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 超长篇目录与弹窗使用的轻量单章索引条目（与几千字正文解耦）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterIndexItem {
    pub chapter_num: u32,
    pub title: String,
    pub char_count: usize,
    pub synopsis: String,
    pub hook_note: String,
    pub all_clean: bool,
}

/// 从项目细纲（`story_bible` + `batch_plan_*.json`）与 `state/chapter_summaries.json` 收集简要表。
pub fn collect_chapter_synopses(proj_dir: &Path, bible: &Value) -> HashMap<u32, (String, String)> {
    let mut map: HashMap<u32, (String, String)> = HashMap::new();

    let mut ingest_plans = |plans_val: Option<&Value>| {
        let Some(arr) = plans_val.and_then(Value::as_array) else {
            return;
        };
        for item in arr {
            let Some(num) = item.get("chapter_num").and_then(Value::as_u64).map(|v| v as u32) else {
                continue;
            };
            let highlight = item
                .get("synopsis")
                .or_else(|| item.get("comedy_and_payoff_highlight"))
                .or_else(|| item.get("scene_1_detail"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let hook = item
                .get("chapter_end_hook")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if !highlight.is_empty() {
                let compact: String = highlight.chars().take(150).collect();
                let compact_hook: String = hook.chars().take(110).collect();
                map.insert(num, (compact, compact_hook));
            }
        }
    };

    ingest_plans(bible.get("chapters_plan"));
    if let Ok(entries) = fs::read_dir(proj_dir) {
        let mut plan_files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with("batch_plan_") && n.ends_with(".json"))
            })
            .collect();
        plan_files.sort();
        for pf in plan_files {
            if let Some(doc) = read_json_opt(&pf) {
                ingest_plans(doc.get("chapters_plan"));
            }
        }
    }

    // `state/chapter_summaries.json`（单章场记 Agent 或用户手改简要）优先级最高
    if let Some(saved) = read_json_opt(&proj_dir.join("state").join("chapter_summaries.json")) {
        if let Some(obj) = saved.get("chapters").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Ok(num) = k.parse::<u32>() {
                    let syn = v.get("synopsis").and_then(Value::as_str).unwrap_or("").trim();
                    let hk = v.get("hook_note").and_then(Value::as_str).unwrap_or("").trim();
                    if !syn.is_empty() {
                        map.insert(num, (syn.to_string(), hk.to_string()));
                    }
                }
            }
        }
    }

    map
}

pub(super) fn fallback_synopsis_from_text(text: &str) -> (String, String) {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(first) = lines.next() else {
        return ("暂无剧情简要".into(), String::new());
    };
    let opening: String = first.chars().take(88).collect();
    let ending: String = lines
        .next_back()
        .filter(|last| *last != first)
        .map(|s| s.chars().take(72).collect())
        .unwrap_or_default();
    (opening, ending)
}

/// 构建全书轻量章节目录索引（支持 1000+ 章极速读取，兼容中/外文体量计数）。
pub fn build_chapter_index(proj_dir: &Path, bible: &Value) -> Vec<ChapterIndexItem> {
    let nums = list_chapter_numbers(proj_dir);
    make_index(proj_dir, bible, nums.into_iter().map(|n| (n, None::<&str>)))
}

/// 通用导出复用重建时已验证的同一批正文，避免在目录与分章之间再读磁盘。
pub(crate) fn chapter_index_from_text<T: AsRef<str>>(
    proj_dir: &Path, bible: &Value, chapters: impl ExactSizeIterator<Item = (u32, T)>,
) -> Vec<ChapterIndexItem> {
    make_index(proj_dir, bible, chapters.map(|(n, text)| (n, Some(text))))
}

fn make_index<T: AsRef<str>>(
    proj_dir: &Path, bible: &Value, chapters: impl ExactSizeIterator<Item = (u32, Option<T>)>,
) -> Vec<ChapterIndexItem> {
    use super::chapter_stats::{display, summarize, Analysis};
    let profile = load_creation_profile(proj_dir, bible);
    let word_mode = is_word_counted_language(&profile.content_language);
    let titles = collect_chapter_titles(proj_dir);
    let syn_map = collect_chapter_synopses(proj_dir, bible);
    let mut index = Vec::with_capacity(chapters.len());

    let analysis = Analysis::new(bible, &profile.content_language);
    for (n, text) in chapters {
        let eval_clean = read_json_opt(&proj_dir.join("chapters").join(format!("ch_{n:03}_eval.json")))
            .and_then(|ev| ev.pointer("/readability/allClean").and_then(Value::as_bool));
        let check = eval_clean.is_none().then_some(&analysis);
        let stats = match text {
            Some(raw) => summarize(raw.as_ref(), word_mode, check.map(|a| (a, n == 1))),
            None => display(proj_dir, n, word_mode, check),
        };
        let char_count = stats.count;
        let eval_clean = eval_clean.or(stats.clean).expect("evaluation or fresh analysis");
        let (synopsis, hook_note) = syn_map.get(&n).cloned().unwrap_or(stats.fallback);
        index.push(ChapterIndexItem {
            chapter_num: n,
            title: titles.get(&n).cloned().unwrap_or_else(|| format!("第{n}章")),
            char_count,
            synopsis,
            hook_note,
            all_clean: eval_clean,
        });
    }
    index
}

/// 按章号即时加载单章完整正文与质检快照（供超长篇按需切章调用）。
pub fn load_single_chapter(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
) -> AppResult<ChapterFull> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    if !ch_path.is_file() {
        return Err(AppError::not_found(format!("未找到第 {chapter_num} 章原稿文件")));
    }
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let titles = collect_chapter_titles(&proj_dir);
    let text = fs::read_to_string(&ch_path).map_err(|e| AppError::io(e.to_string()))?;
    let char_count = if is_word_counted_language(&profile.content_language) {
        text.split_whitespace().count()
    } else {
        text.chars().filter(|c| !c.is_whitespace()).count()
    };
    let eval = read_json_opt(&proj_dir.join("chapters").join(format!("ch_{chapter_num:03}_eval.json")));
    let readability = scan_readability_for_lang(&text, &bible, chapter_num == 1, &profile.content_language);
    let title = titles
        .get(&chapter_num)
        .cloned()
        .unwrap_or_else(|| format!("第{chapter_num}章"));

    Ok(ChapterFull {
        chapter_num,
        title,
        char_count,
        text,
        eval,
        readability,
    })
}

/// 写入或更新单章剧情简要与章末钩子备注（供场记 Agent 与读者界面共用）。
pub fn upsert_chapter_synopsis_record(
    proj_dir: &Path,
    chapter_num: u32,
    synopsis: &str,
    hook_note: &str,
) -> AppResult<()> {
    let summary_path = proj_dir.join("state").join("chapter_summaries.json");
    let mut doc = read_json_opt(&summary_path).unwrap_or_else(|| json!({ "chapters": {} }));
    if !doc.get("chapters").is_some_and(Value::is_object) {
        doc["chapters"] = json!({});
    }
    doc["updated_at"] = json!(utc_now_iso());
    doc["chapters"][chapter_num.to_string()] = json!({
        "chapter_num": chapter_num,
        "synopsis": synopsis.trim(),
        "hook_note": hook_note.trim(),
    });
    atomic_write_json(&summary_path, &doc)
}

/// 保存用户在连载台手动编辑的本章剧情简要并返回刷新后的项目详情。
pub fn save_chapter_synopsis(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    synopsis: &str,
    hook_note: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    upsert_chapter_synopsis_record(&proj_dir, chapter_num, synopsis, hook_note)?;
    get_project_detail(workspace_root, slug)
}
