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

// 仅保留列表字段。有效回执已经包含标题和章号，剧本只需确认存在性。
fn episode_summary(dir: &Path) -> Option<AudiobookEpisodeSummary> {
    use crate::display_cache::DisplayCache;
    use std::sync::LazyLock;
    static CACHE: LazyLock<DisplayCache<AudiobookEpisodeSummary>> =
        LazyLock::new(|| DisplayCache::new(4096));
    let compact = |s: &AudiobookEpisodeSummary| {
        s.title.len() <= 1024 && s.output_mp3.as_ref().is_none_or(|p| p.len() <= 4096)
            && s.provider.as_ref().is_none_or(|p| p.len() <= 128)
            && s.rendered_at.as_ref().is_none_or(|t| t.len() <= 128)
    };
    let script = dir.join("script.json");
    let mut row = CACHE.get(dir.join("receipt.json"), compact, |raw| {
        let r: AudiobookRenderReceipt = serde_json::from_str(raw).ok()?;
        Some(AudiobookEpisodeSummary {
            chapter_num: r.chapter_num, title: r.title, provider: Some(r.provider),
            duration_sec: Some(r.duration_sec), output_mp3: Some(r.output_mp3),
            rendered_at: Some(r.rendered_at), has_script: false, has_mp3: false,
            qa_score: r.qa_report.and_then(|q| q.round2_score.or(q.round1_score)),
        })
    }).or_else(|| CACHE.get(script.clone(), compact, |raw| {
        let s: AudiobookScript = serde_json::from_str(raw).ok()?;
        Some(AudiobookEpisodeSummary {
            chapter_num: s.chapter_num, title: s.title, provider: None,
            duration_sec: None, output_mp3: None, rendered_at: None,
            has_script: false, has_mp3: false, qa_score: None,
        })
    }))?;
    row.has_script = script.is_file();
    row.has_mp3 = row.output_mp3.as_deref().is_some_and(|p| Path::new(p).is_file());
    (row.chapter_num != 0).then_some(row)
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

    Ok(dirs.iter().filter_map(|dir| episode_summary(dir)).collect())
}

/// 安全读取项目沙箱内已渲染的 `.mp3` 为浏览器 `<audio>` 可直接播放的 `data:audio/mpeg;base64,...`。
pub fn read_audiobook_mp3_data_uri(workspace_root: &Path, slug: &str, raw_path: &str) -> AppResult<String> {
    use std::io::Read;
    let path = super::playback::path(workspace_root,slug,raw_path)?;
    let file = fs::File::open(path).map_err(|e|AppError::io(e.to_string()))?;
    let mut bytes = Vec::new();
    const MAX: usize = 4 * 1024 * 1024;
    crate::file_job::Meter(file).take(MAX as u64 + 1).read_to_end(&mut bytes).map_err(|e|AppError::io(e.to_string()))?;
    if bytes.len() > MAX { return Err(AppError::invalid("请使用分段试听播放长音频")); }
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:audio/mpeg;base64,{b64}"))
}
