//! 标准通用创作交付包导出器 —— 面向不用 AI-Canvas（如即梦/可灵网页版 + 剪映后期）的松耦合独立目录。
//!
//! 生成 `projects/<slug>/exports/standard_pack/` 四大松耦合文件夹：
//! - `01_小说原稿与章节简要/`（全本合集 + 单章 MD + 《全书章节目录与剧情简要总表.md》）；
//! - `02_分集音画同步剧本与分镜/`（可直接复制粘贴生成音画同步视频的纯净分镜词 + CSV 总表）；
//! - `03_设定与角色参考声纹库/`（人物/场景/独立道具提示词 + 角色多语种/方言声纹 `.mp3/.wav` 独立音频）；
//! - `04_后期BGM与剪映卡点时间建议单/`（独立配乐词曲单 + 每集《秒数+台词双锚点后期配乐指南.md》，随时可换自有音乐）。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::drama::custom_voices::list_custom_voices;
use super::verified_output::copy_verified;
use super::archive_media::{entries, inside};
use crate::drama::normalizer::{
    normalize_drama_pack, normalize_music_pack, normalize_styled_assets, normalize_voice_cast,
};
use crate::drama::shotlist_postprocess::hydrate_voice_cast_from_disk;
use crate::novel::chapter_index::chapter_index_from_text;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, manuscript_for_export,
    read_json_opt, rebuild_manuscripts,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{resolve_project_dir, validate_project_slug};

/// 通用导出选项（允许用户按需勾选导出模块）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralExportOptions {
    pub include_novel: bool,
    pub include_scripts: bool,
    pub include_settings_and_audio: bool,
}

impl Default for GeneralExportOptions {
    fn default() -> Self {
        Self {
            include_novel: true,
            include_scripts: true,
            include_settings_and_audio: true,
        }
    }
}

/// 通用创作材料导出回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralExportReceipt {
    pub slug: String,
    pub output_dir: String,
    pub exported_files_count: usize,
    pub copied_voice_files_count: usize,
}

fn render_bgm_cue_markdown(series_title: &str, dp: &Value) -> String {
    let mut md = format!(
        "# 《{series_title}》后期独立 BGM 配乐与剪映卡点时间建议总单\n\n\
> **松耦合使用说明**：所有视频分镜已默认开启 `无BGM` 锁。你在剪映 / Premiere 中可将本项目的 AI 原创纯音乐（或你自己喜欢的任意本地音乐）铺在最底层音乐轨，参照下方 **「预计秒数 + 对应镜头台词」双锚点** 快速卡点。\n\n"
    );
    if let Some(eps) = dp.get("episodes").and_then(Value::as_array) {
        for ep in eps {
            let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(1);
            let title = ep.get("title").and_then(Value::as_str).unwrap_or("分集");
            let mood = ep
                .pointer("/bgm_cue_sheet/recommended_mood")
                .and_then(Value::as_str)
                .unwrap_or("贴合剧情基调纯器乐（可自由替换任意曲目）");
            let duck = ep
                .pointer("/bgm_cue_sheet/ducking_db")
                .and_then(Value::as_i64)
                .unwrap_or(-16);
            md.push_str(&format!(
                "## EP{ep_num:03} 《{title}》\n- **推荐配乐氛围**：{mood}\n- **人声对白闪避建议**：`{duck}dB`（剪映选中音乐轨 → 开启「智能闪避」即可一键完成）\n\n| 预计时间点 | 对应镜头 | 画面/台词对位锚点 | 配乐处理建议 | 剪辑实操备注 |\n|---|---|---|---|---|\n"
            ));
            if let Some(cues) = ep.pointer("/bgm_cue_sheet/cues").and_then(Value::as_array) {
                for c in cues {
                    let tr = c.get("time_range").and_then(Value::as_str).unwrap_or("-");
                    let bid = c.get("block_id").and_then(Value::as_str).unwrap_or("-");
                    let quote = c.get("anchor_quote").and_then(Value::as_str).unwrap_or("-").replace('|', "｜");
                    let act = c.get("action").and_then(Value::as_str).unwrap_or("-");
                    let note = c.get("note").and_then(Value::as_str).unwrap_or("-").replace('|', "｜");
                    md.push_str(&format!("| `{tr}` | `{bid}` | {quote} | **{act}** | {note} |\n"));
                }
            }
            md.push('\n');
        }
    }
    md
}

/// 导出独立通用的小说、音画同步分镜、角色参考声纹与后期独立 BGM 剪辑指南包。
pub fn export_general_standard_pack(
    workspace_root: &Path,
    slug: &str,
    options: GeneralExportOptions,
) -> AppResult<GeneralExportReceipt> {
    let clean_slug = validate_project_slug(slug)?;
    let proj_dir = resolve_project_dir(workspace_root, &clean_slug, true)?;
    let mut chapters = Vec::new();
    let manuscript = if options.include_novel {
        manuscript_for_export(&proj_dir, |n, text| chapters.push((n, text)))?
    } else {
        rebuild_manuscripts(&proj_dir)?;
        None
    };

    crate::file_job::commit().map_err(AppError::io)?;
    let out_root = proj_dir.join("exports").join("standard_pack");
    fs::create_dir_all(&out_root).map_err(|e| AppError::io(e.to_string()))?;

    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let series_title = bible.get("series_title").and_then(Value::as_str).unwrap_or(&clean_slug);
    let mut files_count = 0usize;
    let mut voice_count = 0usize;

    if options.include_novel {
        let novel_dir = out_root.join("01_小说原稿与章节简要");
        fs::create_dir_all(&novel_dir).map_err(|e| AppError::io(e.to_string()))?;
        if let Some(full_txt) = manuscript {
            atomic_write_text(&novel_dir.join(format!("《{series_title}》全本合集.txt")), &full_txt)?;
            atomic_write_text(&novel_dir.join(format!("《{series_title}》全本合集.md")), &full_txt)?;
            files_count += 2; crate::file_job::checkpoint(0, 2).map_err(AppError::io)?;
        }
        let ch_index = chapter_index_from_text(&proj_dir, &bible, chapters.iter().map(|(n, text)| (*n, text)));
        let mut index_md = format!("# 《{series_title}》章节目录与剧情简要总览\n\n");
        for item in &ch_index {
            index_md.push_str(&format!(
                "### 第 {:03} 章 《{}》（{} 字）\n- **剧情简要**：{}\n",
                item.chapter_num, item.title, item.char_count, item.synopsis
            ));
            if !item.hook_note.is_empty() {
                index_md.push_str(&format!("- **章末钩子**：{}\n", item.hook_note));
            }
            index_md.push('\n');
        }
        atomic_write_text(&novel_dir.join("00_章节目录与剧情简要总览.md"), &index_md)?;
        files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;

        for ((n, text), item) in chapters.into_iter().zip(ch_index) {
            atomic_write_text(&novel_dir.join(format!("CH{n:03}_{}.md", item.title)), &text)?;
            files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        }
    }

    let drama_dir = proj_dir.join("drama");
    let normalized_dp = normalize_drama_pack(read_json_opt(&drama_dir.join("drama_pack.json")));
    if options.include_scripts {
        files_count += write_script_files(&out_root, normalized_dp.as_ref())?;
    }

    if options.include_settings_and_audio {
        let asset_dir = out_root.join("03_设定与角色参考声纹库");
        let voices_out = asset_dir.join("voices");
        let bgm_dir = out_root.join("04_后期BGM与剪映卡点时间建议单");
        fs::create_dir_all(&voices_out).map_err(|e| AppError::io(e.to_string()))?;
        fs::create_dir_all(&bgm_dir).map_err(|e| AppError::io(e.to_string()))?;

        let credits = crate::drama::casting::read(&drama_dir)?;
        let sheet = asset_dir.join("演员表.txt");
        if !credits.is_empty() || (drama_dir.join("casting.json").is_file() && sheet.is_file()) {
            let lines = credits.values().map(|b| format!("{} 饰 {}", b.stage_name, b.role_name)).collect::<Vec<_>>();
            atomic_write_text(&sheet, &lines.join("\n"))?;
            files_count += 1;
        }
        let styled = normalize_styled_assets(read_json_opt(&drama_dir.join("styled_assets.json")), &bible, None);
        let mut voice_cast = normalize_voice_cast(read_json_opt(&drama_dir.join("voice_casting.json")), &bible, Some(&styled));
        hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast);
        let music_pack = normalize_music_pack(crate::drama::story_score::for_use(&proj_dir));
        let custom_voices = list_custom_voices(workspace_root).unwrap_or_default();

        atomic_write_json(&asset_dir.join("故事圣经与规则.json"), &bible)?;
        atomic_write_json(&asset_dir.join("角色场景独立道具造型表.json"), &styled)?;
        atomic_write_json(&asset_dir.join("角色多语种方言音色与抽卡词表.json"), &voice_cast)?;
        files_count += 3; crate::file_job::checkpoint(0, 3).map_err(AppError::io)?;

        if let Some(ref mp) = music_pack {
            atomic_write_json(&bgm_dir.join("BGM双方向独立配乐词曲单.json"), mp)?;
            files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        }
        if let Some(ref dp) = normalized_dp {
            let cue_md = render_bgm_cue_markdown(series_title, dp);
            atomic_write_text(&bgm_dir.join("后期BGM配乐与剪映卡点时间建议总单.md"), &cue_md)?;
            files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        }

        if let Some(chars) = voice_cast.get("characters").and_then(Value::as_array) {
            for ch in chars {
                let cid = ch.get("character_id").and_then(Value::as_str).unwrap_or("char");
                let cname = ch.get("name").and_then(Value::as_str).unwrap_or("角色");
                if let Some(rel) = ch.pointer("/local_reference_audio/rel_path").and_then(Value::as_str) {
                    if let Some(src) = inside(&proj_dir, &proj_dir.join(rel))?.filter(|p| p.is_file()) {
                        let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("mp3");
                        copy_verified(&src, &voices_out, Path::new(&format!("{cid}_{cname}_参考声纹.{ext}")))?;
                        voice_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
                    }
                } else if let Some(vid) = ch.pointer("/minimax_speech_2_8/voice_id").and_then(Value::as_str) {
                    if let Some(cv) = custom_voices.iter().find(|v| v.voice_id == vid) {
                        if let Some(ref rel) = cv.preview_audio_rel {
                            let root = crate::security::path_policy::checked_projects_root(workspace_root)?;
                            if let Some(src) = crate::drama::custom_voices::sample_path(&root, rel) {
                                let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("mp3");
                                copy_verified(&src, &voices_out, Path::new(&format!("{cid}_{cname}_自建声纹.{ext}")))?;
                                voice_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
                            }
                        }
                    }
                }
            }
        }

        let music = super::project_archive::load_generated_music_files(&proj_dir)?;
        let mut current_music = Vec::new();
        if !music.is_empty() {
            let dst = bgm_dir.join("music");
            fs::create_dir_all(&dst).map_err(|_| AppError::io("无法初始化音乐目录"))?;
            for (file, _, source) in music {
                let target = dst.join(&file);
                let (pending, writer) = super::verified_output::PendingFile::open(&target)?;
                let digest = source.sha256().to_owned();
                super::archive_media::Payload::Media(source).write_native(writer)?;
                let staged = super::archive_media::MediaSource::plan(&proj_dir, pending.staged_path()?, 50 * 1024 * 1024)?;
                if staged.as_ref().map(|s| s.sha256()) != Some(digest.as_str()) {
                    return Err(AppError::io("交付音乐写入后校验失败"));
                }
                pending.replace(&target)?;
                current_music.push(serde_json::json!({"file":format!("music/{file}"),"sha256":digest}));
                files_count += 1;
            }
        }
        // 通用目录为增量导出，保留用户已有文件，清单只列本次交付。
        atomic_write_json(&bgm_dir.join("本次音乐交付.json"), &Value::Array(current_music))?;
        for (src, dst, allowed) in [
            (drama_dir.join("reference_images"), asset_dir.join("reference_images"), ["png","jpg","jpeg","webp"]),
        ] {
            let Some(items) = entries(&proj_dir, &src)? else { continue };
            let mut created = false;
            for item in items {
                let entry = item.map_err(|_| AppError::io("无法完整列出媒体文件"))?;
                let path = entry.path();
                let ext = path.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
                if !allowed.contains(&ext.as_str()) { continue; }
                let kind = entry.file_type().map_err(|_| AppError::io("无法核对媒体文件"))?;
                if !kind.is_file() { continue; }
                if !created {
                    fs::create_dir_all(&dst).map_err(|_| AppError::io("无法初始化媒体目录"))?;
                    created = true;
                }
                copy_verified(&path, &dst, Path::new(&entry.file_name()))?;
                files_count += 1;
                crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
            }
        }
    }

    Ok(GeneralExportReceipt {
        slug: clean_slug,
        output_dir: out_root.to_string_lossy().into_owned(),
        exported_files_count: files_count,
        copied_voice_files_count: voice_count,
    })
}


/// 两种来源只共享交付格式。短片从选稿快照进入此处，无需读取或重建章节。
pub(super) fn write_script_files(out_root: &Path, normalized_dp: Option<&Value>) -> AppResult<usize> {
    let mut files_count = 0;
    let script_dir = out_root.join("02_分集音画同步剧本与分镜");
    fs::create_dir_all(&script_dir).map_err(|e| AppError::io(e.to_string()))?;
    if let Some(dp) = normalized_dp {
        atomic_write_json(&script_dir.join("分镜与剧本总包.json"), dp)?;
        files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
        let mut csv_lines = vec!["集数,片段序号,时长(秒),画幅,对白模式,核心画面摘要,音画同步生成提示词".to_string()];
        if let Some(eps) = dp.get("episodes").and_then(Value::as_array) {
            for ep in eps {
                let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(1);
                let ep_title = ep.get("title").and_then(Value::as_str).unwrap_or("分集");
                let ep_title: String = ep_title.chars().filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c)).take(80).collect();
                let ep_mode = ep.get("dialogue_mode").and_then(Value::as_str).unwrap_or("audio_video_sync");
                let ep_script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("");
                atomic_write_text(&script_dir.join(format!("EP{ep_num:03}_{ep_title}.txt")), ep_script)?;
                files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
                if let Some(blocks) = ep.get("video_15s_blocks").and_then(Value::as_array) {
                    for (b_idx, blk) in blocks.iter().enumerate() {
                        let dur = blk.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
                        let ratio = blk.get("aspect_ratio").and_then(Value::as_str).unwrap_or("9:16");
                        let sum = blk.get("beat_summary").or_else(|| blk.get("summary")).and_then(Value::as_str).unwrap_or("").replace('"', "''");
                        let pr = blk.get("prompt").or_else(|| blk.get("video_prompt_15s")).and_then(Value::as_str).unwrap_or("").replace('\n', " ").replace('"', "''");
                        csv_lines.push(format!("EP{ep_num:03},{},{dur},{ratio},{ep_mode},\"{sum}\",\"{pr}\"", b_idx + 1));
                    }
                }
            }
        }
        atomic_write_text(&script_dir.join("音画同步分镜总表.csv"), &format!("{}\n", csv_lines.join("\n")))?;
        files_count += 1; crate::file_job::checkpoint(0, 1).map_err(AppError::io)?;
    }
    Ok(files_count)
}
