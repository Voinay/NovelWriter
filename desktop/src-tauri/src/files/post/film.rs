//! 短片的交付时钟来自导演分镜。导入前只排有确切内容的文字，成片就绪后才绑定媒体。
use super::*;
use crate::drama::short_film::{FilmStoryboardShot, VerifiedFilmDeliverySnapshot};
use crate::files::film_delivery::FilmDeliveryInput;

/// 只接受明确的空底后期字卡。实景标牌、对白、已有资产和模糊描述一律保留拍摄。
pub(in crate::files) fn is_card(s: &FilmStoryboardShot) -> bool {
    let Some(refs) = &s.reference_intent else {
        return false;
    };
    refs.no_visual_refs_needed
        && refs.visual_refs.is_empty()
        && refs.set_dressing.is_empty()
        && s.characters.is_empty()
        && s.locations.is_empty()
        && s.props.is_empty()
        && s.asset_refs.is_empty()
        && s.dialogue.is_empty()
        && !s.subtitle_text.trim().is_empty()
        && s.visual_action
            .to_lowercase()
            .split(['、', '，', ',', '。', '；', ';', '\n'])
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .enumerate()
            .all(|(i, part)| {
                if i == 0 {
                    matches!(
                        part,
                        "黑底"
                            | "纯黑底"
                            | "黑屏"
                            | "静态黑底"
                            | "纯黑画面"
                            | "纯黑背景"
                            | "black screen"
                            | "static black background"
                    )
                } else {
                    matches!(
                        part,
                        "无实景文字与人物"
                            | "无实景文字"
                            | "无人物"
                            | "无人物与实景"
                            | "无画面元素"
                            | "仅字幕"
                            | "仅文字"
                            | "字幕后期叠加"
                    )
                }
            })
        && s.visual_action.chars().any(char::is_alphabetic)
}

/// 本次导出唯一的剪辑底稿。字幕始终使用绝对时间，字卡在合成时插入主轨。
#[derive(Clone)]
pub(super) struct Film {
    pub input: FilmDeliveryInput,
    pub notes: String,
    pub cards: Vec<Value>,
    captions: Vec<Value>,
    quiet: Vec<(f64, f64)>,
    pub no_fx: bool,
}

fn size(aspect: &str) -> (u32, u32) {
    match aspect {
        "16:9" => (1920, 1080),
        "3:4" => (1080, 1440),
        "4:3" => (1440, 1080),
        "1:1" => (1080, 1080),
        _ => (1080, 1920),
    }
}

fn text(s: &FilmStoryboardShot, i: usize, card: bool, width: u32, height: u32) -> Value {
    let columns = s
        .subtitle_text
        .lines()
        .map(|v| v.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let font = (width as f64 * 0.84 / columns as f64)
        .min(height as f64 * 0.40 / s.subtitle_text.lines().count().max(1) as f64)
        .floor()
        .clamp(8., if card { 64. } else { 48. });
    json!({"id":format!("nw-text-{i}"),"kind":"text","timelineStart":s.start_sec,
        "sourceIn":0,"sourceOut":((s.end_sec-s.start_sec)*1000.).round()/1000.,
        "textStyle":{"content":s.subtitle_text,"fontFamily":"system-ui, sans-serif","fontSize":font,
            "color":"#ffffff","fontWeight":600,"align":"center"},
        "transform":{"x":0.5,"y":if card {0.5} else {0.82},"scale":1,"rotation":0,"opacity":1}})
}

impl Film {
    /// 按导出画幅创建无素材时的剪辑窗口。
    pub(super) fn output(&self) -> Value {
        let (w, h) = size(&self.input.aspect);
        json!({"width":w,"height":h,"frameRate":24})
    }
    /// 回填主轨时，移出已占用独立时长的文字卡。
    pub(super) fn overlay(&self, seed: bool) -> Option<Value> {
        let mut clips = self.captions.clone();
        if seed {
            clips.extend(self.cards.iter().cloned());
        }
        if clips.is_empty() {
            return None;
        }
        clips.sort_by(|a, b| {
            a["timelineStart"]
                .as_f64()
                .partial_cmp(&b["timelineStart"].as_f64())
                .unwrap()
        });
        Some(json!({"id":"nw-subtitles","kind":"video","overlay":true,"name":"字幕与落版","clips":clips}))
    }
    /// 聚合导演明确的留白，已选音乐只使用一次，绝不因视频比音乐长自动循环。
    pub(super) fn music_window(&self, seconds: f64, window: &mut Option<story::Window>) {
        let win = window.get_or_insert_with(|| story::Window {
            start: 0.,
            end: seconds,
            quiet: vec![],
        });
        win.quiet.extend(self.quiet.iter().copied());
    }
}

impl Prepared {
    /// 字卡与叠字分开显示，便于导出前核对。
    pub(in crate::files) fn film_counts(&self) -> (usize, usize) {
        self.plan
            .film
            .as_ref()
            .map_or((0, 0), |f| (f.cards.len(), f.captions.len()))
    }
    /// 仅影响 MCP 回填资格，不限制创作篇幅。
    pub(in crate::files) fn automatic(&self) -> bool {
        let p = &self.plan;
        let (cards, caps) = self.film_counts();
        p.summary.seconds <= 300.
            && p.shots.len() + p.cues.len() + usize::from(p.music.is_some()) + cards + caps <= 120
            && p.film.as_ref().is_none_or(|f| {
                f.cards.iter().chain(&f.captions).all(|c| {
                    c["textStyle"]["content"]
                        .as_str()
                        .is_some_and(|s| s.encode_utf16().count() <= 2000)
                })
            })
    }
}

/// 短片不套用普通剧集的 15 秒假设，也不把视频模型的取整余量摊到下一镜。
pub(in crate::files) fn prepare(
    root: &Path,
    dir: &Path,
    input: &FilmDeliveryInput,
    snapshot: &VerifiedFilmDeliverySnapshot,
    ep: &Value,
    warnings: &mut Vec<String>,
) -> AppResult<Prepared> {
    let board = snapshot
        .storyboard
        .as_ref()
        .ok_or_else(|| AppError::invalid("缺少分镜"))?;
    let seconds = board
        .shots
        .last()
        .ok_or_else(|| AppError::invalid("缺少镜头"))?
        .end_sec;
    let (w, h) = size(&input.aspect);
    let mut film = Film {
        input: input.clone(),
        cards: vec![],
        captions: vec![],
        quiet: vec![],
        no_fx: snapshot.commission.sound.as_ref().is_some_and(|s| s.no_sfx),
        notes: format!(
            "{}\n\n{} · {} · {} · {}s\n",
            board.director_plan,
            input.dialect,
            input.resolution()?,
            input.aspect,
            seconds
        ),
    };
    let mut lines = vec![];
    for (i, s) in board.shots.iter().enumerate() {
        let card = is_card(s);
        if !s.subtitle_text.trim().is_empty() {
            let clip = text(s, i, card, w, h);
            if card {
                film.cards.push(clip)
            } else {
                film.captions.push(clip)
            }
        }
        if cues::no_score(&s.music_cue)
            || matches!(
                s.music_cue.trim().trim_end_matches(['。', '.']),
                "无" | "静默" | "静音" | "留白" | "none"
            )
        {
            film.quiet.push((s.start_sec, s.end_sec));
        }
        lines.push(format!(
            "{} · {}–{}s{}\n音效  {}\n配乐  {}\n字幕  {}\n导演  {}",
            s.shot_id,
            s.start_sec,
            s.end_sec,
            if card {
                " · 后期字卡，不生成视频"
            } else {
                ""
            },
            s.ambient_sfx,
            s.music_cue,
            s.subtitle_text,
            s.director_note.as_deref().unwrap_or_default()
        ));
    }
    if !film.cards.is_empty() {
        warnings.push(format!(
            "{} 个静态黑底字幕镜头改由剪辑器排字，保留原时长。请复核字卡上的声音设计。",
            film.cards.len()
        ));
    }
    let mut shots = vec![];
    let mut pending = board.shots.iter().filter(|s| !is_card(s));
    let invalid = || AppError::invalid("分镜与剪辑时码不一致，未创建交付工程");
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .enumerate()
    {
        let mut start = None;
        let mut end = 0.;
        let mut quiet = true;
        let mut dialogue = false;
        for cam in b["camera_shots"].as_array().ok_or_else(invalid)? {
            let s = pending.next().ok_or_else(invalid)?;
            if cam["id"] != s.shot_id {
                return Err(invalid());
            }
            start.get_or_insert(s.start_sec);
            end = s.end_sec;
            quiet &= film.quiet.contains(&(s.start_sec, end));
            dialogue |= !s.dialogue.is_empty();
        }
        let start = start.ok_or_else(invalid)?;
        let length = ((end - start) * 1000.).round() / 1000.;
        let requested = b["generation_duration_sec"].as_f64().ok_or_else(invalid)?;
        if length <= 0. || requested < length || b["target_duration_sec"].as_f64() != Some(length) {
            return Err(invalid());
        }
        shots.push(Shot {
            start,
            length,
            requested,
            quiet,
            dialogue,
            id: format!("node-ep-001-video-{:02}", i + 1),
            relay: false,
            keep_tail: false,
        });
        film.notes.push_str(&format!(
            "\n第 {} 段 · {}–{}s · 申请 {}s · 保留前 {}s",
            i + 1,
            start,
            end,
            requested,
            length
        ));
    }
    if pending.next().is_some() || shots.is_empty() {
        return Err(invalid());
    }
    film.notes.push_str(&format!("\n\n{}", lines.join("\n\n")));
    let summary = Summary {
        episode: 1,
        seconds,
        shots: shots.len(),
        music: None,
        sounds: vec![],
        notes: vec![],
        media_consumption_only: true,
        generation_permitted: false,
    };
    let plan = Plan {
        episode: 1,
        signature: uuid::Uuid::new_v4().simple().to_string(),
        shots,
        film: Some(film),
        cues: vec![],
        music: None,
        window: None,
        summary,
    };
    let mut prep = if input.options.local_sound {
        let mut sound = ep.clone();
        // 拟音仅看单镜明确的声音描述，避免把动作叙述误配为音效。
        for b in sound["video_15s_blocks"].as_array_mut().ok_or_else(invalid)? {
            for c in b["camera_shots"].as_array_mut().ok_or_else(invalid)? {
                c["frame"] = c["sound"].clone();
                c["duration_ms"] =
                    json!(c["end_ms"].as_i64().unwrap_or(0) - c["start_ms"].as_i64().unwrap_or(0));
            }
            b["sound_design"] = Value::Null;
        }
        sound["shotlist_rows"] = json!([]);
        sound["bgm_cue_sheet"] = json!({"music":board.shots.iter().map(|s|&s.music_cue).collect::<Vec<_>>()});
        cues::design(root, dir, &sound, Mode::Director, plan)?
    } else {
        Prepared { plan, media: vec![] }
    };
    let p = &mut prep.plan;
    if let Some(film) = &p.film {
        film.music_window(seconds, &mut p.window);
    }
    if !prep.automatic() {
        warnings.push("已保留剪辑底稿，超出 AI-Canvas 本机自动回填限制，需在剪辑窗口分拆。".into());
    }
    Ok(prep)
}
