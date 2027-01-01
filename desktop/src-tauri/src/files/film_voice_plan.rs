//! 只用归档内可解析、且对应实际台词的参考声纹。读取一次文件时长，按段去重预算。
use super::*;
use std::collections::{HashMap, HashSet};

/// 仅将本段真实说话者与唯一已绑定的声音样本相连。
pub(super) fn assign(
    shots: &[Shot],
    plans: &mut [FramePlan],
    assets: &BuiltDramaAssets,
    warnings: &mut Vec<String>,
) -> AppResult<()> {
    let mut lengths = HashMap::new();
    let mut missing = HashSet::new();
    let cards = assets.drama_library["characters"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for (s, p) in shots.iter().zip(plans) {
        for d in &s.dialogue {
            let speaker = d.speaker.trim();
            if d.line.trim().is_empty() || !p.speakers.iter().any(|n| n == speaker) {
                continue;
            }
            let mut matches = cards
                .iter()
                .filter(|c| {
                    c["name"] == speaker
                        || c["id"] == speaker
                        || c["aliases"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|v| v == speaker))
                })
                .filter_map(|c| {
                    let id = c["id"].as_str()?;
                    let clip = format!("clip-{id}-ref");
                    let sample = c["voiceClips"].as_array()?.iter().find(|v| v["id"] == clip)?;
                    let media = sample["audioUrl"].as_str()?.strip_prefix("aicasset-media:")?;
                    Some((id, clip, media, c["name"].as_str()?))
                });
            let Some((id, clip, media, name)) = matches.next() else {
                if missing.insert(speaker) {
                    warnings.push(format!("「{speaker}」无可用参考音，保留台词及发声方式。"));
                }
                continue;
            };
            if matches.next().is_some() {
                return Err(AppError::invalid(format!(
                    "「{speaker}」对应多个音色，请先核对角色名称"
                )));
            }
            let tag = format!("@drama{{{id}#voice/{clip}:{name}}}");
            let duration = if let Some(d) = lengths.get(media) {
                *d
            } else {
                let blob = assets
                    .media_blobs
                    .iter()
                    .find(|b| b.media_id == media)
                    .ok_or_else(|| AppError::archive("缺少声纹文件"))?;
                let ms = blob.source.audio_duration_ms().map_err(|_| {
                    AppError::invalid(format!(
                        "无法核验「{speaker}」的参考音，请检查音频文件和本机 ffprobe，或取消附带音色"
                    ))
                })?;
                lengths.insert(media, ms);
                ms
            };
            if !p.audio.iter().any(|(t, _)| t == &tag) {
                p.audio.push((tag, duration));
            }
        }
    }
    Ok(())
}
