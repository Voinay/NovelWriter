//! 单句缓存试听、同音色换种重读与快速复混替换整章引擎。
//!
//! 重读某一句时 100% 沿用该角色在 ④ 面板锁定的参考声纹/音色 ID（绝不换音色），
//! 仅更换随机种子重录该句并覆盖其本地缓存，满意后可 0 额外配音快速复混替换进整章 `.mp3`。

use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::audiobook::anti_breath::format_tts_text;
use crate::audiobook::breeze_cast::{
    breeze_line_cache_name, load_project_breeze_cast, synthesize_breeze_script_line_with_seed,
    BreezeSpeakerProfile,
};
use crate::audiobook::mixer::render_audiobook_mix;
use crate::audiobook::sfx_matcher::{match_foley_sfx, scan_foley_sfx_library, SfxEntry};
use crate::audiobook::store::{clip_cache_name, episode_dir, write_json_atomic};
use crate::audiobook::tts_clients::{probe_duration_ms, synthesize_line};
use crate::audiobook::{AudiobookLine, AudiobookMixConfig, AudiobookScript, VoiceCastEntry};
use crate::response::{AppError, AppResult};
use crate::security::audio_config::{resolve_audio_creds, ResolvedAudioCreds};
use crate::security::breeze_config::resolve_breeze_config;
use crate::security::path_policy::resolve_project_dir;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleLineAudioResult {
    pub line_index: usize,
    pub audio_data_url: String,
    pub duration_ms: u64,
    pub seed_used: u32,
    pub remixed_output_mp3: Option<String>,
    pub remixed_duration_sec: Option<f64>,
}

fn fresh_reroll_seed(explicit: Option<u32>) -> u32 {
    if let Some(s) = explicit.filter(|v| *v > 0) {
        return s;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(137);
    let candidate = (nanos % 89_000) + 100;
    if candidate == 42 { 142 } else { candidate }
}

fn resolve_line_clip_and_instruct(
    provider: &str,
    creds: &ResolvedAudioCreds,
    fish_model: &str,
    clips_dir: &Path,
    profiles: &HashMap<String, BreezeSpeakerProfile>,
    cast: &HashMap<String, VoiceCastEntry>,
    sfx_catalog: &[SfxEntry],
    ln: &AudiobookLine,
) -> (PathBuf, String, String, String) {
    if ln.sfx_only {
        if let Some(hit) = match_foley_sfx(&ln.sfx_cue, sfx_catalog) {
            return (hit.path, String::new(), String::new(), String::new());
        }
    }
    let vid = cast.get(&ln.speaker).map(|c| c.voice_id.as_str()).unwrap_or("").to_string();
    let tts_text = format_tts_text(&ln.text, &ln.tags, provider, &ln.speaker);
    if provider == "breeze" {
        let (fname, instr) = breeze_line_cache_name(profiles, ln);
        (clips_dir.join(fname), instr, vid, tts_text)
    } else {
        let model_tag = if provider == "fish" && !fish_model.trim().is_empty() {
            fish_model.trim()
        } else {
            &creds.volcengine_model
        };
        let fname = clip_cache_name(provider, model_tag, &vid, &tts_text);
        (clips_dir.join(fname), String::new(), vid, tts_text)
    }
}

fn encode_audio_data_uri(path: &Path) -> AppResult<(String, u64)> {
    let bytes = super::stream::small(path, 8*1024*1024)?;
    if bytes.len() < 400 {
        return Err(AppError::io("单句音频文件为空或已损坏"));
    }
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("mp3").to_ascii_lowercase();
    let mime = if ext == "wav" { "audio/wav" } else { "audio/mpeg" };
    let dur = probe_duration_ms(path).unwrap_or(0);
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok((format!("data:{mime};base64,{b64}"), dur))
}

/// 读取指定行的本地已缓存单句音频（直接供前端单行试听，不重新合成）。
pub fn read_single_line_audio_uri(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    line_index: usize,
    provider: &str,
    fish_model: Option<&str>,
) -> AppResult<SingleLineAudioResult> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ep_dir = episode_dir(&proj_dir, chapter_num);
    let script: AudiobookScript = serde_json::from_str(
        &fs::read_to_string(ep_dir.join("script.json"))
            .map_err(|_| AppError::not_found("未找到该章有声剧本，请先编译剧本"))?,
    )
    .map_err(|e| AppError::io(format!("解析剧本失败: {e}")))?;
    let ln = script
        .lines
        .get(line_index)
        .ok_or_else(|| AppError::invalid(format!("行号 #{} 超出范围", line_index + 1)))?;
    let cast: HashMap<String, VoiceCastEntry> = fs::read_to_string(ep_dir.join("cast.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let prov = provider.trim().to_ascii_lowercase();
    if !matches!(prov.as_str(),"fish"|"doubao"|"breeze"|"qwen"|"custom"){return Err(AppError::invalid("配音引擎无效"));}
    let creds = resolve_audio_creds(workspace_root);
    let sfx_catalog = scan_foley_sfx_library(workspace_root, &creds.sfx_library_dir);
    let profiles = if prov == "breeze" { load_project_breeze_cast(&proj_dir) } else { HashMap::new() };
    let clips_dir = ep_dir.join(format!("clips_{prov}"));
    let (clip_path, _, _, _) = resolve_line_clip_and_instruct(
        &prov, &creds, fish_model.unwrap_or(&creds.fish_audio_model), &clips_dir, &profiles, &cast, &sfx_catalog, ln,
    );
    if !clip_path.is_file() {
        return Err(AppError::not_found(format!(
            "第 #{} 句尚未生成 {prov} 缓存音频，请点「重读」单独生成本句或先渲染整章",
            line_index + 1
        )));
    }
    let (audio_data_url, duration_ms) = encode_audio_data_uri(&clip_path)?;
    Ok(SingleLineAudioResult {
        line_index, audio_data_url, duration_ms, seed_used: 42,
        remixed_output_mp3: None, remixed_duration_sec: None,
    })
}

/// 保持原角色锁定音色不变，换新随机种子单独重读第 `line_index` 句并覆盖缓存；可选立刻复混替换进整章 `.mp3`。
#[allow(clippy::too_many_arguments)]
pub async fn reroll_single_line_audio(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    line_index: usize,
    updated_line: Option<AudiobookLine>,
    provider: &str,
    fish_model: Option<&str>,
    proxy_override: Option<&str>,
    seed: Option<u32>,
    remix_chapter: bool,
    remix_only: bool,
) -> AppResult<SingleLineAudioResult> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let ep_dir = episode_dir(&proj_dir, chapter_num);
    let script_path = ep_dir.join("script.json");
    let mut script: AudiobookScript = serde_json::from_str(
        &fs::read_to_string(&script_path)
            .map_err(|_| AppError::not_found("未找到该章有声剧本，请先编译剧本"))?,
    )
    .map_err(|e| AppError::io(format!("解析剧本失败: {e}")))?;
    if line_index >= script.lines.len() {
        return Err(AppError::invalid(format!("行号 #{} 超出范围", line_index + 1)));
    }
    if let Some(mut next_ln) = updated_line {
        next_ln.index = line_index;
        script.lines[line_index] = next_ln;
        write_json_atomic(&script_path, &script)?;
    }

    let prov = provider.trim().to_ascii_lowercase();
    if !matches!(prov.as_str(),"fish"|"doubao"|"breeze"|"qwen"|"custom"){return Err(AppError::invalid("配音引擎无效"));}
    let creds = resolve_audio_creds(workspace_root);
    let breeze_cfg = resolve_breeze_config(workspace_root);
    let sfx_catalog = scan_foley_sfx_library(workspace_root, &creds.sfx_library_dir);
    let cast: HashMap<String, VoiceCastEntry> = fs::read_to_string(ep_dir.join("cast.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let profiles = if prov == "breeze" { load_project_breeze_cast(&proj_dir) } else { HashMap::new() };
    let clips_dir = ep_dir.join(format!("clips_{prov}"));
    fs::create_dir_all(&clips_dir).map_err(|e| AppError::io(e.to_string()))?;

    let target_ln = &script.lines[line_index];
    if target_ln.sfx_only {
        return Err(AppError::invalid("当前行是纯音效直替行，无需人声重读"));
    }
    let f_model = fish_model.unwrap_or(&creds.fish_audio_model);
    let proxy_str = proxy_override.map(str::trim).unwrap_or("");
    let (clip_path, instruct, vid, tts_text) = resolve_line_clip_and_instruct(
        &prov, &creds, f_model, &clips_dir, &profiles, &cast, &sfx_catalog, target_ln,
    );
    let used_seed = fresh_reroll_seed(seed);
    if !remix_only || !super::stream::cached(&clip_path) {
        let stage=super::publication::Stage::new(&clip_path)?;
        let tmp_path=stage.dir.join("reroll.mp3");
        if prov == "breeze" {
            synthesize_breeze_script_line_with_seed(&breeze_cfg, &profiles, target_ln, &instruct, used_seed, &tmp_path).await?;
        } else {
            synthesize_line(&prov, &creds, f_model, proxy_str, &vid, &tts_text, &tmp_path).await?;
        }
        super::render_job::check()?;
        fs::rename(&tmp_path, &clip_path).map_err(|e| AppError::io(format!("替换单句缓存失败: {e}")))?;
    }

    let (audio_data_url, duration_ms) = encode_audio_data_uri(&clip_path)?;
    let (mut remixed_mp3, mut remixed_dur) = (None, None);

    if remix_chapter || remix_only {
        let mut line_paths: Vec<PathBuf> = Vec::with_capacity(script.lines.len());
        for ln in &script.lines {
            let (p, instr, l_vid, l_txt) = resolve_line_clip_and_instruct(
                &prov, &creds, f_model, &clips_dir, &profiles, &cast, &sfx_catalog, ln,
            );
            if !ln.sfx_only && !super::stream::cached(&p) {
                if prov == "breeze" {
                    synthesize_breeze_script_line_with_seed(&breeze_cfg, &profiles, ln, &instr, 42, &p).await?;
                } else {
                    synthesize_line(&prov, &creds, f_model, proxy_str, &l_vid, &l_txt, &p).await?;
                }
            }
            line_paths.push(p);
        }
        let mix_cfg: AudiobookMixConfig = fs::read_to_string(ep_dir.join("mix_config.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let prev_bgm = fs::read_to_string(ep_dir.join("receipt.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("bgmUsed").and_then(Value::as_str).map(PathBuf::from))
            .filter(|p| p.is_file());
        let out_mp3 = ep_dir.join(format!("ch_{chapter_num:03}_{prov}.mp3"));
        let stage=super::publication::Stage::new(&out_mp3)?;
        let summary = render_audiobook_mix(
            &line_paths, &script.lines, prev_bgm.as_deref(), &sfx_catalog, &mix_cfg, &stage.mix(),
        )?;
        let mut receipt = match fs::read(ep_dir.join("receipt.json")) {
            Ok(raw) => Some(serde_json::from_slice::<Value>(&raw).map_err(|_|AppError::io("原混音回执损坏"))?),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => None,
            Err(e)=>return Err(AppError::io(e.to_string())),
        };
        if let Some(v)=receipt.as_mut(){
            if !v.is_object(){return Err(AppError::io("原混音回执损坏"));}
            v["durationSec"]=serde_json::json!(summary.final_duration_sec);
            v["sfxUsed"]=serde_json::json!(summary.sfx_used);
            v["outputMp3"]=serde_json::json!(out_mp3);
            v["provider"]=serde_json::json!(prov);
        }
        stage.publish(&out_mp3,receipt.as_ref())?;
        remixed_mp3 = Some(out_mp3.to_string_lossy().into_owned());
        remixed_dur = Some(summary.final_duration_sec);
    }

    Ok(SingleLineAudioResult {
        line_index, audio_data_url, duration_ms, seed_used: used_seed,
        remixed_output_mp3: remixed_mp3, remixed_duration_sec: remixed_dur,
    })
}
