//! 有声读物本地原子存储层 —— 剧本/配音表读写、列表扫描与沙箱音频安全读取。

use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::anti_breath::enforce_anti_breath_rules;
use crate::audiobook::{
    AudiobookEpisodeSummary, AudiobookMixConfig, AudiobookRenderReceipt, AudiobookScript,
    AudiobookWorkspaceBundle, VoiceCastEntry,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

pub fn episode_dir(proj_dir: &Path, chapter_num: u32) -> PathBuf {
    proj_dir.join("audiobooks").join(format!("ch_{chapter_num:03}"))
}

pub fn clip_cache_name(provider: &str, model: &str, voice_id: &str, tts_text: &str) -> String {
    let mut h = Sha256::new();
    h.update(provider.as_bytes());
    h.update(b"|");
    h.update(model.as_bytes());
    h.update(b"|");
    h.update(voice_id.as_bytes());
    h.update(b"|");
    h.update(tts_text.as_bytes());
    let hex: String = h.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("clip_{hex}.mp3")
}

pub fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    let body = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::io(format!("JSON 序列化失败: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, body).map_err(|e| AppError::io(e.to_string()))?;
    fs::rename(&tmp, path).map_err(|e| AppError::io(e.to_string()))
}

/// 读取指定章节已保存的有声剧本与配音工作区（若尚未编译返回 None）。
pub fn load_episode_workspace(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
) -> AppResult<Option<AudiobookWorkspaceBundle>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ep_dir = episode_dir(&proj_dir, chapter_num);
    let script_path = ep_dir.join("script.json");
    if !script_path.is_file() {
        return Ok(None);
    }
    let script: AudiobookScript = serde_json::from_str(
        &fs::read_to_string(&script_path).map_err(|e| AppError::io(e.to_string()))?,
    )
    .map_err(|e| AppError::io(format!("解析有声剧本失败: {e}")))?;
    let cast: HashMap<String, VoiceCastEntry> = fs::read_to_string(ep_dir.join("cast.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mix_config: AudiobookMixConfig = fs::read_to_string(ep_dir.join("mix_config.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(Some(AudiobookWorkspaceBundle {
        script,
        cast,
        mix_config,
        episode_dir: ep_dir.to_string_lossy().into_owned(),
    }))
}

/// 保存用户在前端界面修改的剧本、音色分配或混音参数（自动重新执行去重呼吸防线）。
pub fn save_episode_workspace(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    script: AudiobookScript,
    cast: HashMap<String, VoiceCastEntry>,
    mix_config: AudiobookMixConfig,
) -> AppResult<AudiobookWorkspaceBundle> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ep_dir = episode_dir(&proj_dir, chapter_num);
    let clean_script = enforce_anti_breath_rules(workspace_root, script);
    write_json_atomic(&ep_dir.join("script.json"), &clean_script)?;
    write_json_atomic(&ep_dir.join("cast.json"), &cast)?;
    write_json_atomic(&ep_dir.join("mix_config.json"), &mix_config)?;
    Ok(AudiobookWorkspaceBundle {
        script: clean_script,
        cast,
        mix_config,
        episode_dir: ep_dir.to_string_lossy().into_owned(),
    })
}

/// 列出该项目所有已编译或已渲染的有声读物章节。
pub fn list_project_audiobooks(workspace_root: &Path, slug: &str) -> AppResult<Vec<AudiobookEpisodeSummary>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let root = proj_dir.join("audiobooks");
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(&root)
        .map_err(|e| AppError::io(e.to_string()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();

    let mut out = Vec::new();
    for dir in dirs {
        let receipt: Option<AudiobookRenderReceipt> = fs::read_to_string(dir.join("receipt.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok());
        let script: Option<AudiobookScript> = fs::read_to_string(dir.join("script.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok());
        let ch_num = receipt
            .as_ref()
            .map(|r| r.chapter_num)
            .or_else(|| script.as_ref().map(|s| s.chapter_num))
            .unwrap_or(0);
        if ch_num == 0 {
            continue;
        }
        let mp3_path = receipt.as_ref().map(|r| r.output_mp3.clone());
        let has_mp3 = mp3_path.as_deref().is_some_and(|p| Path::new(p).is_file());
        let qa_score = receipt
            .as_ref()
            .and_then(|r| r.qa_report.as_ref())
            .and_then(|q| q.round2_score.or(q.round1_score));
        out.push(AudiobookEpisodeSummary {
            chapter_num: ch_num,
            title: receipt
                .as_ref()
                .map(|r| r.title.clone())
                .or_else(|| script.as_ref().map(|s| s.title.clone()))
                .unwrap_or_else(|| format!("第 {ch_num} 章")),
            provider: receipt.as_ref().map(|r| r.provider.clone()),
            duration_sec: receipt.as_ref().map(|r| r.duration_sec),
            output_mp3: mp3_path,
            rendered_at: receipt.as_ref().map(|r| r.rendered_at.clone()),
            has_script: dir.join("script.json").is_file(),
            has_mp3,
            qa_score,
        });
    }
    Ok(out)
}

/// 安全读取项目沙箱内已渲染的 `.mp3` 为浏览器 `<audio>` 可直接播放的 `data:audio/mpeg;base64,...`。
pub fn read_audiobook_mp3_data_uri(workspace_root: &Path, slug: &str, raw_path: &str) -> AppResult<String> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let canon_root = fs::canonicalize(proj_dir.join("audiobooks"))
        .map_err(|_| AppError::not_found("该项目尚未生成任何有声读物音频"))?;
    let canon_file = fs::canonicalize(Path::new(raw_path.trim()))
        .map_err(|_| AppError::not_found("找不到目标音频文件"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err(AppError::invalid("安全策略拦截：仅允许播放当前项目 audiobooks 目录内的音频"));
    }
    let bytes = fs::read(&canon_file).map_err(|e| AppError::io(format!("读取音频失败: {e}")))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:audio/mpeg;base64,{b64}"))
}
