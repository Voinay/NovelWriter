//! 短作品的声音方案只认当前稿、选用版本和本地实际文件。相对时刻不冒充同期录音对齐。
use super::*;
use crate::audiobook::sfx_matcher::SfxEntry;
use crate::drama::{music_versions, story_score};
use crate::novel::storage::read_json_opt;

#[derive(Clone, Default)]
pub(super) struct Window {
    pub start: f64,
    pub end: f64,
    pub quiet: Vec<(f64, f64)>,
}

pub(super) struct Intent {
    pub no_fx: bool,
    pub planned: bool,
    pub metadata: Option<Value>,
}

pub(super) fn read(dir: &Path, plan: &mut Plan) -> AppResult<Intent> {
    let bible = read_json_opt(&dir.join("story_bible.json")).unwrap_or_default();
    let no_fx = story_score::no_effects(&bible);
    let pack = read_json_opt(&dir.join("drama/music_pack.json")).unwrap_or_default();
    let meta = &pack["story_score"];
    if plan.episode != 1 || meta.is_null() {
        return Ok(Intent {
            no_fx,
            planned: false,
            metadata: None,
        });
    }
    if !story_score::current(dir, meta) {
        plan.summary
            .notes
            .push("文字、时长或批准版本已变，跳过旧声音方案，请重新设计。".into());
        return Ok(Intent {
            no_fx: true,
            planned: true,
            metadata: None,
        });
    }
    let direction = &pack["selected_direction_id"];
    if direction != &meta["direction_id"] {
        plan.summary
            .notes
            .push("当前方向与短稿设计不同，未套用旧方向。".into());
        return Ok(Intent {
            no_fx,
            planned: false,
            metadata: None,
        });
    }
    let track = &meta["music"]["track_id"];
    if !meta["music"].is_null()
        && (!track.is_string()
            || !pack["directions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| &d["direction_id"] == direction)
                .flat_map(|d| d["pure_instrumental_beds"].as_array().into_iter().flatten())
                .any(|v| &v["track_id"] == track))
    {
        return Err(AppError::invalid(
            "短稿配乐条目已变，需重新设计声音或恢复曲目",
        ));
    }
    Ok(Intent {
        no_fx,
        planned: true,
        metadata: Some(meta.clone()),
    })
}

pub(super) fn pinned(
    dir: &Path,
    intent: &Intent,
    plan: &mut Plan,
) -> AppResult<Option<(String, std::path::PathBuf, String)>> {
    let Some(info) = intent.metadata.as_ref() else {
        return Ok(None);
    };
    let music = &info["music"];
    if music.is_null() {
        plan.summary.notes.push("声音方案保留无配乐处理。".into());
        return Ok(None);
    }
    let selected = music_versions::versions(dir)?
        .into_iter()
        .find(|v| v.pinned && music["track_id"] == v.track.track_id);
    let Some(v) = selected else {
        plan.summary
            .notes
            .push("此方案还没有选用的音频，请在配乐台生成或导入后选用，未用其他曲目代替。".into());
        return Ok(None);
    };
    let path = music_versions::audio_path(dir, &v.track.file_name)?;
    let sha = v
        .expected
        .ok_or_else(|| AppError::archive("选用音乐无摘要"))?;
    let (Some(start), Some(end), Some(total)) = (
        music["start_sec"].as_f64(),
        music["end_sec"].as_f64(),
        info["seconds"].as_f64(),
    ) else {
        return Err(AppError::invalid("配乐时间信息缺失"));
    };
    if start < 0. || end <= start || end > total {
        return Err(AppError::invalid("配乐时间区间无效"));
    }
    let mut quiet = vec![];
    for q in music["quiet"]
        .as_array()
        .ok_or_else(|| AppError::invalid("音乐留白记录缺失"))?
    {
        let span = q
            .get(0)
            .and_then(Value::as_f64)
            .zip(q.get(1).and_then(Value::as_f64));
        quiet.push(
            span.filter(|(a, b)| *a >= start && *a < *b && *b <= end)
                .ok_or_else(|| AppError::invalid("音乐留白区间无效"))?,
        );
    }
    if (plan.summary.seconds - total).abs() > 1. / 24. {
        if start > 0. || end < total || !quiet.is_empty() {
            plan.summary
                .notes
                .push("分镜总长和预估有差异，暂不应用有指定入退或留白的曲目。".into());
            return Ok(None);
        }
        plan.summary
            .notes
            .push("时长已变化，整首配乐从开头只播一次，余段保留原声。".into());
    }
    plan.window = Some(Window { start, end, quiet });
    plan.summary
        .notes
        .push("按短稿方案试配，器乐只播一次，实际入退请审听。".into());
    Ok(Some((v.track.title, path, sha)))
}

pub(super) type Hit<'a> = (f64, f64, &'a SfxEntry, bool);

/// 旧时间线维持原有音量。新方案只让明确处于前景的动作压低音乐。
pub(super) fn detail(cue: &Value, sound: &SfxEntry) -> bool {
    sound.kind != "ambience" && cue["foreground"] != true
}

/// 一个可听事件仅在唯一的对应分镜内落位。已有同名动作计时优先，拒绝用预估秒数蒙混过关。
pub(super) fn align<'a>(
    intent: &Intent,
    ep: &Value,
    plan: &mut Plan,
    lib: &'a [SfxEntry],
    hits: Vec<Hit<'a>>,
) -> Vec<(Hit<'a>, bool, Option<tails::Tail>)> {
    if intent.no_fx {
        return vec![];
    }
    let Some(meta) = intent.metadata.as_ref() else {
        return hits.into_iter().map(|h| (h, false, None)).collect();
    };
    let mut chosen: Vec<(Hit<'a>, bool, Option<tails::Tail>)> = vec![];
    for cue in meta["effects"].as_array().into_iter().flatten() {
        let name = cue["name"].as_str().unwrap_or_default();
        let Some(s) = story_score::unique_entry(lib, name) else {
            plan.summary
                .notes
                .push(format!("本地拟音缺失或同名 · {name}"));
            continue;
        };
        let Some(key) = cue["anchor"].as_str().filter(|p| !p.is_empty()) else {
            continue;
        };
        if !story_score::evidenced(s, key) || forbidden(key) {
            plan.summary
                .notes
                .push(format!("没有可靠的动作依据，未添加 · {name}"));
            continue;
        }
        let mut found = vec![];
        for (i, shot) in plan.shots.iter().enumerate() {
            let b = &ep["video_15s_blocks"][i];
            let audio = ep["shotlist_rows"][i]["audio"].as_str().unwrap_or_default();
            if [audio, b["sound_design"].as_str().unwrap_or_default()]
                .iter()
                .any(|a| forbidden(a))
            {
                continue;
            }
            let cams = b["camera_shots"].as_array().into_iter().flatten();
            let mut by_camera = false;
            for c in cams {
                let frame = c["frame"].as_str().unwrap_or_default();
                if !frame.contains(key) || forbidden(frame) {
                    continue;
                }
                by_camera = true;
                let start = c["start_ms"].as_f64().unwrap_or_default() / 1000.;
                let len = c["duration_ms"].as_f64().unwrap_or_default() / 1000.;
                if start >= 0. && len > 0. && start + len <= shot.length + 0.001 {
                    found.push((shot.start + start, len))
                }
            }
            if !by_camera
                && [
                    audio,
                    b["sound_design"].as_str().unwrap_or_default(),
                    b["beat_summary"].as_str().unwrap_or_default(),
                ]
                .iter()
                .any(|p| p.contains(key) && !forbidden(p))
            {
                found.push((shot.start, shot.length))
            }
        }
        let similar = hits.iter().filter(|h| h.2.name == name).collect::<Vec<_>>();
        let item = match found.as_slice() {
            [(start, len)] => {
                let in_span = similar
                    .iter()
                    .filter(|h| h.0 >= *start && h.0 < start + len)
                    .collect::<Vec<_>>();
                match in_span.as_slice() {
                    [h] => Some(***h),
                    [] if !forbidden(key) => Some((
                        start + len * 0.32,
                        (len * 0.68).min(if s.kind == "ambience" { *len } else { 2.4 }),
                        s,
                        false,
                    )),
                    _ => None,
                }
            }
            [] if similar.len() == 1
                && !forbidden(key)
                && s.triggers
                    .iter()
                    .any(|w| w.chars().count() >= 2 && key.contains(w)) =>
            {
                let h = *similar[0];
                let i = plan.shots.iter().rposition(|p| p.start <= h.0).unwrap_or(0);
                let b = &ep["video_15s_blocks"][i];
                let a = ep["shotlist_rows"][i]["audio"].as_str().unwrap_or_default();
                (!forbidden(a) && !forbidden(b["sound_design"].as_str().unwrap_or_default()))
                    .then_some(h)
            }
            _ => None,
        };
        if let Some(h) = item {
            if !chosen
                .iter()
                .any(|(m, _, _)| m.2.name == name && (m.0 - h.0).abs() < 0.45)
            {
                let tail = if found.len() == 1 {
                    tails::permit(ep, plan, cue, s, h.0)
                } else { None };
                chosen.push((h, detail(cue, s), tail))
            }
        } else {
            plan.summary
                .notes
                .push(format!("未能在分镜可靠定位，略过 · {name}"))
        }
    }
    chosen.sort_by(|(a, _, _), (b, _, _)| a.0.total_cmp(&b.0));
    chosen
}

pub(super) fn forbidden(s: &str) -> bool {
    let low = s.to_lowercase();
    [
        "无音效",
        "静默",
        "无声",
        "没响",
        "不响",
        "没有响",
        "听不见",
        "不要",
        "无拟音",
        "silent",
        "no sound",
        "no sfx",
        "without sound",
    ]
    .iter()
    .any(|p| low.contains(p))
}
