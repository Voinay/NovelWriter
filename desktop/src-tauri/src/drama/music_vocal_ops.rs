//! 角色主题曲单首 AI 重写与 ~20 秒长参考干声合成（供 ACE-Step 20s `ref_audio` 与 Suno Persona ≥10s 复用）。

use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::audiobook::breeze_local::{breeze_synthesize_line_mp3, probe_breeze_status};
use crate::audiobook::catalog::find_media_binary;
use crate::audiobook::tts_clients::synthesize_line;
use crate::drama::music_director::sanitize_copyright_terms;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::LLMClient;
use crate::novel::presets::load_creation_profile;
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::audio_config::resolve_audio_creds;
use crate::security::breeze_config::resolve_breeze_config;
use crate::security::path_policy::resolve_project_dir;

/// 单首角色主题曲 AI 重写（更新歌名、曲风编曲与带英文 `[...]` 动态标签的新歌词）。
pub async fn regenerate_vocal_song(
    workspace_root: &Path,
    slug: &str,
    direction_id: &str,
    song_index: usize,
    singer_name: &str,
    user_note: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let voice_cast = read_json_opt(&proj_dir.join("drama").join("voice_casting.json")).unwrap_or_else(|| json!({}));
    let pack_path = proj_dir.join("drama").join("music_pack.json");
    let mut pack = read_json_opt(&pack_path).ok_or_else(|| AppError::not_found("尚未生成配乐方案 music_pack.json"))?;
    let profile = load_creation_profile(&proj_dir, &bible);

    let dir_obj = pack
        .get("directions")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|d| d.get("direction_id").and_then(Value::as_str) == Some(direction_id)))
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("未找到配乐方向 {direction_id}")))?;

    let char_info = voice_cast
        .get("characters")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|c| c.get("name").and_then(Value::as_str).is_some_and(|n| n.trim() == singer_name.trim())))
        .cloned()
        .unwrap_or_else(|| json!({ "name": singer_name }));

    let note_block = if user_note.trim().is_empty() { String::new() } else { format!("\n用户指定改词/编曲要求：{}", user_note.trim()) };
    let sys = format!(
        "你是顶级华语/院线影视主题曲作词人与音乐制作人（歌词语种 `{}`）。请为指定角色重新创作一首真正好听、有高级审美与画面感的角色主题曲。\n\
【风格提示词 `style` 铁律】：\n\
1. `style` **必须用 30~55 词精炼地道英文音乐制作语言**（流派、情绪氛围、核心乐器编配、人声声线质感、唱法层次、BPM 与调式）；\n\
2. **严禁**在 `style` 里写小节数论文（如“共54小节、前奏4主歌8”）、`-16dB` 混音闪避参数或小说剧情复述！\n\
【中文歌词 `lyrics` 精品作词铁律（彻底消灭打油诗与剧情流水账）】：\n\
1. **严禁把剧情事件写成汇报/打油诗/七言顺口溜**（切忌每行都是工整 7 字句、切忌直白罗列道具与剧情进度！）；\n\
2. **必须长短句错落、留有演唱呼吸气口**（如 4~11 字自然交错，像真正可发行的流行/国漫精品 OST）；\n\
3. 用**具体意象、温度与内心执念/羁绊**传达情绪，**副歌必须有朗朗上口、过耳不忘的情感金句钩子**；\n\
4. 所有段落与乐器动态变化必须使用**独立成行的英文方括号标签**（如 `[Intro - felt piano]`、`[Verse 1 - intimate close vocal]`、`[Pre-Chorus]`、`[Chorus - soaring chest voice]`、`[Bridge]`、`[Outro]`），严禁中文圆括号演奏提示；严禁提及任何商业歌手或原声名。\n\
严格输出单个 JSON Object：{{\"title\": str, \"style\": str, \"lyrics\": str}}{note_block}",
        profile.content_language
    );
    let user = format!(
        "【作品梗概】：{}\n【当前配乐方向 DNA】：{}\n【演唱角色档案】：{}\n请创作全新一版主题曲 JSON：",
        bible.get("logline").and_then(Value::as_str).unwrap_or(""),
        serde_json::to_string_pretty(&dir_obj.get("musical_dna").cloned().unwrap_or_else(|| json!({}))).unwrap_or_default(),
        serde_json::to_string_pretty(&char_info).unwrap_or_default(),
    );

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let raw = client.call_json("reasoning", "regen_vocal_song", &sys, &user, Some(3000)).await?;
    let title = sanitize_copyright_terms(raw.get("title").and_then(Value::as_str).unwrap_or("角色主题曲"));
    let style = sanitize_copyright_terms(raw.get("style").and_then(Value::as_str).unwrap_or("cinematic vocal pop"));
    let lyrics = raw.get("lyrics").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if lyrics.is_empty() {
        return Err(AppError::llm("模型未返回有效歌词，请重试"));
    }

    if let Some(dirs) = pack.get_mut("directions").and_then(Value::as_array_mut) {
        if let Some(d) = dirs.iter_mut().find(|d| d.get("direction_id").and_then(Value::as_str) == Some(direction_id)) {
            if let Some(songs) = d.get_mut("character_vocal_songs").and_then(Value::as_array_mut) {
                if let Some(slot) = songs.get_mut(song_index) {
                    slot["title"] = json!(title);
                    if !singer_name.trim().is_empty() { slot["singer_character"] = json!(singer_name.trim()); }
                    slot["lyrics"] = json!(lyrics);
                    slot["suno_api"] = json!({"payload": {"model": "chirp-v6", "instrumental": false, "title": title, "style": style, "prompt": lyrics}});
                    slot["minimax_music_api"] = json!({"payload": {"model": "music-01", "is_instrumental": false, "prompt": style, "lyrics": lyrics}});
                }
            }
        }
    }
    pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&pack_path, &pack)?;
    get_project_detail(workspace_root, slug)
}

/// 一键为指定角色合成 ~20 秒高表现力无伴奏干声 WAV（自动优先本地 Breeze，其次自动回退云端豆包 3.0 / Fish / Qwen / 自定义 TTS）。
pub async fn synthesize_long_vocal_reference(
    workspace_root: &Path,
    slug: &str,
    character_id: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let breeze_status = probe_breeze_status(workspace_root).await;
    let audio_creds = resolve_audio_creds(workspace_root);
    let chosen_provider = if breeze_status.ready {
        "breeze"
    } else if !audio_creds.volcengine_api_key.trim().is_empty() {
        "doubao"
    } else if !audio_creds.fish_audio_api_key.trim().is_empty() {
        "fish"
    } else if !audio_creds.qwen_tts_api_key.trim().is_empty() {
        "qwen"
    } else if !audio_creds.custom_tts_base_url.trim().is_empty() {
        "custom"
    } else {
        return Err(AppError::creds(
            "合成 20s 长参考干声需要至少就绪一个语音引擎（本地 Breeze-TTS-2，或云端豆包 3.0 / Fish / Qwen / 自定义 TTS）",
        ));
    };
    let ffmpeg = find_media_binary("ffmpeg")
        .ok_or_else(|| AppError::io("拼接 20s 参考干声 WAV 需要 ffmpeg，请确认本机已安装 ffmpeg"))?;

    let cast_path = proj_dir.join("drama").join("voice_casting.json");
    let mut cast = read_json_opt(&cast_path).ok_or_else(|| AppError::not_found("找不到 voice_casting.json"))?;
    let entry = cast
        .get("characters")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|c| c.get("character_id").and_then(Value::as_str) == Some(character_id)))
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("未找到角色 {character_id}")))?;

    let ref_rel = entry.pointer("/local_reference_audio/rel_path").and_then(Value::as_str).unwrap_or("").trim();
    let ref_path_opt = if !ref_rel.is_empty() {
        let p = proj_dir.join(ref_rel);
        if p.is_file() { Some(p) } else { None }
    } else {
        None
    };
    let ref_text = entry.pointer("/voice_samples/primary_timbre/transcript").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let design_prompt = entry.get("voice_design_prompt").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let dialect = entry.get("language_or_dialect").or_else(|| entry.get("dialect_tag")).and_then(Value::as_str).unwrap_or("中文");
    let is_en = dialect.to_ascii_lowercase().contains("en") || dialect.contains("英");

    let lines: &[&str] = if is_en {
        &[
            "Tonight the rain falls softly across the quiet street, while every distant streetlight hums with an unspoken memory.",
            "I kept walking against the cold wind, refusing to turn back, because the promise we made still burns bright inside my chest.",
            "Even if tomorrow brings another storm, my voice will stay steady, clear, and unbroken until the first light reaches the horizon.",
        ]
    } else {
        &[
            "夜风掠过长街的屋檐，远处未熄的灯火把心事一点点照亮，那些没说出口的执念至今还在胸口轻轻回响。",
            "就算前路风雨未停、所有人都在劝我回头，我依然会稳稳站在这里，把属于自己的答案一字一句唱给黑夜听。",
            "等天边透出第一道微光，所有的迷茫与沉默都会散去，只留下清晰而坚定的声音穿过喧嚣，一直走向更远的明天。",
        ]
    };

    let cfg = resolve_breeze_config(workspace_root);
    let voices_dir = proj_dir.join("drama").join("voices");
    fs::create_dir_all(&voices_dir).map_err(|e| AppError::io(e.to_string()))?;
    let mut part_files = Vec::new();
    let instruct = if ref_path_opt.is_some() { String::new() } else { design_prompt };
    let cloud_voice_id = entry
        .pointer("/doubao_tts_2_0/voice_id")
        .or_else(|| entry.pointer("/minimax_speech_2_8/voice_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    for (idx, line) in lines.iter().enumerate() {
        let tmp_mp3 = voices_dir.join(format!("{character_id}_sref_part_{idx}.mp3"));
        if chosen_provider == "breeze" {
            breeze_synthesize_line_mp3(
                &cfg,
                ref_path_opt.as_deref(),
                &ref_text,
                &instruct,
                line,
                42 + idx as u32,
                false,
                &tmp_mp3,
            )
            .await?;
        } else {
            synthesize_line(chosen_provider, &audio_creds, "", "", &cloud_voice_id, line, &tmp_mp3).await?;
        }
        part_files.push(tmp_mp3);
    }

    let list_file = voices_dir.join(format!("{character_id}_sref_concat.txt"));
    let list_txt: String = part_files
        .iter()
        .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")))
        .collect();
    fs::write(&list_file, &list_txt).map_err(|e| AppError::io(e.to_string()))?;

    let out_name = format!("{character_id}_singing_ref_20s.wav");
    let out_wav = voices_dir.join(&out_name);
    let status_cmd = Command::new(&ffmpeg)
        .args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_file)
        .args(["-t", "20", "-ac", "1", "-ar", "24000", "-c:a", "pcm_s16le"])
        .arg(&out_wav)
        .status()
        .map_err(|e| AppError::io(format!("执行 ffmpeg 拼接失败: {e}")))?;

    for p in &part_files { let _ = fs::remove_file(p); }
    let _ = fs::remove_file(&list_file);
    if !status_cmd.success() || !out_wav.is_file() {
        return Err(AppError::io("ffmpeg 合成 20s 参考干声 WAV 失败"));
    }

    let size_bytes = fs::metadata(&out_wav).map(|m| m.len()).unwrap_or(0);
    let est_sec = ((size_bytes.saturating_sub(44)) as f64 / (24000.0 * 2.0)).round() as u32;
    let rel_path = format!("drama/voices/{out_name}");
    if let Some(arr) = cast.get_mut("characters").and_then(Value::as_array_mut) {
        if let Some(c) = arr.iter_mut().find(|c| c.get("character_id").and_then(Value::as_str) == Some(character_id)) {
            c["singing_reference_audio"] = json!({
                "file_name": out_name,
                "rel_path": rel_path,
                "mime_type": "audio/wav",
                "size_bytes": size_bytes,
                "duration_sec": est_sec
            });
        }
    }
    cast["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&cast_path, &cast)?;
    get_project_detail(workspace_root, slug)
}
