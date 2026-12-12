//! 全局「★ 我的自建音色库（Custom Voice Library）」持久化与试听管理。
//!
//! 支持三种用户自建音色来源，跨所有作品共享复用：
//! 1. `minimax_design`: 在线捏音色（Voice Design）抽卡满意后直接入库，并保存试听音频；
//! 2. `cloned_id`: 登记用户在字节火山引擎（如 `S_xxx`）或 MiniMax 后台复刻/自建的音色 ID；
//! 3. `local_ref`: 直接导入本地 `.mp3/.wav/.m4a` 干声小样创建零样本参考音色。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::io::{Read, Write};
use crate::security::path_policy::checked_projects_root;

use crate::drama::voice_actions::VoicePreviewResult;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::{AppError, AppResult};

const MAX_CUSTOM_AUDIO_BYTES: usize = 25 * 1024 * 1024;

/// 单条用户自建音色记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomVoiceEntry {
    pub id: String,
    pub label: String,
    /// `"doubao"` | `"minimax"` | `"local_ref"` | `"custom"`
    pub provider: String,
    pub voice_id: String,
    pub language_or_dialect: String,
    pub gender: String,
    pub design_prompt: String,
    pub preview_audio_rel: Option<String>,
    pub created_at: String,
}

/// 新增或更新自建音色的前端输入参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCustomVoiceInput {
    pub label: String,
    pub provider: String,
    pub voice_id: String,
    pub language_or_dialect: String,
    pub gender: Option<String>,
    pub design_prompt: Option<String>,
    pub file_name: Option<String>,
    pub base64_audio: Option<String>,
}

const MEDIA: &str = ".custom_voices_media";
const REGISTRY: &str = ".custom_voices.json";

fn plain(path: &Path, directory: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    if directory { meta.is_dir() } else { meta.is_file() }
}

pub(crate) fn sample_path(root: &Path, rel: &str) -> Option<PathBuf> {
    let name = rel.strip_prefix(".custom_voices_media/")?;
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) { return None; }
    let dir = root.join(MEDIA);
    let file = dir.join(name);
    (plain(&dir, true) && plain(&file, false)).then_some(file)
}

fn read_registry(root: &Path) -> AppResult<Vec<CustomVoiceEntry>> {
    let path = root.join(REGISTRY);
    if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(Vec::new());
    }
    if !plain(&path, false) { return Err(AppError::io("自建音色目录不可读")); }
    #[derive(Deserialize)]
    struct Registry { voices: Vec<CustomVoiceEntry> }
    let file = fs::File::open(path).map_err(|_| AppError::io("无法读取自建音色清单"))?;
    serde_json::from_reader::<_, Registry>(std::io::BufReader::new(file))
        .map(|r| r.voices)
        .map_err(|_| AppError::io("音色清单损坏，已保留原文件"))
}

/// 读取用户全局自建音色列表。
pub fn list_custom_voices(workspace_root: &Path) -> AppResult<Vec<CustomVoiceEntry>> {
    read_registry(&checked_projects_root(workspace_root)?)
}

/// 保存一条自建音色（支持附带在线捏音色试听流或本地上传 `.mp3/.wav/.m4a`）。
pub fn save_custom_voice(
    workspace_root: &Path,
    input: SaveCustomVoiceInput,
) -> AppResult<Vec<CustomVoiceEntry>> {
    let clean_label = input.label.trim();
    if clean_label.is_empty() {
        return Err(AppError::invalid("请填写自建音色名称（如：关山海-东北烟嗓）"));
    }

    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1);
    let entry_id = format!("cv-{ts_ms}");

    let root = checked_projects_root(workspace_root)?;
    let mut list = read_registry(&root)?;
    let mut preview_rel: Option<String> = None;
    if let Some(raw_b64) = input.base64_audio.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let fname = input.file_name.as_deref().unwrap_or("sample.mp3").to_ascii_lowercase();
        let ext = if fname.ends_with(".wav") {
            "wav"
        } else if fname.ends_with(".m4a") {
            "m4a"
        } else {
            "mp3"
        };
        let payload = raw_b64.split_once(',').map(|(_, b)| b).unwrap_or(raw_b64).trim();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .map_err(|e| AppError::invalid(format!("自建音色音频解码失败: {e}")))?;
        if bytes.is_empty() || bytes.len() > MAX_CUSTOM_AUDIO_BYTES {
            return Err(AppError::invalid("音频文件为空或超过 25MB 限制"));
        }
        let dir = root.join(MEDIA);
        fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
        let saved_name = format!("{entry_id}.{ext}");
        if !plain(&dir, true) { return Err(AppError::io("音色目录已变化")); }
        let mut file = fs::File::create_new(dir.join(&saved_name)).map_err(|_| AppError::io("无法独占创建音频文件"))?;
        file.write_all(&bytes).and_then(|_| file.sync_all()).map_err(|_| AppError::io("试听文件未完整写入"))?;
        preview_rel = Some(format!(".custom_voices_media/{saved_name}"));
    }

    let effective_vid = if input.voice_id.trim().is_empty() {
        format!("local:{entry_id}")
    } else {
        input.voice_id.trim().to_string()
    };

    let new_entry = CustomVoiceEntry {
        id: entry_id,
        label: if clean_label.starts_with('★') {
            clean_label.to_string()
        } else {
            format!("★ {clean_label}")
        },
        provider: input.provider.trim().to_string(),
        voice_id: effective_vid,
        language_or_dialect: if input.language_or_dialect.trim().is_empty() {
            "中文·普通话".into()
        } else {
            input.language_or_dialect.trim().to_string()
        },
        gender: input.gender.unwrap_or_else(|| "neutral".into()),
        design_prompt: input.design_prompt.unwrap_or_default().trim().to_string(),
        preview_audio_rel: preview_rel,
        created_at: utc_now_iso(),
    };

    // 若同一个 voice_id 已存在则原地更新，否则置顶插入
    if let Some(existing) = list.iter_mut().find(|v| v.voice_id == new_entry.voice_id) {
        *existing = new_entry;
    } else {
        list.insert(0, new_entry);
    }

    if checked_projects_root(workspace_root)? != root { return Err(AppError::io("项目目录已切换")); }
    atomic_write_json(
        &root.join(REGISTRY),
        &json!({ "updated_at": utc_now_iso(), "voices": list }),
    )?;
    Ok(list)
}

/// 从全局自建音色库删除指定条目。
pub fn delete_custom_voice(
    workspace_root: &Path,
    custom_id: &str,
) -> AppResult<Vec<CustomVoiceEntry>> {
    let root = checked_projects_root(workspace_root)?;
    let mut list = read_registry(&root)?;
    if let Some(pos) = list.iter().position(|v| v.id == custom_id) {
        let removed = list.remove(pos);
        if checked_projects_root(workspace_root)? != root { return Err(AppError::io("项目目录已切换")); }
        atomic_write_json(&root.join(REGISTRY), &json!({ "updated_at": utc_now_iso(), "voices": list }))?;
        if let Some(rel) = removed.preview_audio_rel {
            let owned = ["mp3", "wav", "m4a"].iter().any(|ext| rel == format!("{MEDIA}/{custom_id}.{ext}"));
            if owned && !list.iter().any(|v| v.preview_audio_rel.as_ref() == Some(&rel)) {
                if let Some(path) = sample_path(&root, &rel) { let _ = fs::remove_file(path); }
            }
        }
    }
    Ok(list)
}

/// 播放自建音色库中保存的本地/抽卡音频小样。
pub fn preview_custom_voice_sample(
    workspace_root: &Path,
    custom_id: &str,
) -> AppResult<VoicePreviewResult> {
    let root = checked_projects_root(workspace_root)?;
    let list = read_registry(&root)?;
    let entry = list
        .into_iter()
        .find(|v| v.id == custom_id || v.voice_id == custom_id)
        .ok_or_else(|| AppError::not_found("未找到该自建音色条目"))?;

    if let Some(rel) = &entry.preview_audio_rel {
        if let Some(path) = sample_path(&root, rel) {
            let file = fs::File::open(path).map_err(|_| AppError::io("无法打开音色小样"))?;
            let mut bytes = Vec::new();
            crate::file_job::Meter(file).take(MAX_CUSTOM_AUDIO_BYTES as u64 + 1)
                .read_to_end(&mut bytes).map_err(|_| AppError::io("无法读取音色小样"))?;
            if bytes.len() > MAX_CUSTOM_AUDIO_BYTES { return Err(AppError::invalid("音色小样超过 25MB")); }
            let mime = if rel.ends_with(".wav") {
                "audio/wav"
            } else if rel.ends_with(".m4a") {
                "audio/mp4"
            } else {
                "audio/mpeg"
            };
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            return Ok(VoicePreviewResult {
                character_name: entry.label,
                voice_id: entry.voice_id,
                sample_line: entry.design_prompt,
                audio_data_url: Some(format!("data:{mime};base64,{b64}")),
                fallback_notice: None,
            });
        }
    }

    Ok(VoicePreviewResult {
        character_name: entry.label,
        voice_id: entry.voice_id,
        sample_line: entry.design_prompt,
        audio_data_url: None,
        fallback_notice: Some("该自建音色为外部平台克隆 ID（未附带本地音频小样），已可直接绑定角色并在试音栏调用网关合成。".into()),
    })
}
