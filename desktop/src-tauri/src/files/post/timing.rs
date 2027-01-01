//! 在内存里估算动作变化和拟音起音。避免将剧本时间、素材开头或切镜直接当成碰撞点。
use super::*;
use crate::audiobook::catalog::find_media_binary;
use std::process::{Command, Stdio};

/// 取第一段显著声音，裁掉前导空白；长音尾保留，遇第二次独立起音则提前收尾。
pub(super) fn attack(path: &Path) -> Option<(f64, f64)> {
    let ff = find_media_binary("ffmpeg")?;
    let bytes = Command::new(ff)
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
            "-vn",
            "-t",
            "8",
            "-ar",
            "8000",
            "-ac",
            "1",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(Stdio::from(std::fs::File::open(path).ok()?))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !bytes.status.success() {
        return None;
    }
    let levels = bytes
        .stdout
        .chunks(320)
        .map(|slice| {
            slice
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() as f64)
                .fold(0., f64::max)
        })
        .collect::<Vec<_>>();
    let peak = levels.iter().copied().fold(0., f64::max);
    if peak < 30. {
        return None;
    }
    let onset = levels.iter().position(|v| *v >= peak * 0.23)?;
    let end = (onset + 25..levels.len())
        .find(|&i| levels[i] > peak * 0.70 && levels[i - 6..i].iter().all(|v| *v < peak * 0.52))
        .unwrap_or(levels.len());
    Some((onset.saturating_sub(1) as f64 * 0.02, end as f64 * 0.02))
}

/// 显式保留尾部时，摄影镜头时刻是剪后局部时刻，抽帧时再换算到源片。
pub(super) fn source_in(s: &Shot, available: f64, kept: f64) -> f64 {
    if s.keep_tail { ((available-kept).max(0.)*24.).floor()/24. } else { 0. }
}

pub(super) fn samples(plan: &Plan, s: &Shot) -> Vec<f64> {
    if s.dialogue {
        return vec![];
    }
    let times = plan
        .cues
        .iter()
        .filter(|c| !c.ambience && c.at >= s.start && c.at < s.start + s.length)
        .map(|c| c.at - s.start)
        .collect::<Vec<_>>();
    (0..(s.length * 6.).floor() as u32)
        .map(|n| n as f64 / 6.)
        .filter(|t| times.iter().any(|at| (t - at).abs() <= 2.25))
        .collect()
}

/// 只计算亮度变化。大面积剧变视作切镜，只有局部明显峰值才调整音效。
pub(super) fn delta(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.;
    }
    let diff = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.len() as f64;
    if diff >= 25. {
        0.
    } else {
        diff
    }
}

pub(super) fn align(plan: &mut Plan, index: usize, peaks: &[(f64, f64)]) {
    let shot = &plan.shots[index];
    let mut last = -1.;
    let mut previous = String::new();
    let mut schedule = plan
        .cues
        .iter()
        .filter(|c| !c.ambience && c.at >= shot.start && c.at < shot.start + shot.length)
        .map(|c| c.id.clone())
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    for c in
        plan.cues.iter_mut().filter(|c| !c.ambience && c.at >= shot.start && c.at < shot.start + shot.length)
    {
        let target = c.at - shot.start;
        schedule.next();
        let repeated = previous == c.id || schedule.peek() == Some(&c.id);
        previous = c.id.clone();
        let best = peaks
            .iter()
            .filter(|(t, d)| {
                *d >= 3.
                    && *t > last + 0.55
                    && c.tail.is_none_or(|tail| *t >= tail.earliest)
                    && *t < shot.length - 0.05
                    && (t - target).abs() <= 2.1
                    && (!c.after_action || *t >= target - 0.75)
            })
            .map(|(t, d)| (*t, d / (1. + (t - target).abs() * 0.65)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((mut t, _)) = best.filter(|v| v.1 > 2.) {
            // When two hits share one action, prefer the beginning of each burst.
            if repeated {
                if let Some((head, _)) =
                    peaks.iter().find(|(p, v)| *p >= t - 0.65 && c.tail.is_none_or(|tail| *p >= tail.earliest) && *p > last + 0.55 && *p < t && *v >= 3.5)
                {
                    t = *head;
                }
            }
            c.at = shot.start + t;
            if c.tail.is_none() { c.length = c.length.min(shot.length - t); }
        }
        last = c.at - shot.start;
    }
}
