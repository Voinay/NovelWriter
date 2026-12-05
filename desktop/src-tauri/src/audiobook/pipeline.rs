//! 有声读物工坊端到端编排管道 —— 支持 LLM 语义选角、独立拟声词纯音效直替、毫秒级中断与 1 轮盲听 QA。

use chrono::Utc;
use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::AppHandle;
use tokio::sync::Notify;

use crate::audiobook::anti_breath::{enforce_anti_breath_rules, format_tts_text};
use crate::audiobook::audio_qa::{run_blind_audio_judge, sanitize_qa_repair, PASS_SCORE_THRESHOLD};
use crate::audiobook::breeze_cast::{
    auto_assign_breeze_voices, breeze_line_cache_name, load_project_breeze_cast,
    sync_script_speakers_to_voice_cast, synthesize_breeze_script_line,
};
use crate::audiobook::casting_director::{load_user_pinned_cast, smart_cast_fish_voices};
use crate::audiobook::catalog::{find_media_binary, pick_bgm_for_mood};
use crate::audiobook::mixer::render_audiobook_mix;
use crate::audiobook::script_compiler::{
    auto_assign_doubao_voices, auto_assign_generic_voices, compile_chapter_script,
};
use crate::audiobook::sfx_matcher::{match_foley_sfx, scan_foley_sfx_library};
pub use crate::audiobook::store::{
    clip_cache_name, episode_dir, list_project_audiobooks, load_episode_workspace,
    read_audiobook_mp3_data_uri, save_episode_workspace, write_json_atomic,
};
use crate::audiobook::tts_clients::synthesize_line;
use crate::audiobook::{
    AudioQaReport, AudiobookMixConfig, AudiobookRenderReceipt, AudiobookRenderRequest,
    AudiobookScript, AudiobookWorkspaceBundle, VoiceCastEntry,
};
use crate::novel::llm::emit_progress;
use crate::response::{AppError, AppResult};
use crate::security::audio_config::{resolve_audio_creds, ResolvedAudioCreds};
use crate::security::breeze_config::resolve_breeze_config;
use crate::security::path_policy::resolve_project_dir;

fn check_cancelled(flag: &AtomicBool) -> AppResult<()> {
    if flag.load(Ordering::SeqCst) {
        return Err(AppError::invalid("已手动停止当前有声读物任务"));
    }
    Ok(())
}

async fn run_cancellable<T, F>(flag: &AtomicBool, notify: &Notify, fut: F) -> AppResult<T>
where
    F: Future<Output = AppResult<T>>,
{
    check_cancelled(flag)?;
    tokio::select! {
        biased;
        _ = notify.notified() => Err(AppError::invalid("已手动停止当前有声读物任务")),
        res = fut => {
            check_cancelled(flag)?;
            res
        }
    }
}

async fn resolve_cast(
    workspace_root: &Path,
    proj_dir: Option<&Path>,
    provider: &str,
    creds: &ResolvedAudioCreds,
    proxy_override: &str,
    script: &AudiobookScript,
    existing: Option<&HashMap<String, VoiceCastEntry>>,
) -> HashMap<String, VoiceCastEntry> {
    let mut auto = match provider {
        "fish" => smart_cast_fish_voices(workspace_root, proj_dir, creds, proxy_override, script).await,
        "breeze" => return auto_assign_breeze_voices(proj_dir, &script.characters),
        "qwen" | "custom" => auto_assign_generic_voices(provider, &script.characters, &creds.custom_tts_voice),
        _ => auto_assign_doubao_voices(workspace_root, &script.characters),
    };
    // 100% 尊重用户已选音色（永不对用户手动配置套用黑名单覆盖，且兼容全部角色）
    if let Some(prev) = existing {
        for (sp, entry) in prev {
            if entry.provider == provider && !entry.voice_id.trim().is_empty() && auto.contains_key(sp) {
                auto.insert(sp.clone(), entry.clone());
            }
        }
    }
    auto
}

/// 编译章节为有声剧本（v4.3：整句旁白 + 内心独白 + 精选 SFX 清单 + 独立拟声替换 + LLM 语义选角）。
pub async fn compile_and_save_script(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    provider: &str,
    mode: &str,
    target_duration_sec: u32,
    proxy_override: &str,
    cancel_flag: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> AppResult<AudiobookWorkspaceBundle> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let creds = resolve_audio_creds(workspace_root);
    let mode_label = if mode.eq_ignore_ascii_case("teaser") { "精编试听切片" } else { "完整原文一字不删有声书" };
    emit_progress(app, slug, "audiobook", &format!("正在按【{mode_label}】解析第 {chapter_num} 章并标注角色/心里话/音效..."), 15);

    let script = run_cancellable(
        &cancel_flag,
        &cancel_notify,
        compile_chapter_script(workspace_root, &proj_dir, slug, chapter_num, mode, target_duration_sec),
    )
    .await?;
    let _ = sync_script_speakers_to_voice_cast(&proj_dir, &script);

    let ep_dir = episode_dir(&proj_dir, chapter_num);
    let pinned_cast = load_user_pinned_cast(workspace_root, &ep_dir, provider);
    emit_progress(app, slug, "audiobook", &format!("选角导演正在为 {} 个开口角色智能匹配 {provider} 音色...", script.characters.len()), 60);
    let cast = run_cancellable(&cancel_flag, &cancel_notify, async {
        Ok(resolve_cast(workspace_root, Some(&proj_dir), provider, &creds, proxy_override, &script, pinned_cast.as_ref()).await)
    })
    .await?;

    let mix_config = AudiobookMixConfig::default();
    write_json_atomic(&ep_dir.join("script.json"), &script)?;
    write_json_atomic(&ep_dir.join("cast.json"), &cast)?;
    if !ep_dir.join("mix_config.json").is_file() {
        write_json_atomic(&ep_dir.join("mix_config.json"), &mix_config)?;
    }
    Ok(AudiobookWorkspaceBundle {
        script,
        cast,
        mix_config,
        episode_dir: ep_dir.to_string_lossy().into_owned(),
    })
}

/// 一键全自动执行：剧本编译 → 语义选角 → 逐句配音/拟声直替 → 母带混音 → 可选盲听 QA。
pub async fn render_chapter_audiobook(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    req: AudiobookRenderRequest,
    cancel_flag: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> AppResult<AudiobookRenderReceipt> {
    let provider = req.provider.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "doubao" | "fish" | "breeze" | "qwen" | "custom") {
        return Err(AppError::invalid(format!("不支持的 TTS 引擎 '{}'", req.provider)));
    }
    if find_media_binary("ffmpeg").is_none() || find_media_binary("ffprobe").is_none() {
        return Err(AppError::io("未检测到系统 ffmpeg / ffprobe，请先安装（如 brew install ffmpeg）"));
    }

    let proj_dir = resolve_project_dir(workspace_root, &req.slug, true)?;
    let creds = resolve_audio_creds(workspace_root);
    let safe_fish_model = if provider == "fish" {
        let m = if req.fish_model.trim().is_empty() { creds.fish_audio_model.trim() } else { req.fish_model.trim() };
        Some(if m.is_empty() { "s3-pro-free".to_string() } else { m.to_string() })
    } else {
        None
    };

    let ep_dir = episode_dir(&proj_dir, req.chapter_num);
    let existing = if req.recompile_script {
        None
    } else {
        load_episode_workspace(workspace_root, &req.slug, req.chapter_num)?.filter(|b| {
            b.script.schema_version == "4.3" && b.script.mode.eq_ignore_ascii_case(&req.mode)
        })
    };

    let (mut script, cast, mut mix_config) = if let Some(bundle) = existing {
        emit_progress(app, &req.slug, "audiobook", &format!("正在校验 {provider} 角色音色表..."), 12);
        let s = enforce_anti_breath_rules(workspace_root, bundle.script);
        let c = run_cancellable(&cancel_flag, &cancel_notify, async {
            Ok(resolve_cast(workspace_root, Some(&proj_dir), &provider, &creds, &req.proxy_override, &s, Some(&bundle.cast)).await)
        })
        .await?;
        write_json_atomic(&ep_dir.join("script.json"), &s)?;
        write_json_atomic(&ep_dir.join("cast.json"), &c)?;
        (s, c, bundle.mix_config)
    } else {
        let b = compile_and_save_script(
            app,
            workspace_root,
            &req.slug,
            req.chapter_num,
            &provider,
            &req.mode,
            req.target_duration_sec.max(25),
            &req.proxy_override,
            Arc::clone(&cancel_flag),
            Arc::clone(&cancel_notify),
        )
        .await?;
        (b.script, b.cast, b.mix_config)
    };

    let (bgm_src, bgm_note) = pick_bgm_for_mood(workspace_root, &creds.bgm_library_dir, &script.mood, &req.bgm_selection)?;
    let sfx_catalog = if req.enable_sfx {
        scan_foley_sfx_library(workspace_root, &creds.sfx_library_dir)
    } else {
        Vec::new()
    };
    let clips_dir = ep_dir.join(format!("clips_{provider}"));
    fs::create_dir_all(&clips_dir).map_err(|e| AppError::io(e.to_string()))?;

    let total_lines = script.lines.len().max(1);
    let model_tag = safe_fish_model.as_deref().unwrap_or(&creds.volcengine_model);
    let breeze_cfg = resolve_breeze_config(workspace_root);
    let breeze_profiles = if provider == "breeze" { load_project_breeze_cast(&proj_dir) } else { HashMap::new() };
    let mut line_paths: Vec<PathBuf> = Vec::with_capacity(script.lines.len());

    for idx in 0..script.lines.len() {
        check_cancelled(&cancel_flag)?;
        let pct = 18 + (((idx + 1) * 58) / total_lines) as u8;

        // 4 重安全锁第 4 锁：仅当 sfx_only 且精准命中本地音效文件时直替；无命中则安全回退 TTS
        if script.lines[idx].sfx_only {
            if let Some(hit) = match_foley_sfx(&script.lines[idx].sfx_cue, &sfx_catalog) {
                emit_progress(app, &req.slug, "audiobook", &format!("拟声词直替音效 [{}/{}] {} → {}", idx + 1, total_lines, script.lines[idx].text, hit.name), pct.min(76));
                line_paths.push(hit.path);
                continue;
            } else {
                script.lines[idx].sfx_only = false;
            }
        }

        let ln = &script.lines[idx];
        let snippet: String = ln.text.chars().take(16).collect();
        let vid = cast.get(&ln.speaker).map(|c| c.voice_id.as_str()).unwrap_or("");
        let tts_text = format_tts_text(&ln.text, &ln.tags, &provider, &ln.speaker);
        let (clip_path, breeze_instruct) = if provider == "breeze" {
            let (fname, instr) = breeze_line_cache_name(&breeze_profiles, ln);
            (clips_dir.join(fname), instr)
        } else {
            (clips_dir.join(clip_cache_name(&provider, model_tag, vid, &tts_text)), String::new())
        };
        let cached = clip_path.is_file() && fs::metadata(&clip_path).map(|m| m.len() > 800).unwrap_or(false);
        emit_progress(app, &req.slug, "audiobook", &format!("{} ({provider}) [{}/{}] {}：{snippet}", if cached { "复用缓存" } else { "正在配音" }, idx + 1, total_lines, ln.speaker), pct.min(76));
        if !cached {
            if provider == "breeze" {
                run_cancellable(&cancel_flag, &cancel_notify, synthesize_breeze_script_line(&breeze_cfg, &breeze_profiles, ln, &breeze_instruct, &clip_path)).await?;
            } else {
                run_cancellable(&cancel_flag, &cancel_notify, synthesize_line(&provider, &creds, safe_fish_model.as_deref().unwrap_or(""), &req.proxy_override, vid, &tts_text, &clip_path)).await?;
            }
        }
        line_paths.push(clip_path);
    }

    check_cancelled(&cancel_flag)?;
    emit_progress(app, &req.slug, "audiobook", "正在执行房间底噪、精准物理音效与母带混音...", 82);
    let out_mp3 = ep_dir.join(format!("ch_{:03}_{provider}.mp3", req.chapter_num));
    let mut mix_res = render_audiobook_mix(&line_paths, &script.lines, bgm_src.as_deref(), &sfx_catalog, &mix_config, &out_mp3)?;

    let mut qa_report: Option<AudioQaReport> = None;
    if req.enable_qa {
        check_cancelled(&cancel_flag)?;
        emit_progress(app, &req.slug, "audiobook", "正在运行盲听质检（已自动压缩 64kbps 并启用重试）...", 88);
        let r1 = run_cancellable(&cancel_flag, &cancel_notify, async {
            Ok(run_blind_audio_judge(&creds, &out_mp3, &script.lines, &mix_config).await)
        })
        .await?;
        let need_repair = !r1.skipped
            && (r1.overall_score.unwrap_or(10.0) < PASS_SCORE_THRESHOLD || r1.verdict == "REPAIR")
            && (!r1.line_repairs.is_empty() || r1.mix_repairs.bgm_volume.is_some() || r1.mix_repairs.scene_gap_ms.is_some());

        if need_repair {
            emit_progress(app, &req.slug, "audiobook", "发现听觉瑕疵，正在定向重录问题行并复混...", 93);
            let mut repaired_cnt = 0usize;
            for rep in &r1.line_repairs {
                check_cancelled(&cancel_flag)?;
                if rep.index < script.lines.len() && !script.lines[rep.index].sfx_only {
                    let sp = script.lines[rep.index].speaker.clone();
                    let (plain, clean_tags, tts_text) = sanitize_qa_repair(workspace_root, &sp, rep, &provider);
                    if !plain.is_empty() {
                        let vid = cast.get(&sp).map(|c| c.voice_id.as_str()).unwrap_or("");
                        let fixed_path = clips_dir.join(format!("line_{:03}_qa_fixed.mp3", rep.index));
                        script.lines[rep.index].text = plain;
                        script.lines[rep.index].tags = clean_tags;
                        if provider == "breeze" {
                            let (_, instr) = breeze_line_cache_name(&breeze_profiles, &script.lines[rep.index]);
                            run_cancellable(&cancel_flag, &cancel_notify, synthesize_breeze_script_line(&breeze_cfg, &breeze_profiles, &script.lines[rep.index], &instr, &fixed_path)).await?;
                        } else {
                            run_cancellable(&cancel_flag, &cancel_notify, synthesize_line(&provider, &creds, safe_fish_model.as_deref().unwrap_or(""), &req.proxy_override, vid, &tts_text, &fixed_path)).await?;
                        }
                        line_paths[rep.index] = fixed_path;
                        repaired_cnt += 1;
                    }
                }
            }
            if let Some(v) = r1.mix_repairs.bgm_volume { mix_config.bgm_volume = v; }
            if let Some(g) = r1.mix_repairs.scene_gap_ms { mix_config.scene_gap_ms = g; }
            if let Some(p) = r1.mix_repairs.mute_pad_after_ms { mix_config.mute_pad_after_ms = p; }
            write_json_atomic(&ep_dir.join("mix_config.json"), &mix_config)?;
            mix_res = render_audiobook_mix(&line_paths, &script.lines, bgm_src.as_deref(), &sfx_catalog, &mix_config, &out_mp3)?;
            let r2 = run_cancellable(&cancel_flag, &cancel_notify, async {
                Ok(run_blind_audio_judge(&creds, &out_mp3, &script.lines, &mix_config).await)
            })
            .await?;
            qa_report = Some(AudioQaReport {
                round1_score: r1.overall_score,
                round2_score: r2.overall_score,
                verdict: r2.verdict,
                summary: r2.summary,
                repaired: true,
                repaired_line_count: repaired_cnt,
                skipped: false,
            });
        } else {
            qa_report = Some(AudioQaReport {
                round1_score: r1.overall_score,
                round2_score: None,
                verdict: r1.verdict,
                summary: r1.summary,
                repaired: false,
                repaired_line_count: 0,
                skipped: r1.skipped,
            });
        }
    }

    let _ = fs::copy(&out_mp3, ep_dir.join("latest.mp3"));
    let receipt = AudiobookRenderReceipt {
        project_slug: req.slug.clone(),
        chapter_num: req.chapter_num,
        title: script.title.clone(),
        provider,
        fish_model: safe_fish_model,
        mood: script.mood.clone(),
        line_count: script.lines.len(),
        character_count: cast.len(),
        duration_sec: mix_res.final_duration_sec,
        bgm_used: mix_res.bgm_used,
        bgm_note,
        sfx_used: mix_res.sfx_used,
        output_mp3: out_mp3.to_string_lossy().into_owned(),
        episode_dir: ep_dir.to_string_lossy().into_owned(),
        cast,
        qa_report,
        rendered_at: Utc::now().to_rfc3339(),
    };
    write_json_atomic(&ep_dir.join("receipt.json"), &receipt)?;
    emit_progress(app, &req.slug, "audiobook", "纯 .mp3 多角色有声读物渲染完成！", 100);
    Ok(receipt)
}
