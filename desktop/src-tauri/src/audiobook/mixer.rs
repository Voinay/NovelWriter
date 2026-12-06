//! 可扩展长篇纯 `.mp3` 有声书母带混音引擎 —— 流式 concat + 精准 Foley 音效 + 独立拟声替换 + 房间底噪消真空。
//!
//! 特性：
//! 1. 支撑 100~500 句完整章节，独立拟声词行（如 `咚。`）直通真实低频音效不经人声门限；
//! 2. 内心独白/遗言行叠加轻微近场空间感，与外部对话自然分层；
//! 3. 纯人声无 BGM 时自动铺设极轻温润房间底噪（-52dB），彻底消除句间“数字真空切断感”；
//! 4. 按章节长度动态放宽物理音效上限（最多 16 条），同动作允许自然复用。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::audiobook::catalog::find_media_binary;
use crate::audiobook::sfx_matcher::{match_foley_sfx, resolve_sfx_placement, SfxEntry};
use crate::audiobook::tts_clients::probe_duration_ms;
use crate::audiobook::{AudiobookLine, AudiobookMixConfig};
use crate::response::{AppError, AppResult};

pub struct MixOutputSummary {
    pub final_duration_sec: f64,
    pub bgm_used: Option<String>,
    pub sfx_used: Vec<String>,
}

struct PlacedSfx {
    path: PathBuf,
    rel: String,
    start_ms: u64,
}

fn build_bgm_volume_expr(
    climax: Option<(f64, f64)>,
    s_break: Option<f64>,
    e_ret: Option<f64>,
    is_short_track: bool,
    bgm_dur_sec: f64,
    total_sec: f64,
) -> String {
    if is_short_track {
        let intro_end = s_break.unwrap_or(16.0).min(bgm_dur_sec.max(8.0) - 0.5).min(total_sec * 0.35).max(6.0);
        let intro_fade_st = (intro_end - 2.4).max(1.5);
        let tail_st = e_ret.unwrap_or((total_sec - bgm_dur_sec.min(16.0)).max(intro_end + 3.0));
        return format!(
            "if(lt(t,0.5), t/0.5, if(lt(t,{intro_fade_st:.3}), 1, if(lt(t,{intro_end:.3}), max(0,({intro_end:.3}-t)/2.4), if(lt(t,{tail_st:.3}), 0, min(1,(t-{tail_st:.3})/1.2)))))"
        );
    }
    if let (Some((m_st, m_en)), Some(sb), Some(er)) = (climax, s_break, e_ret) {
        if m_en < sb && sb < er {
            return format!(
                "if(lt(t,{m_st:.3}), min(1,t/0.5), if(lt(t,{m_en:.3}), 0, if(lt(t,{sb:.3}), min(1,(t-{m_en:.3})/0.4), if(lt(t,{er:.3}), 0, min(1,(t-{er:.3})/0.8)))))"
            );
        }
    }
    if let Some((m_st, m_en)) = climax {
        return format!(
            "if(lt(t,{m_st:.3}), min(1,t/0.5), if(lt(t,{m_en:.3}), 0, min(1,(t-{m_en:.3})/0.4)))"
        );
    }
    "min(1,t/0.6)".to_string()
}

fn run_ffmpeg_checked(ffmpeg: &Path, args: &[String], err_prefix: &str) -> AppResult<()> {
    let out = Command::new(ffmpeg)
        .args(args)
        .output()
        .map_err(|e| AppError::io(format!("{err_prefix}: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr.chars().rev().take(360).collect::<String>().chars().rev().collect();
        return Err(AppError::io(format!("{err_prefix}: {tail}")));
    }
    Ok(())
}

/// 将任意数量单句人声、独立拟声词音效、物理 Foley 音效与可选 BGM 混音为 192kbps `.mp3`。
pub fn render_audiobook_mix(
    line_paths: &[PathBuf],
    lines: &[AudiobookLine],
    bgm_src: Option<&Path>,
    sfx_catalog: &[SfxEntry],
    cfg: &AudiobookMixConfig,
    out_mp3: &Path,
) -> AppResult<MixOutputSummary> {
    if line_paths.is_empty() {
        return Err(AppError::invalid("没有可混音的台词音频片段"));
    }
    let ffmpeg = find_media_binary("ffmpeg")
        .ok_or_else(|| AppError::io("未检测到系统 ffmpeg，请先安装（macOS 可执行 `brew install ffmpeg`）"))?;

    let scene_gap = cfg.scene_gap_ms.clamp(500, 1600) as u64;
    let default_gap = cfg.default_line_gap_ms.clamp(120, 900) as u64;
    let climax_gap = cfg.climax_gap_after_ms.clamp(260, 1200) as u64;
    let pad_before = cfg.mute_pad_before_ms.clamp(80, 400) as u64;
    let pad_after = cfg.mute_pad_after_ms.clamp(150, 800) as u64;
    let hp_hz = cfg.debreath_highpass_hz.clamp(60, 160);
    let gate_th = cfg.debreath_gate_threshold.clamp(0.006, 0.04);
    let soft_ratio = cfg.debreath_gate_ratio.clamp(1.3, 2.0);
    let max_overlay_sfx = ((lines.len() as f64) / 4.0).ceil().clamp(12.0, 32.0) as usize;

    let work_dir = out_mp3.parent().unwrap_or_else(|| Path::new(".")).join("_mix_tmp");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).map_err(|e| AppError::io(e.to_string()))?;

    let mut concat_lines: Vec<String> = Vec::with_capacity(line_paths.len() + 2);
    let mut placed_sfx: Vec<PlacedSfx> = Vec::new();
    let mut direct_sfx_log: Vec<String> = Vec::new();
    let mut cursor_ms: u64 = 350;
    let mut prev_scene: Option<u32> = None;
    let mut prev_thought = false;
    let mut climax_window: Option<(f64, f64)> = None;
    let mut silence_start_sec: Option<f64> = None;
    let mut ending_return_sec: Option<f64> = None;

    let lead_wav = work_dir.join("lead.wav");
    run_ffmpeg_checked(
        &ffmpeg,
        &[
            "-y".into(), "-f".into(), "lavfi".into(), "-i".into(), "anullsrc=r=48000:cl=stereo".into(),
            "-t".into(), "0.350".into(), "-c:a".into(), "pcm_s16le".into(),
            lead_wav.to_string_lossy().into_owned(),
        ],
        "生成开场留白失败",
    )?;
    concat_lines.push(format!("file '{}'", lead_wav.to_string_lossy().replace('\'', "'\\''")));

    for (idx, (path, ln)) in line_paths.iter().zip(lines.iter()).enumerate() {
        let mut extra_lead_ms = 0u64;
        if let Some(ps) = prev_scene {
            if ln.scene != ps {
                extra_lead_ms = scene_gap;
                if silence_start_sec.is_none() {
                    silence_start_sec = Some(((cursor_ms + 150) as f64 / 1000.0).max(0.2));
                }
            }
        }
        if ln.inner_thought && !prev_thought && extra_lead_ms == 0 {
            extra_lead_ms = 120;
        }
        prev_scene = Some(ln.scene);
        prev_thought = ln.inner_thought;

        // 内心独白不再强制 atempo 放慢（避免金属变调与发虚），仅尊重显式非默认语速
        let eff_speed = if ln.sfx_only || ln.inner_thought || ln.speed <= 0.1 { 1.0 } else { ln.speed.clamp(0.75, 1.35) };
        let cue = ln.bgm_cue.trim();

        let mut gap = (ln.gap_after_ms as u64).clamp(45, 1400);
        if gap == 0 { gap = default_gap; }
        // 句内句号由 silenceremove 保持在 ~0.32s；单条之间留足从容呼吸：同人 750ms、换人 850ms、段尾 950ms
        if !ln.sfx_only && gap > 80 {
            gap = if gap < 260 {
                gap.max(default_gap.max(750))
            } else {
                gap.max(950)
            };
            let switches_speaker = lines.get(idx + 1).is_some_and(|nxt| !nxt.sfx_only && nxt.speaker != ln.speaker);
            if switches_speaker {
                gap = gap.max(850);
            }
        }
        if cue == "climax_mute" { gap = gap.max(climax_gap.max(950)); }
        let trail_ms = if idx + 1 == lines.len() { 1400 } else { gap };
        let delay_part = if extra_lead_ms > 0 { format!(",adelay={extra_lead_ms}|{extra_lead_ms}") } else { String::new() };
        let tempo_part = if !ln.sfx_only && (eff_speed - 1.0).abs() > 0.02 {
            format!(",atempo={eff_speed:.2}")
        } else {
            String::new()
        };

        let seg_wav = work_dir.join(format!("seg_{idx:04}.wav"));
        let is_loud_emotion = ln.tags.iter().any(|t| matches!(t.as_str(), "shouting" | "angry" | "excited"));
        let is_whisper = ln.tags.iter().any(|t| matches!(t.as_str(), "whispering" | "whisper"));
        let target_i = if is_whisper { "-19.5" } else if is_loud_emotion { "-16.5" } else { "-18.0" };
        let soft_gate = (gate_th * 0.45).clamp(0.004, 0.012);
        let af = if ln.sfx_only {
            format!(
                "aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:3.0,volume=0.88{delay_part},apad=pad_dur={:.3}",
                trail_ms as f64 / 1000.0
            )
        } else {
            // 全频段清晰吐字 + 响度归一 + 轻柔压缩句内超长句号停顿（上限 ~0.32s，自然保留短逗号呼吸）
            format!(
                "aformat=sample_rates=48000:channel_layouts=stereo{tempo_part},highpass=f={hp_hz},agate=threshold={soft_gate:.4}:ratio={soft_ratio:.1}:attack=8:release=110,loudnorm=I={target_i}:TP=-1.8:LRA=8,aresample=48000,silenceremove=start_periods=1:start_duration=0.02:start_threshold=-42dB:start_silence=0.04:stop_periods=-1:stop_duration=0.19:stop_threshold=-42dB:stop_silence=0.13:detection=rms,alimiter=limit=0.89:attack=5:release=50{delay_part},apad=pad_dur={:.3}",
                trail_ms as f64 / 1000.0
            )
        };
        run_ffmpeg_checked(
            &ffmpeg,
            &[
                "-y".into(), "-i".into(), path.to_string_lossy().into_owned(),
                "-af".into(), af, "-ar".into(), "48000".into(), "-ac".into(), "2".into(),
                "-c:a".into(), "pcm_s16le".into(),
                seg_wav.to_string_lossy().into_owned(),
            ],
            &format!("规范化第 {} 句音频失败", idx + 1),
        )?;

        // 按压缩静音后的真实切片时长锚定时间轴，确保 100~500 句长章零漂移且音效精确对齐
        let seg_total_ms = probe_duration_ms(&seg_wav)?;
        let voiced_ms = seg_total_ms.saturating_sub(extra_lead_ms + trail_ms).max(80);
        let st = cursor_ms + extra_lead_ms;
        let en = st + voiced_ms;
        if cue == "climax_mute" && climax_window.is_none() {
            climax_window = Some((st.saturating_sub(pad_before) as f64 / 1000.0, (en + pad_after) as f64 / 1000.0));
        } else if cue == "scene_break_silence" && silence_start_sec.is_none() {
            silence_start_sec = Some(st.saturating_sub(150) as f64 / 1000.0);
        } else if cue == "ending_return" && ending_return_sec.is_none() {
            ending_return_sec = Some(st.saturating_sub(120) as f64 / 1000.0);
        }

        if ln.sfx_only {
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("sfx");
            direct_sfx_log.push(format!("[拟声直替] {} -> {fname}", ln.text.trim()));
        } else if placed_sfx.len() < max_overlay_sfx && !ln.sfx_cue.trim().is_empty() && !sfx_catalog.is_empty() {
            if let Some(hit) = match_foley_sfx(&ln.sfx_cue, sfx_catalog) {
                let pl = resolve_sfx_placement(&ln.text, &ln.sfx_cue, &ln.sfx_position, &ln.sfx_anchor, &hit, voiced_ms);
                let sfx_start_ms = st.saturating_add(pl.offset_ms).saturating_sub(pl.pre_roll_ms);
                placed_sfx.push(PlacedSfx {
                    path: hit.path,
                    rel: format!("{}({}) -> {}", ln.sfx_cue.trim(), pl.position_label, hit.rel),
                    start_ms: sfx_start_ms,
                });
            }
        }
        concat_lines.push(format!("file '{}'", seg_wav.to_string_lossy().replace('\'', "'\\''")));
        cursor_ms += seg_total_ms;
    }

    let concat_list = work_dir.join("concat.txt");
    fs::write(&concat_list, concat_lines.join("\n")).map_err(|e| AppError::io(e.to_string()))?;
    let voice_raw = work_dir.join("voice_raw.wav");
    run_ffmpeg_checked(
        &ffmpeg,
        &[
            "-y".into(), "-f".into(), "concat".into(), "-safe".into(), "0".into(),
            "-i".into(), concat_list.to_string_lossy().into_owned(),
            "-c".into(), "copy".into(), voice_raw.to_string_lossy().into_owned(),
        ],
        "流式拼接人声轨失败",
    )?;

    let total_sec = (probe_duration_ms(&voice_raw)? as f64) / 1000.0;
    let bgm_vol = cfg.bgm_volume.clamp(0.18, 0.52);
    let master_lufs = cfg.master_lufs.clamp(-18.0, -12.0);
    let valid_bgm = bgm_src.filter(|p| p.is_file());

    let mut args: Vec<String> = vec!["-y".into(), "-i".into(), voice_raw.to_string_lossy().into_owned()];
    let mut filters: Vec<String> = Vec::new();
    let mut mix_buses: Vec<String> = vec!["[vo_main]".into()];
    let mut next_idx = 1usize;

    if valid_bgm.is_some() {
        filters.push("[0:a]acompressor=threshold=-14dB:ratio=1.8:attack=12:release=140,loudnorm=I=-15:TP=-1.5:LRA=9,asplit=2[vo_main][vo_sc]".into());
    } else {
        filters.push("[0:a]acompressor=threshold=-14dB:ratio=1.8:attack=12:release=140,loudnorm=I=-15:TP=-1.5:LRA=9[vo_main]".into());
        // 纯人声无 BGM 时铺设极轻温润房间空气感底噪（-52dB），彻底焊平句间数字真空感
        let fade_out_room = (total_sec - 0.8).max(0.5);
        filters.push(format!(
            "anoisesrc=color=pink:r=48000:a=0.0020:d={total_sec:.3},lowpass=f=320,aformat=sample_rates=48000:channel_layouts=stereo,afade=t=in:st=0:d=0.4,afade=t=out:st={fade_out_room:.3}:d=0.8[room_air]"
        ));
        mix_buses.push("[room_air]".into());
    }

    if !placed_sfx.is_empty() {
        let mut sfx_labels = Vec::new();
        for (j, sf) in placed_sfx.iter().enumerate() {
            let i = next_idx;
            next_idx += 1;
            args.extend(["-i".into(), sf.path.to_string_lossy().into_owned()]);
            filters.push(format!(
                "[{i}:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:3.2,highpass=f=70,afade=t=in:st=0:d=0.05,afade=t=out:st=2.5:d=0.7,volume=0.38,adelay={st}|{st},apad=whole_dur={total_sec:.3}[sf{j}]",
                st = sf.start_ms
            ));
            sfx_labels.push(format!("[sf{j}]"));
        }
        filters.push(format!("{}amix=inputs={}:duration=first:normalize=0[sfx_bus]", sfx_labels.join(""), sfx_labels.len()));
        mix_buses.push("[sfx_bus]".into());
    }

    if let Some(bgm_path) = valid_bgm {
        let bgm_dur_sec = probe_duration_ms(bgm_path).unwrap_or(15000) as f64 / 1000.0;
        let is_short = bgm_dur_sec < total_sec * 0.75;
        let bgm_i = next_idx;
        args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), bgm_path.to_string_lossy().into_owned()]);
        let vol_expr = build_bgm_volume_expr(climax_window, silence_start_sec, ending_return_sec, is_short, bgm_dur_sec, total_sec);
        let fade_st = (total_sec - 2.2).max(1.0);
        filters.push(format!(
            "[{bgm_i}:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:{total_sec:.3},loudnorm=I=-15:TP=-1.5:LRA=9,equalizer=f=2000:t=q:w=1.2:g=-3,volume={bgm_vol:.2},volume='{vol_expr}':eval=frame,afade=t=out:st={fade_st:.3}:d=2.2[bgm_cued]"
        ));
        filters.push("[bgm_cued][vo_sc]sidechaincompress=threshold=0.06:ratio=2.0:attack=25:release=350:makeup=1[bgm_ducked]".into());
        mix_buses.push("[bgm_ducked]".into());
    }

    if mix_buses.len() == 1 {
        filters.push(format!("[vo_main]loudnorm=I={master_lufs:.1}:TP=-1.5:LRA=9[master]"));
    } else {
        filters.push(format!("{}amix=inputs={}:duration=first:normalize=0,loudnorm=I={master_lufs:.1}:TP=-1.5:LRA=9[master]", mix_buses.join(""), mix_buses.len()));
    }

    if let Some(parent) = out_mp3.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    args.extend([
        "-filter_complex".into(), filters.join(";"),
        "-map".into(), "[master]".into(),
        "-c:a".into(), "libmp3lame".into(),
        "-b:a".into(), "192k".into(),
        out_mp3.to_string_lossy().into_owned(),
    ]);
    run_ffmpeg_checked(&ffmpeg, &args, "最终母带混音失败")?;
    let _ = fs::remove_dir_all(&work_dir);

    let mut all_sfx = direct_sfx_log;
    all_sfx.extend(placed_sfx.into_iter().map(|s| s.rel));
    let final_ms = probe_duration_ms(out_mp3)?;
    Ok(MixOutputSummary {
        final_duration_sec: ((final_ms as f64) / 10.0).round() / 100.0,
        bgm_used: valid_bgm.map(|p| p.to_string_lossy().into_owned()),
        sfx_used: all_sfx,
    })
}
