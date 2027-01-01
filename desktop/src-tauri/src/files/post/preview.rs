//! 没有画面时按声音导演的预估时钟试听。复用交付端选择与校验，仅在内存解码和混音。
use super::*;
use crate::{
    audiobook::catalog::find_media_binary,
    drama::story_score,
    security::{audio_config::resolve_audio_creds, path_policy::resolve_project_dir},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{fs::File, process::Command};

const RATE: usize = 44100;
fn frame(t: f64) -> usize {
    (t * RATE as f64).round() as usize
}

/// 不创建曲目，不写入项目，也不改变已选的交付版本。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundPreview {
    pub wav_base64: String,
    pub sounds: Vec<String>,
    pub notes: Vec<String>,
    pub music: Option<String>,
}

fn samples(root: &Path, path: &Path, expected: Option<&str>, duration: f64) -> AppResult<Vec<f32>> {
    let check = || {
        MediaSource::plan(root, path, 32 * 1024 * 1024)?.ok_or_else(|| {
            AppError::invalid("试听仅限已选的本地音频和音效库文件（单个不超过 32 MiB）")
        })
    };
    let src = check()?;
    if expected.is_some_and(|s| s != src.sha256()) {
        return Err(AppError::invalid("已选的配乐内容已改变，请核对后重新选用"));
    }
    let ff =
        find_media_binary("ffmpeg").ok_or_else(|| AppError::invalid("本地声音预演需要 FFmpeg"))?;
    let decoded = Command::new(ff)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-format_whitelist",
            "mp3,wav,flac,ogg,mov,mp4,m4a,3gp,3g2,mj2",
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-vn",
            "-t",
            &duration.to_string(),
            "-ar",
            &RATE.to_string(),
            "-ac",
            "2",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(File::open(path).map_err(|e| AppError::io(e.to_string()))?)
        .output()
        .map_err(|e| AppError::io(e.to_string()))?;
    if !decoded.status.success() || decoded.stdout.len() < 4 || check()?.sha256() != src.sha256() {
        return Err(AppError::invalid("音频没有可解码的声轨或试听时文件已改变"));
    }
    Ok(decoded
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.)
        .collect())
}

fn add(
    dst: &mut [f32],
    sound: &[f32],
    at: f64,
    level: f32,
    fade: f64,
    quiet: &[(f64, f64)],
) -> bool {
    let start = frame(at) * 2;
    let n = dst.len().saturating_sub(start).min(sound.len()) / 2;
    if n == 0 {
        return false;
    }
    let x = &sound[..n * 2];
    let peak = x.iter().fold(0f32, |p, x| p.max(x.abs()));
    if peak < 1e-5 {
        return false;
    }
    let rms = (x.iter().map(|a| (*a as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() as f32;
    // 不把短促的轻微动作放大为响亮撞击。给低电平层单独留瞬态空间。
    let target = 10f32.powf(level / 20.);
    let gain = (target / rms).min((target * 10.).min(0.88) / peak).min(10.);
    let edge = frame(fade).max(1).min((n / 5).max(1));
    let mut audible = false;
    for i in 0..n {
        let mut env = (i.min(n - i - 1) as f32 / edge as f32).min(1.);
        let t = (start / 2 + i) as f64 / RATE as f64;
        for &(a, b) in quiet {
            env = env.min((((a - t).max(t - b)) / 0.095).clamp(0., 1.) as f32);
        }
        for c in 0..2 {
            let s = x[i * 2 + c] * gain * env;
            dst[start + i * 2 + c] += s;
            audible |= s.abs() > 1e-6;
        }
    }
    audible
}

fn encode(pcm: &[f32]) -> String {
    let bytes = pcm.len() as u32 * 2;
    let mut out = Vec::with_capacity(bytes as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    let gain = 30000. / pcm.iter().fold(1f32, |p, x| p.max(x.abs()));
    for s in pcm {
        out.extend(((s * gain).round() as i16).to_le_bytes());
    }
    STANDARD.encode(out)
}

/// 只接受当前已保存短稿。正式时间线仍按审定分镜定位，绝不拿预演稿覆盖。
pub fn preview_story_sound(root: &Path, slug: &str) -> AppResult<SoundPreview> {
    let dir = resolve_project_dir(root, slug, true)?;
    story_score::validate_story(root, slug)?;
    let summary = Summary {
        episode: 1,
        shots: 0,
        seconds: 0.,
        music: None,
        sounds: vec![],
        notes: vec![],
        media_consumption_only: true,
        generation_permitted: false,
    };
    let mut plan = Plan {
        episode: 1,
        summary,
        shots: vec![],
        signature: String::new(),
        film: None,
        cues: vec![],
        music: None,
        window: None,
    };
    let intent = story::read(&dir, &mut plan)?;
    let meta = intent
        .metadata
        .as_ref()
        .ok_or_else(|| AppError::invalid("请先为当前方向和稿件设计声音"))?;
    let seconds = meta["seconds"]
        .as_f64()
        .filter(|t| (0.1..=300.).contains(t))
        .ok_or_else(|| AppError::invalid("本地预演仅支持 0.1 到 300 秒的声音方案"))?;
    plan.summary.seconds = seconds;
    let mut mix = vec![0f32; frame(seconds) * 2];
    let pinned = story::pinned(&dir, &intent, &mut plan)?;
    if let Some((title, path, sha)) = pinned.as_ref() {
        let window = plan
            .window
            .as_ref()
            .ok_or_else(|| AppError::invalid("配乐时间不完整"))?;
        if window.quiet.len() > 100 {
            return Err(AppError::invalid("留白记录异常，已停止预演"));
        }
        let part = samples(&dir, path, Some(sha), window.end - window.start)?;
        if part.len() / 2 + frame(0.1) < frame(window.end - window.start) {
            plan.summary
                .notes
                .push("配乐短于预定时段，不循环补齐。".into());
        }
        if add(&mut mix, &part, window.start, -22., 0.12, &window.quiet) {
            plan.summary.music = Some(title.clone());
        }
    }
    if !intent.no_fx {
        let lib = story_score::current_library(root);
        let base = resolve_audio_creds(root).sfx_library_dir;
        let fx = meta["effects"]
            .as_array()
            .ok_or_else(|| AppError::invalid("音效列表异常"))?;
        if fx.len() > 80 {
            return Err(AppError::invalid("音效超过交付上限，请检查声音方案"));
        }
        for row in fx {
            let name = row["name"].as_str().unwrap_or_default();
            let key = row["anchor"].as_str().unwrap_or_default();
            let at = row["at_sec"].as_f64().filter(|v| *v >= 0. && *v < seconds);
            let found =
                story_score::unique_entry(&lib, name).filter(|e| story_score::evidenced(e, key));
            let (Some(e), Some(at)) = (found, at) else {
                plan.summary
                    .notes
                    .push(format!("未匹配到可靠声音或时间 · {name}"));
                continue;
            };
            let bg = e.kind == "ambience";
            let (offset, end) = if bg {
                (0., (seconds - at).min(30.))
            } else {
                timing::attack(&e.path).unwrap_or((0., 2.4))
            };
            let Ok(part) = samples(
                &base,
                &e.path,
                None,
                end.min(offset + if bg { 30. } else { 2.4 }),
            ) else {
                plan.summary
                    .notes
                    .push(format!("无法读取本地声音 · {name}"));
                continue;
            };
            let trimmed = part.get(frame(offset) * 2..).unwrap_or_default();
            if add(
                &mut mix,
                trimmed,
                at,
                if bg {
                    -33.
                } else if story::detail(row, e) {
                    -35.
                } else {
                    -21.
                },
                if bg {
                    0.45
                } else if story::detail(row, e) {
                    0.015
                } else {
                    0.003
                },
                &[],
            ) {
                plan.summary.sounds.push(format!("{at:.2}s · {name}"));
            }
        }
    }
    if plan.summary.sounds.is_empty() && plan.summary.music.is_none() {
        return Err(AppError::invalid(
            "没有可试听的声音。请核对本机音效或为这首配乐选用音频。",
        ));
    }
    let check = story::read(&dir, &mut plan)?;
    if check.metadata != intent.metadata || story::pinned(&dir, &check, &mut plan)? != pinned {
        return Err(AppError::invalid("稿件、方案或选用版本已变化，请重新试听"));
    }
    let mut seen = std::collections::HashSet::new();
    plan.summary.notes.retain(|s| seen.insert(s.clone()));
    Ok(SoundPreview {
        wav_base64: encode(&mix),
        music: plan.summary.music,
        sounds: plan.summary.sounds,
        notes: plan.summary.notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hard_music_rest_allows_a_local_sound_and_stops_once() {
        let mut dst = vec![0f32; frame(5.) * 2];
        let bed = vec![0.3; frame(2.) * 2];
        assert!(add(&mut dst, &bed, 1., -20., 0.1, &[(1.5, 2.1)]));
        assert!(dst[0..frame(1.) * 2].iter().all(|s| *s == 0.));
        assert!(dst[frame(1.2) * 2] > 0.);
        assert!(dst[frame(1.5) * 2..frame(2.1) * 2].iter().all(|s| *s == 0.));
        assert!(dst[frame(2.7) * 2] > 0.);
        assert!(dst[frame(3.) * 2..].iter().all(|s| *s == 0.));
        assert!(add(&mut dst, &bed[..frame(0.1) * 2], 1.8, -18., 0.002, &[]));
        assert!(dst[frame(1.85) * 2] > 0.);
        let wav = STANDARD.decode(encode(&dst)).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + frame(5.) * 4);
        assert!(!add(&mut dst, &bed, 6., -21., 0.03, &[]));
    }
}
