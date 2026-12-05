//! 跨项目永久收藏的自定义有声音色库（Fish / 豆包 / 百炼 / 自定义）+ Fish ID 自动查名 + BGM/主题曲导入。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::FishVoiceOption;
use crate::response::{AppError, AppResult};
use crate::security::audio_config::ResolvedAudioCreds;
use crate::security::role_config::build_routed_http_client;

const SAVED_VOICES_FILE: &str = "saved_audiobook_voices.json";
const ALLOWED_BGM_EXTS: &[&str] = &["mp3", "wav", "m4a", "flac", "ogg"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAudiobookVoice {
    pub provider: String,
    pub voice_id: String,
    pub alias: String,
    #[serde(default)]
    pub fetched_name: String,
    #[serde(default = "default_unknown_gender")]
    pub gender: String,
    #[serde(default)]
    pub note: String,
}

fn default_unknown_gender() -> String {
    "unknown".to_string()
}

fn voices_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(SAVED_VOICES_FILE)
}

/// 读取跨项目永久收藏的自定义音色清单。
pub fn list_saved_voices(workspace_root: &Path) -> Vec<SavedAudiobookVoice> {
    fs::read_to_string(voices_path(workspace_root))
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<SavedAudiobookVoice>>(&raw).ok())
        .unwrap_or_default()
}

fn persist_saved_voices(workspace_root: &Path, list: &[SavedAudiobookVoice]) -> AppResult<()> {
    let p = voices_path(workspace_root);
    let serialized = serde_json::to_string_pretty(list)
        .map_err(|e| AppError::io(format!("序列化收藏音色失败: {e}")))?;
    let tmp = p.with_extension("json.tmp");
    fs::write(&tmp, serialized.as_bytes())
        .map_err(|e| AppError::io(format!("写入收藏音色暂存失败: {e}")))?;
    fs::rename(&tmp, &p).map_err(|e| AppError::io(format!("保存收藏音色失败: {e}")))
}

/// 新增或更新一条跨项目收藏音色（同一 provider + voice_id 覆盖别名与备注，置顶显示）。
pub fn upsert_saved_voice(
    workspace_root: &Path,
    mut incoming: SavedAudiobookVoice,
) -> AppResult<Vec<SavedAudiobookVoice>> {
    incoming.provider = incoming.provider.trim().to_ascii_lowercase();
    incoming.voice_id = incoming.voice_id.trim().to_string();
    incoming.alias = incoming.alias.trim().to_string();
    incoming.fetched_name = incoming.fetched_name.trim().to_string();
    incoming.note = incoming.note.trim().to_string();

    if incoming.voice_id.is_empty() {
        return Err(AppError::invalid("音色 ID 不能为空"));
    }
    if incoming.alias.is_empty() {
        incoming.alias = if !incoming.fetched_name.is_empty() {
            incoming.fetched_name.clone()
        } else {
            incoming.voice_id.chars().take(16).collect()
        };
    }

    let mut list = list_saved_voices(workspace_root);
    list.retain(|v| !(v.provider == incoming.provider && v.voice_id == incoming.voice_id));
    list.insert(0, incoming);
    persist_saved_voices(workspace_root, &list)?;
    Ok(list)
}

/// 删除一条收藏音色。
pub fn delete_saved_voice(
    workspace_root: &Path,
    provider: &str,
    voice_id: &str,
) -> AppResult<Vec<SavedAudiobookVoice>> {
    let p = provider.trim().to_ascii_lowercase();
    let vid = voice_id.trim();
    let mut list = list_saved_voices(workspace_root);
    list.retain(|v| !(v.provider == p && v.voice_id == vid));
    persist_saved_voices(workspace_root, &list)?;
    Ok(list)
}

/// 根据 Fish Audio 音色 ID（如 `59cb5986671546eaa6ca8ae6f29f6d22`）在线查询官方名称与简介。
pub async fn lookup_fish_voice_by_id(
    creds: &ResolvedAudioCreds,
    voice_id: &str,
) -> AppResult<FishVoiceOption> {
    let vid = voice_id.trim();
    if vid.is_empty() || vid.contains('/') || vid.contains("..") {
        return Err(AppError::invalid("请输入合法的 Fish Audio 音色 ID"));
    }
    if creds.fish_audio_api_key.trim().is_empty() {
        return Err(AppError::creds("未配置 Fish Audio API Key，请先在设置中填入"));
    }
    let url = format!("{}/model/{vid}", creds.fish_audio_base_url.trim_end_matches('/'));
    let client = build_routed_http_client(&creds.workspace_root, &url, 18, Some(&creds.fish_audio_proxy))?;
    let resp = client
        .get(&url)
        .bearer_auth(creds.fish_audio_api_key.trim())
        .send()
        .await
        .map_err(|e| AppError::llm(format!("查询 Fish Audio 音色失败（请检查全局代理）: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::not_found(format!(
            "Fish Audio 未找到 ID 为 {vid} 的音色 (HTTP {})",
            resp.status().as_u16()
        )));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| AppError::llm(format!("解析 Fish Audio 音色详情失败: {e}")))?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(vid)
        .trim()
        .to_string();
    let desc: String = val
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace('\n', " ")
        .chars()
        .take(80)
        .collect();
    let blob = format!("{title} {desc}").to_ascii_lowercase();
    let gender = if ["女", "少女", "御姐", "姐姐", "学姐", "萝莉", "女声"].iter().any(|k| blob.contains(k)) {
        "female"
    } else if ["男", "大叔", "叔", "少年", "男声", "先生"].iter().any(|k| blob.contains(k)) {
        "male"
    } else {
        "unknown"
    };
    Ok(FishVoiceOption {
        id: vid.to_string(),
        title,
        gender: gender.to_string(),
        desc,
    })
}

/// 导入外部生成的 BGM 或主题曲文件至本地 `bgm_library/`，返回保存后的绝对路径。
pub fn import_bgm_file_to_library(
    bgm_dir: &Path,
    raw_file_name: &str,
    mood_tag: &str,
    data_base64: &str,
) -> AppResult<PathBuf> {
    let fname = Path::new(raw_file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::invalid("无效的音频文件名"))?;
    let ext = Path::new(fname)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_BGM_EXTS.contains(&ext.as_str()) {
        return Err(AppError::invalid("仅支持导入 .mp3 / .wav / .m4a / .flac / .ogg 音频文件"));
    }
    let payload = data_base64
        .split_once(",")
        .map(|(_, b)| b)
        .unwrap_or(data_base64)
        .trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| AppError::invalid(format!("解码音频文件失败: {e}")))?;
    if bytes.len() < 1024 {
        return Err(AppError::invalid("导入的音频文件过小或为空"));
    }
    fs::create_dir_all(bgm_dir).map_err(|e| AppError::io(format!("创建 bgm_library 目录失败: {e}")))?;

    let stem = Path::new(fname).file_stem().and_then(|s| s.to_str()).unwrap_or("bgm");
    let safe_stem: String = stem
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let tag = mood_tag.trim();
    let final_name = if tag.is_empty() || tag == "auto" || safe_stem.to_ascii_lowercase().contains(&tag.to_ascii_lowercase()) {
        format!("{safe_stem}.{ext}")
    } else {
        format!("{tag}_{safe_stem}.{ext}")
    };
    let dest = bgm_dir.join(final_name);
    fs::write(&dest, &bytes).map_err(|e| AppError::io(format!("保存导入 BGM 失败: {e}")))?;
    Ok(dest)
}

/// 读取本地精选音效库中的指定音效为 Data URI，供剧本界面即时点击试听（0 成本秒播）。
pub fn read_sfx_preview_data_uri(workspace_root: &Path, sfx_dir: &Path, sfx_name: &str) -> AppResult<String> {
    let entries = crate::audiobook::sfx_matcher::scan_foley_sfx_library(workspace_root, sfx_dir);
    let hit = crate::audiobook::sfx_matcher::match_foley_sfx(sfx_name, &entries)
        .ok_or_else(|| AppError::not_found(format!("音效库中找不到「{sfx_name}」")))?;
    let bytes = fs::read(&hit.path).map_err(|e| AppError::io(format!("读取音效文件失败: {e}")))?;
    let ext = hit.path.extension().and_then(|s| s.to_str()).unwrap_or("mp3").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        _ => "audio/mpeg",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

/// 导入用户自定义物理音效至 `sfx_library/08_自定义拟音/` 并同步写入 `manifest.json`。
pub fn import_sfx_file_to_library(
    sfx_dir: &Path,
    raw_file_name: &str,
    display_name: &str,
    data_base64: &str,
) -> AppResult<String> {
    let fname = Path::new(raw_file_name).file_name().and_then(|s| s.to_str())
        .ok_or_else(|| AppError::invalid("无效的音效文件名"))?;
    let ext = Path::new(fname).extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    if !ALLOWED_BGM_EXTS.contains(&ext.as_str()) {
        return Err(AppError::invalid("仅支持导入 .mp3 / .wav / .m4a / .flac / .ogg 音效文件"));
    }
    let payload = data_base64.split_once(",").map(|(_, b)| b).unwrap_or(data_base64).trim();
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload)
        .map_err(|e| AppError::invalid(format!("解码音效文件失败: {e}")))?;
    if bytes.len() < 400 {
        return Err(AppError::invalid("导入的音效文件为空或过小"));
    }
    let raw_name = if display_name.trim().is_empty() {
        Path::new(fname).file_stem().and_then(|s| s.to_str()).unwrap_or("自定义音效")
    } else {
        display_name.trim()
    };
    let clean_name: String = raw_name.chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let custom_dir = sfx_dir.join("08_自定义拟音");
    fs::create_dir_all(&custom_dir).map_err(|e| AppError::io(format!("创建自定义音效目录失败: {e}")))?;

    let raw_tmp = custom_dir.join(format!("_{clean_name}.raw.{ext}"));
    let final_mp3 = custom_dir.join(format!("{clean_name}.mp3"));
    fs::write(&raw_tmp, &bytes).map_err(|e| AppError::io(e.to_string()))?;
    let mut final_rel = format!("08_自定义拟音/{clean_name}.mp3");
    if let Some(ffmpeg) = crate::audiobook::catalog::find_media_binary("ffmpeg") {
        let ok = std::process::Command::new(ffmpeg)
            .args(["-y", "-v", "error", "-i"]).arg(&raw_tmp)
            .args(["-vn", "-map_metadata", "-1", "-af", "atrim=0:6.0,loudnorm=I=-16:TP=-1.5:LRA=9", "-ac", "2", "-ar", "44100", "-b:a", "96k"])
            .arg(&final_mp3)
            .output().map(|o| o.status.success()).unwrap_or(false);
        let _ = fs::remove_file(&raw_tmp);
        if !ok {
            let fb = custom_dir.join(format!("{clean_name}.{ext}"));
            fs::write(&fb, &bytes).map_err(|e| AppError::io(e.to_string()))?;
            final_rel = format!("08_自定义拟音/{clean_name}.{ext}");
        }
    } else {
        let _ = fs::remove_file(&raw_tmp);
        let fb = custom_dir.join(format!("{clean_name}.{ext}"));
        fs::write(&fb, &bytes).map_err(|e| AppError::io(e.to_string()))?;
        final_rel = format!("08_自定义拟音/{clean_name}.{ext}");
    }

    // 同步写入 manifest.json，确保下拉框与 LLM 标注器立即可见
    let mf_path = sfx_dir.join("manifest.json");
    if let Ok(raw_mf) = fs::read_to_string(&mf_path) {
        if let Ok(mut doc) = serde_json::from_str::<Value>(&raw_mf) {
            if let Some(items) = doc.get_mut("items").and_then(Value::as_array_mut) {
                items.retain(|it| it.get("name").and_then(Value::as_str) != Some(clean_name.as_str()));
                items.push(serde_json::json!({
                    "id": format!("sfx_custom_{}", chrono::Utc::now().timestamp()),
                    "category": "08_自定义拟音",
                    "name": clean_name,
                    "file": final_rel,
                    "kind": "oneshot",
                    "durationSec": 2.0,
                    "sizeKb": (fs::metadata(sfx_dir.join(&final_rel)).map(|m| m.len()).unwrap_or(0) as f64 / 1024.0).round(),
                    "triggers": [clean_name]
                }));
                let cnt = items.len();
                doc["count"] = Value::Number(cnt.into());
                let _ = fs::write(&mf_path, serde_json::to_string_pretty(&doc).unwrap_or_default());
            }
        }
    }
    Ok(clean_name)
}
