//! 共享有声预设表加载、Fish Audio 模型白名单校验、本地 BGM 情绪库扫描与 ffmpeg 探测。

use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::saved_voices::list_saved_voices;
use crate::audiobook::sfx_matcher::scan_foley_sfx_library;
use crate::audiobook::{
    AudiobookCatalogView, BgmMoodOption, BgmTrackInfo, DoubaoVoicePreset, FishModelOption,
};
use crate::response::{AppError, AppResult};
use crate::security::audio_config::resolve_audio_creds;

const EMBEDDED_PRESETS: &str = include_str!("../../../../shared/audio_studio/voice_presets.json");
const AUDIO_EXTS: &[&str] = &["mp3", "wav", "m4a", "flac", "ogg"];

#[derive(Debug, Clone, Deserialize)]
pub struct AntiBreathRulesRaw {
    pub max_narrator_clause_chars: usize,
    #[serde(default = "default_full_sentence_chars")]
    pub full_narrator_sentence_chars: usize,
    pub banned_narrator_tags: Vec<String>,
    pub allowed_character_tags: Vec<String>,
}

fn default_full_sentence_chars() -> usize {
    68
}

#[derive(Debug, Clone, Deserialize)]
pub struct FishModelRaw {
    pub id: String,
    pub label: String,
    pub free_tier: bool,
    pub recommended: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DoubaoVoiceRaw {
    pub id: String,
    pub name: String,
    pub gender: String,
    pub role: String,
    pub tags: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BgmMoodRaw {
    pub id: String,
    pub label: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VoicePresetsFile {
    pub anti_breath_rules: AntiBreathRulesRaw,
    pub fish_audio_models: Vec<FishModelRaw>,
    pub fish_banned_voice_keywords: Vec<String>,
    #[serde(default)]
    pub sfx_banned_keywords: Vec<String>,
    pub doubao_v3_voices: Vec<DoubaoVoiceRaw>,
    pub bgm_moods: Vec<BgmMoodRaw>,
}

/// 加载 `shared/audio_studio/voice_presets.json`（工作区优先，打包环境自动回退内嵌版本）。
pub fn load_presets(workspace_root: &Path) -> VoicePresetsFile {
    let disk_path = workspace_root
        .join("shared")
        .join("audio_studio")
        .join("voice_presets.json");
    if let Ok(raw) = fs::read_to_string(&disk_path) {
        if let Ok(parsed) = serde_json::from_str::<VoicePresetsFile>(&raw) {
            return parsed;
        }
    }
    serde_json::from_str::<VoicePresetsFile>(EMBEDDED_PRESETS)
        .expect("内嵌 voice_presets.json 必须合法")
}

/// 严格白名单校验 Fish Audio model header，杜绝拼错静默回退到付费模型。
pub fn validate_fish_model(workspace_root: &Path, model: &str) -> AppResult<String> {
    let clean = model.trim();
    let presets = load_presets(workspace_root);
    let allowed: Vec<String> = presets.fish_audio_models.iter().map(|m| m.id.clone()).collect();
    if allowed.iter().any(|a| a == clean) {
        return Ok(clean.to_string());
    }
    Err(AppError::invalid(format!(
        "非法的 Fish Audio 模型 '{clean}'。为防止拼错 header 静默扣费，仅允许白名单模型：{}",
        allowed.join(", ")
    )))
}

/// 查找本机 `ffmpeg` 或 `ffprobe` 可执行文件（自动兼容 macOS Homebrew / Linux / Windows PATH）。
pub fn find_media_binary(name: &str) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = if cfg!(target_os = "windows") {
        vec![PathBuf::from(format!("{name}.exe"))]
    } else {
        vec![
            PathBuf::from(format!("/opt/homebrew/bin/{name}")),
            PathBuf::from(format!("/usr/local/bin/{name}")),
            PathBuf::from(format!("/usr/bin/{name}")),
        ]
    };

    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let full = dir.join(if cfg!(target_os = "windows") {
                format!("{name}.exe")
            } else {
                name.to_string()
            });
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

fn infer_mood(name: &str, moods: &[BgmMoodRaw]) -> String {
    let low = name.to_ascii_lowercase();
    for m in moods {
        if m.id == "none" {
            continue;
        }
        if m.keywords.iter().any(|kw| low.contains(&kw.to_ascii_lowercase())) {
            return m.id.clone();
        }
    }
    "urban_light".to_string()
}

fn collect_audio_files(dir: &Path, root: &Path, moods: &[BgmMoodRaw], out: &mut Vec<BgmTrackInfo>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for path in items {
        if path.is_dir() {
            collect_audio_files(&path, root, moods, out);
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if fname.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !AUDIO_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(fname)
            .to_string();
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mood = infer_mood(&rel, moods);
        out.push(BgmTrackInfo {
            id: rel,
            name: stem,
            path: path.to_string_lossy().into_owned(),
            mood,
            size_bytes,
        });
    }
}

/// 扫描本地零成本无版权 BGM 目录。
pub fn scan_bgm_library(workspace_root: &Path, bgm_dir: &Path) -> Vec<BgmTrackInfo> {
    if !bgm_dir.is_dir() {
        return Vec::new();
    }
    let presets = load_presets(workspace_root);
    let mut out = Vec::new();
    collect_audio_files(bgm_dir, bgm_dir, &presets.bgm_moods, &mut out);
    out
}

/// 根据情绪或用户显式选择匹配本地 BGM（严格按情绪匹配，杜绝把悬疑曲乱套到轻喜剧上）。
pub fn pick_bgm_for_mood(
    workspace_root: &Path,
    bgm_dir: &Path,
    mood: &str,
    explicit: &str,
) -> AppResult<(Option<PathBuf>, Option<String>)> {
    let val = explicit.trim();
    if val.eq_ignore_ascii_case("none") || val.eq_ignore_ascii_case("off") {
        return Ok((None, Some("用户选择纯人声无 BGM".to_string())));
    }
    if !val.is_empty() && !val.eq_ignore_ascii_case("auto") {
        let p = PathBuf::from(val);
        let resolved = if p.is_file() {
            p
        } else if bgm_dir.join(val).is_file() {
            bgm_dir.join(val)
        } else {
            return Err(AppError::not_found(format!("找不到指定的本地 BGM 文件: {val}")));
        };
        return Ok((Some(resolved), None));
    }
    if mood == "none" {
        return Ok((None, None));
    }
    let tracks = scan_bgm_library(workspace_root, bgm_dir);
    if tracks.is_empty() {
        return Ok((None, Some("本地 bgm_library/ 暂无音频，已输出纯人声+物理音效版".to_string())));
    }
    if let Some(hit) = tracks.iter().find(|t| t.mood == mood) {
        return Ok((Some(PathBuf::from(&hit.path)), None));
    }
    // 严格不跨情绪错配：例如轻喜反转章节绝不硬套上一本书的悬疑曲
    Ok((
        None,
        Some(format!(
            "本地 bgm_library/ 缺少 [{mood}] 情绪配乐，已避免错配其他题材曲目（可放入含关键词的无版权曲目或在下拉框手动指定）"
        )),
    ))
}

/// 组装供前端展示的有声工坊完整目录视图。
pub fn build_catalog_view(workspace_root: &Path) -> AudiobookCatalogView {
    let presets = load_presets(workspace_root);
    let creds = resolve_audio_creds(workspace_root);
    let ffmpeg = find_media_binary("ffmpeg");
    let ffprobe = find_media_binary("ffprobe");
    let bgm_tracks = scan_bgm_library(workspace_root, &creds.bgm_library_dir);
    let sfx_entries = scan_foley_sfx_library(workspace_root, &creds.sfx_library_dir);

    AudiobookCatalogView {
        ffmpeg_available: ffmpeg.is_some() && ffprobe.is_some(),
        ffmpeg_path: ffmpeg
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        bgm_library_dir: creds.bgm_library_dir.to_string_lossy().into_owned(),
        bgm_tracks,
        bgm_moods: presets
            .bgm_moods
            .into_iter()
            .map(|m| BgmMoodOption {
                id: m.id,
                label: m.label,
                keywords: m.keywords,
            })
            .collect(),
        sfx_library_dir: creds.sfx_library_dir.to_string_lossy().into_owned(),
        sfx_file_count: sfx_entries.len(),
        sfx_names: sfx_entries.iter().map(|e| e.name.clone()).collect(),
        doubao_voices: presets
            .doubao_v3_voices
            .into_iter()
            .map(|v| DoubaoVoicePreset {
                id: v.id,
                name: v.name,
                gender: v.gender,
                role: v.role,
                tags: v.tags,
                description: v.description,
            })
            .collect(),
        fish_models: presets
            .fish_audio_models
            .into_iter()
            .map(|m| FishModelOption {
                id: m.id,
                label: m.label,
                free_tier: m.free_tier,
                recommended: m.recommended,
            })
            .collect(),
        saved_voices: list_saved_voices(workspace_root),
    }
}
