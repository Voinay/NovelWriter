//! 全局「★ 我的自建音色库（Custom Voice Library）」持久化与试听管理。
//!
//! 支持三种用户自建音色来源，跨所有作品共享复用：
//! 1. `minimax_design`: 在线捏音色（Voice Design）抽卡满意后直接入库，并保存试听音频；
//! 2. `cloned_id`: 登记用户在字节火山引擎（如 `S_xxx`）或 MiniMax 后台复刻/自建的音色 ID；
//! 3. `local_ref`: 直接导入本地 `.mp3/.wav/.m4a` 干声小样创建零样本参考音色。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::drama::voice_actions::VoicePreviewResult;
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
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

fn registry_path(workspace_root: &Path) -> std::path::PathBuf {
    crate::security::path_policy::resolve_projects_root(workspace_root).join(".custom_voices.json")
}

fn media_dir(workspace_root: &Path) -> std::path::PathBuf {
    crate::security::path_policy::resolve_projects_root(workspace_root).join(".custom_voices_media")
}

/// 读取用户全局自建音色列表。
pub fn list_custom_voices(workspace_root: &Path) -> AppResult<Vec<CustomVoiceEntry>> {
    let path = registry_path(workspace_root);
    let Some(doc) = read_json_opt(&path) else {
        return Ok(Vec::new());
    };
    let arr = doc
        .get("voices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in arr {
        if let Ok(parsed) = serde_json::from_value::<CustomVoiceEntry>(item) {
            out.push(parsed);
        }
    }
    Ok(out)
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
        let dir = media_dir(workspace_root);
        fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
        let saved_name = format!("{entry_id}.{ext}");
        fs::write(dir.join(&saved_name), &bytes).map_err(|e| AppError::io(e.to_string()))?;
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

    let mut list = list_custom_voices(workspace_root)?;
    // 若同一个 voice_id 已存在则原地更新，否则置顶插入
    if let Some(existing) = list.iter_mut().find(|v| v.voice_id == new_entry.voice_id) {
        *existing = new_entry;
    } else {
        list.insert(0, new_entry);
    }

    atomic_write_json(
        &registry_path(workspace_root),
        &json!({ "updated_at": utc_now_iso(), "voices": list }),
    )?;
    Ok(list)
}

/// 从全局自建音色库删除指定条目。
pub fn delete_custom_voice(
    workspace_root: &Path,
    custom_id: &str,
) -> AppResult<Vec<CustomVoiceEntry>> {
    let mut list = list_custom_voices(workspace_root)?;
    if let Some(pos) = list.iter().position(|v| v.id == custom_id) {
        let removed = list.remove(pos);
        if let Some(rel) = removed.preview_audio_rel {
            let full = workspace_root.join("projects").join(rel);
            let _ = fs::remove_file(full);
        }
        atomic_write_json(
            &registry_path(workspace_root),
            &json!({ "updated_at": utc_now_iso(), "voices": list }),
        )?;
    }
    Ok(list)
}

/// 播放自建音色库中保存的本地/抽卡音频小样。
pub fn preview_custom_voice_sample(
    workspace_root: &Path,
    custom_id: &str,
) -> AppResult<VoicePreviewResult> {
    let list = list_custom_voices(workspace_root)?;
    let entry = list
        .into_iter()
        .find(|v| v.id == custom_id || v.voice_id == custom_id)
        .ok_or_else(|| AppError::not_found("未找到该自建音色条目"))?;

    if let Some(rel) = &entry.preview_audio_rel {
        let full = workspace_root.join("projects").join(rel);
        if let Ok(bytes) = fs::read(&full) {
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
