//! 项目列表与全量详情组装 —— 将磁盘文件与 `2.0` 多模态资产归一化为前端强类型视图。
//!
//! 本模块只读不写，不包含任何明文密钥；所有历史项目与旧版 Schema 均自动向后兼容归一化。
//! 经由 `drama::normalizer` 统一输出完整的剧本、分镜、人物、场景、道具、音色与配乐结构。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::drama::normalizer::{
    normalize_drama_pack, normalize_music_pack, normalize_styled_assets, normalize_voice_cast,
};
use crate::novel::auditor::{scan_readability_for_lang, ReadabilityReport};
use crate::novel::chapter_index::{build_chapter_index, ChapterIndexItem};
use crate::novel::languages::is_word_counted_language;
use crate::novel::presets::{load_creation_profile, CreationProfile};
use crate::novel::storage::{collect_chapter_titles, list_chapter_numbers, read_json_opt};
use crate::novel::sync_guard::{compute_project_sync_status, ProjectSyncStatus};
use crate::novel::workspace_descriptor::{describe_workspace, WorkspaceDescriptor};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{resolve_project_dir, validate_project_slug};

/// 左侧书架卡片使用的轻量项目摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverview {
    pub slug: String,
    pub series_title: String,
    pub genre_and_tone: String,
    pub orientation: String,
    pub content_language: String,
    pub logline: String,
    pub chapter_count: usize,
    pub total_chars: usize,
    pub continuity_facts_count: usize,
    pub parent_project: Option<String>,
    pub branched_at_chapter: Option<u32>,
    pub branch_note: Option<String>,
    pub has_greenlight_session: bool,
    pub has_drama_pack: bool,
    pub has_aicanvas_archive: bool,
    pub updated_at: String,
    pub project_mode: String,
    pub story_type: Option<String>,
    pub ip_id: Option<String>,
    pub ip_name: Option<String>,
    pub workflow_status: String,
    pub delivery_kind: String,
}

/// 单章完整正文、机检报告与 Decision 评分快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterFull {
    pub chapter_num: u32,
    pub title: String,
    pub char_count: usize,
    pub text: String,
    pub eval: Option<Value>,
    pub readability: ReadabilityReport,
}

/// 当前选中项目的全量工作台数据（覆盖 5 大工作区与全局设定抽屉）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDetail {
    pub overview: ProjectOverview,
    pub workspace: WorkspaceDescriptor,
    pub creation_profile: CreationProfile,
    pub story_bible: Value,
    /// 仅短作品显示匿名比选时的工作稿，永不回填设定或正文。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_read: Option<Value>,
    pub greenlight_card: Option<Value>,
    pub greenlight_session: Option<Value>,
    pub draft_session: Option<String>,
    pub pending_cast: Option<crate::drama::actor_launch::Invitation>,
    pub premise_session: Option<Value>,
    pub latest_ledger: Option<Value>,
    pub archivist_ledger: Option<Value>,
    pub compiled_intent_sheet: Option<String>,
    pub chapter_index: Vec<ChapterIndexItem>,
    pub chapters: Vec<ChapterFull>,
    pub voice_cast: Value,
    pub styled_assets: Value,
    pub drama_pack: Option<Value>,
    pub music_pack: Option<Value>,
    pub sync_status: ProjectSyncStatus,
    pub standard_export_dir: Option<String>,
    pub latest_canvas_project: Option<String>,
    pub aicanvas_archive_path: Option<String>,
    pub aicassets_archive_path: Option<String>,
}

/// 读取最新一份滚动防吃书硬账本（兼容 `state/rolling_ledger_*.json` 与根目录历史文件）。
pub fn read_latest_ledger(proj_dir: &Path) -> Option<Value> {
    let mut candidates = Vec::new();
    let state_dir = proj_dir.join("state");
    if let Ok(entries) = fs::read_dir(state_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("rolling_ledger_") && n.ends_with(".json"))
            {
                candidates.push(p);
            }
        }
    }
    if let Ok(entries) = fs::read_dir(proj_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("rolling_ledger_") && n.ends_with(".json"))
            {
                candidates.push(p);
            }
        }
    }
    candidates.sort();
    candidates.last().and_then(|p| read_json_opt(p))
}

/// 从单个项目目录构建书架摘要。
pub fn build_overview(proj_dir: &Path) -> Option<ProjectOverview> {
    overview(proj_dir, None)
}

fn overview(proj_dir: &Path, index: Option<&[ChapterIndexItem]>) -> Option<ProjectOverview> {
    let slug = proj_dir.file_name()?.to_str()?.to_string();
    if slug.starts_with('.') {
        return None;
    }
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(proj_dir, &bible);

    let series_title = bible
        .get("series_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&slug)
        .to_string();
    let genre_and_tone = bible
        .get("genre_and_tone")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&profile.genre_label)
        .to_string();
    let logline = bible.get("logline").and_then(Value::as_str).unwrap_or("").to_string();

    let (chapter_count, total_chars) = if let Some(rows) = index {
        (rows.len(), rows.iter().map(|row| row.char_count).sum())
    } else {
        let nums = list_chapter_numbers(proj_dir);
        let words = is_word_counted_language(&profile.content_language);
        (nums.len(), nums.iter().map(|&n| super::chapter_stats::display(proj_dir, n, words, None).count).sum())
    };

    let ledger = read_latest_ledger(proj_dir);
    let continuity_facts_count = ledger
        .as_ref()
        .and_then(|l| l.get("hard_continuity_facts"))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);

    let aicanvas_file = proj_dir
        .join("exports")
        .join("ai_canvas")
        .join(format!("{slug}.aicanvas"));

    let ws = describe_workspace(proj_dir, &meta, &bible, chapter_count);
    Some(ProjectOverview {
        slug,
        series_title,
        genre_and_tone,
        orientation: profile.orientation,
        content_language: profile.content_language,
        logline,
        chapter_count,
        total_chars,
        continuity_facts_count,
        parent_project: meta.get("parent_project").and_then(Value::as_str).map(String::from),
        branched_at_chapter: meta.get("branched_at_chapter").and_then(Value::as_u64).map(|v| v as u32),
        branch_note: meta.get("branch_note").and_then(Value::as_str).map(String::from),
        has_greenlight_session: proj_dir.join("greenlight_session.json").is_file(),
        has_drama_pack: proj_dir.join("drama").join("drama_pack.json").is_file(),
        has_aicanvas_archive: aicanvas_file.is_file(),
        updated_at: meta.get("updated_at").and_then(Value::as_str).unwrap_or("").to_string(),
        project_mode: ws.project_mode,
        story_type: ws.story_type,
        ip_id: ws.ip_id,
        ip_name: ws.ip_name,
        workflow_status: ws.workflow_status,
        delivery_kind: ws.delivery_kind,
    })
}

/// 列出 `projects/` 下所有有效项目并按最近更新时间降序排列。
pub fn list_projects(workspace_root: &Path) -> AppResult<Vec<ProjectOverview>> {
    let projects_root = crate::security::path_policy::checked_projects_root(workspace_root)?;
    let entries = match fs::read_dir(&projects_root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound
            && projects_root == workspace_root.join("projects") => return Ok(Vec::new()),
        Err(e) => return Err(AppError::io(format!("无法读取项目目录，请检查连接和权限（{}）", e.kind()))),
    };
    let mut list = Vec::new();
    for entry in entries {
        crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        let path = entry.map_err(|_| AppError::io("读取书架目录项失败，请刷新重试"))?.path();
        if path.is_dir() {
            if let Some(ov) = build_overview(&path) {
                list.push(ov);
            }
        }
    }
    list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.slug.cmp(&b.slug)));
    Ok(list)
}

/// 加载指定项目的完整五阶段归一化详情数据。
pub fn get_project_detail(workspace_root: &Path, slug: &str) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let story_bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let creation_profile = load_creation_profile(&proj_dir, &story_bible);
    let greenlight_session = read_json_opt(&proj_dir.join("greenlight_session.json"));
    let premise_session = read_json_opt(&proj_dir.join("premise_session.json"));
    let greenlight_card = read_json_opt(&proj_dir.join("greenlight_card.json")).or_else(|| {
        greenlight_session
            .as_ref()
            .and_then(|s| s.get("greenlight_card"))
            .filter(|v| !v.is_null())
            .cloned()
    });
    let latest_ledger = read_latest_ledger(&proj_dir);

    let mut sheet_candidates: Vec<PathBuf> = fs::read_dir(&proj_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("compiled_execution_sheet_") && n.ends_with(".md"))
        })
        .collect();
    sheet_candidates.sort();
    let compiled_intent_sheet = sheet_candidates.last().and_then(|p| fs::read_to_string(p).ok());

    let titles = collect_chapter_titles(&proj_dir);
    let chapter_index = build_chapter_index(&proj_dir, &story_bible);
    let overview = overview(&proj_dir, Some(&chapter_index)).ok_or_else(|| AppError::not_found("无法解析项目摘要"))?;
    let all_nums: Vec<_> = chapter_index.iter().map(|row| row.chapter_num).collect();
    // 超长篇（>40章，如千章连载）仅预载前20章与最新2章正文，其余章节点击时毫秒级按需读取
    let preload_nums: Vec<u32> = if all_nums.len() <= 40 {
        all_nums.clone()
    } else {
        let mut set: Vec<u32> = all_nums.iter().copied().take(20).collect();
        for tail_n in all_nums.iter().rev().take(2).rev() {
            if !set.contains(tail_n) {
                set.push(*tail_n);
            }
        }
        set
    };

    let mut chapters = Vec::new();
    let word_mode = is_word_counted_language(&creation_profile.content_language);
    for n in preload_nums {
        crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        let text = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{n:03}.md"))).unwrap_or_default();
        let char_count = if word_mode {
            text.split_whitespace().count()
        } else {
            text.chars().filter(|c| !c.is_whitespace()).count()
        };
        let eval = read_json_opt(&proj_dir.join("chapters").join(format!("ch_{n:03}_eval.json")));
        let readability = scan_readability_for_lang(&text, &story_bible, n == 1, &creation_profile.content_language);
        let title = titles.get(&n).cloned().unwrap_or_else(|| format!("第{n}章"));
        chapters.push(ChapterFull {
            chapter_num: n,
            title,
            char_count,
            text,
            eval,
            readability,
        });
    }

    let drama_dir = proj_dir.join("drama");
    let archivist_ledger = read_json_opt(&drama_dir.join("archivist_ledger.json"));
    let styled_assets = normalize_styled_assets(
        read_json_opt(&drama_dir.join("styled_assets.json")),
        &story_bible,
        greenlight_card.as_ref(),
    );
    let voice_cast = normalize_voice_cast(
        read_json_opt(&drama_dir.join("voice_casting.json")),
        &story_bible,
        Some(&styled_assets),
    );
    let drama_pack = normalize_drama_pack(read_json_opt(&drama_dir.join("drama_pack.json")));
    let music_pack = normalize_music_pack(read_json_opt(&drama_dir.join("music_pack.json")));
    let sync_status = compute_project_sync_status(&proj_dir, &styled_assets, &voice_cast);

    let clean_slug = validate_project_slug(slug)?;
    let std_export = proj_dir.join("exports").join("standard_pack");
    let ai_export = proj_dir.join("exports").join("ai_canvas");
    let aicanvas_p = ai_export.join(format!("{clean_slug}.aicanvas"));
    let aicassets_p = ai_export.join(format!("{clean_slug}.aicassets"));

    let meta_doc = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({}));
    let workspace = describe_workspace(&proj_dir, &meta_doc, &story_bible, chapter_index.len());
    Ok(ProjectDetail {
        overview,
        workspace,
        creation_profile,
        short_read: super::story_room::selected_snapshot(&proj_dir, &story_bible),
        story_bible,
        greenlight_card,
        greenlight_session,
        draft_session: crate::drama::actor_launch::latest_draft(&proj_dir).map(str::to_owned),
        pending_cast: crate::drama::actor_launch::current(&proj_dir),
        premise_session,
        latest_ledger,
        archivist_ledger,
        compiled_intent_sheet,
        chapter_index,
        chapters,
        voice_cast,
        styled_assets,
        drama_pack,
        music_pack,
        sync_status,
        standard_export_dir: std_export.is_dir().then(|| std_export.to_string_lossy().into_owned()),
        latest_canvas_project: crate::files::native_project::latest(&ai_export),
        aicanvas_archive_path: aicanvas_p.is_file().then(|| aicanvas_p.to_string_lossy().into_owned()),
        aicassets_archive_path: aicassets_p.is_file().then(|| aicassets_p.to_string_lossy().into_owned()),
    })
}
