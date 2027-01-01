//! 从摄影镜头的局部时间、拟音词典和音乐提示生成提示点。负向描述不触发拟音。
use super::*;
use crate::audiobook::{
    catalog::{load_presets, scan_bgm_library},
    sfx_matcher::SfxEntry,
};
use crate::security::audio_config::resolve_audio_creds;
use regex::Regex;

fn any(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.contains(w))
}
pub(super) fn no_score(s: &str) -> bool {
    any(
        &s.to_lowercase(),
        &[
            "无配乐",
            "不使用配乐",
            "无音乐",
            "不要配乐",
            "不用配乐",
            "无背景音乐",
            "无bgm",
            "no music",
            "no score",
            "no bgm",
            "纯环境声",
        ],
    )
}

pub(super) fn quiet(ep: &Value, b: &Value, i: usize) -> bool {
    let sheet = &ep["bgm_cue_sheet"];
    if no_score(sheet["recommended_mood"].as_str().unwrap_or(""))
        || no_score(ep["shotlist_rows"][i]["audio"].as_str().unwrap_or(""))
    {
        return true;
    }
    action_applies(ep, b, i, |s| no_score(s) || mute(s))
}

fn mute(s:&str) -> bool {
    any(s,&["全段静音", "整段留白", "全程静默", "hard_mute"])
}

/// 明确要求全场静音的任务不接入前段余响。
pub(super) fn full_mute(ep:&Value,b:&Value,i:usize)->bool {
    action_applies(ep, b, i, mute)
}

fn action_applies(ep:&Value,b:&Value,i:usize, applies:impl Fn(&str)->bool)->bool {
    let num = |s:&str| s.strip_prefix(['T','S'])?.parse::<usize>().ok();
    ep["bgm_cue_sheet"]["cues"].as_array().into_iter().flatten().any(|c| {
        let range = c["block_id"].as_str().unwrap_or("");
        let (a,z)=range.split_once('-').unwrap_or((range,range));
        let ids = num(a).zip(num(z)).is_some_and(|(a,z)| (a..=z).contains(&(i+1)));
        let keys=c["block_keys"].as_array().is_some_and(|keys|b["row_id"].is_string() && keys.contains(&b["row_id"]));
        (ids || keys) && applies(c["action"].as_str().unwrap_or(""))
    })
}

fn select_music(
    root: &Path,
    dir: &Path,
    ep: &Value,
    mode: Mode,
    plan: &mut Plan,
) -> Option<(String, std::path::PathBuf)> {
    if mode == Mode::Effects || (mode == Mode::Director && plan.shots.iter().all(|s| s.quiet)) {
        plan.summary.notes.push("按后期设置或导演静默要求保留现场声。".into());
        return None;
    }
    if mode == Mode::Score && plan.shots.iter().any(|s| s.quiet) {
        plan.summary.notes.push("已选择另加配乐，覆盖导演稿中的无配乐建议。".into());
    }
    let context = format!("{} {} {}", ep["bgm_cue_sheet"], ep["episode_outline"], ep["title"]).to_lowercase();
    let presets = load_presets(root);
    let mood = presets
        .bgm_moods
        .iter()
        .filter(|m| m.id != "none")
        .max_by_key(|m| m.keywords.iter().filter(|w| context.contains(&w.to_lowercase())).count())
        .filter(|m| m.keywords.iter().any(|w| context.contains(&w.to_lowercase())));
    let mut choices = vec![];
    for t in scan_bgm_library(root, dir) {
        let low = t.id.to_lowercase();
        if any(&low, &["song", "vocal", "人声", "主题曲", "演唱", "歌词"]) {
            continue;
        }
        let tagged =
            presets.bgm_moods.iter().any(|m| m.keywords.iter().any(|w| low.contains(&w.to_lowercase())));
        let theme = if any(&low, &["haunted", "horror", "恐怖", "惊悚"]) {
            Some("suspense_tension")
        } else if any(&low, &["battle", "combat", "激战", "战争"]) {
            Some("epic_action")
        } else {
            None
        };
        if theme.is_some_and(|id| !mood.is_some_and(|m| m.id == id)) {
            continue;
        }
        let rank = if context.contains(&t.name.to_lowercase()) {
            3
        } else if tagged && mood.is_some_and(|m| m.id == t.mood) {
            2
        } else if mode == Mode::Score && !tagged && any(&low, &["bed", "instrumental", "纯音乐", "配乐"]) {
            1
        } else {
            continue;
        };
        choices.push((rank, t))
    }
    choices.sort_by_key(|(rank, t)| (std::cmp::Reverse(*rank), t.id.clone()));
    let Some((rank, t)) = choices.first() else {
        plan.summary.notes.push("曲库中没有匹配的器乐曲，未添加音乐。".into());
        return None;
    };
    if *rank == 1 {
        plan.summary.notes.push("未找到情绪标签匹配，使用器乐底床试配，请审听。".into())
    }
    Some((t.name.clone(), t.path.clone().into()))
}

fn pick<'a>(text: &str, lib: &'a [SfxEntry]) -> Option<&'a SfxEntry> {
    let aliases = [
        ("老座钟报时", &["碰钟", "击钟", "撞钟", "鸣钟", "clock chime", "bell rings"][..]),
        ("衣服摩擦", &["衣料", "摩擦声", "绒毛接触", "衣摆", "衣角", "布料", "cloth rustle"]),
        ("翻书翻页", &["翻页", "turns the page"]),
        ("敲木门", &["knocks on the door"]),
        ("雷声轰鸣", &["thunder rolls"]),
        ("手机震动", &["phone vibrates"]),
    ];
    let mut text = text.to_lowercase();
    if any(&text, &["碰到", "触碰", "撞上", "敲响", "敲出"]) && text.contains('钟') {
        text.push_str(" 敲钟")
    }
    if any(&text, &["绒", "衣", "布料"]) && any(&text, &["擦过", "碰到", "刚碰", "靠回", "轻触"])
    {
        text.push_str(" 衣服摩擦")
    }
    let alias = aliases.iter().find(|(_, keys)| any(&text, keys)).map(|a| a.0);
    lib.iter()
        .filter_map(|s| {
            let size = s
                .triggers
                .iter()
                .chain([&s.name])
                .filter(|w| w.chars().count() >= 2 && text.contains(&w.to_lowercase()))
                .map(|w| w.chars().count())
                .max()
                .unwrap_or(0);
            (size > 0 || alias == Some(&s.name)).then_some((size, s))
        })
        .max_by_key(|(k, _)| *k)
        .map(|(_, s)| s)
}

fn detect<'a>(ep: &Value, plan: &Plan, lib: &'a [SfxEntry]) -> Vec<(f64, f64, &'a SfxEntry, bool)> {
    let time = Regex::new(r"(\d+(?:\.\d+)?)\s*(?:秒|s\b)").unwrap();
    let repeat = Regex::new(r"第[二三四五六七八九十2-9]声|再次响|再响").unwrap();
    let mut hits = vec![];
    for (i, shot) in plan.shots.iter().enumerate() {
        let b = &ep["video_15s_blocks"][i];
        let mut spans = vec![];
        if let Some(cams) = b["camera_shots"].as_array() {
            for c in cams {
                spans.push((
                    c["start_ms"].as_f64().unwrap_or(0.) / 1000.,
                    c["duration_ms"].as_f64().unwrap_or(shot.length * 1000.) / 1000.,
                    c["frame"].as_str().unwrap_or(""),
                ));
            }
        }
        for val in [&ep["shotlist_rows"][i]["audio"], &b["sound_design"]] {
            if let Some(text) = val.as_str().filter(|s| !s.is_empty()) {
                spans.push((0., shot.length, text))
            }
        }
        if spans.is_empty() {
            spans.push((0., shot.length, b["beat_summary"].as_str().unwrap_or("")))
        }
        for (start, len, text) in spans {
            let len = len.min(shot.length - start);
            if start < 0. || len <= 0. {
                continue;
            }
            let mut last = None;
            let parts: Vec<_> =
                text.split(['；', '。', ';', '！', '\n']).filter(|s| !s.trim().is_empty()).collect();
            for (idx, part) in parts.iter().enumerate() {
                let visible = part
                    .split(['，', ','])
                    .filter(|item| {
                        !any(
                            &item.to_lowercase(),
                            &[
                                "禁止",
                                "没有",
                                "无声",
                                "不响",
                                "未响",
                                "未见",
                                "无钟",
                                "不要",
                                "听不见",
                                "不再",
                                "无音",
                                "静默",
                                "silent",
                                "no ",
                                "without ",
                            ],
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("，");
                if visible.is_empty() || any(part, &["但没有声音", "没有响", "没有发出", "动作无声"])
                {
                    continue;
                }
                let Some(sound) = pick(&visible, lib).or_else(|| last.filter(|_| repeat.is_match(&visible)))
                else {
                    continue;
                };
                let follows = idx > 0 && time.is_match(part) && last.is_none();
                last = Some(sound);
                let offset = time
                    .captures(part)
                    .and_then(|m| m[1].parse::<f64>().ok())
                    .unwrap_or(len * (idx as f64 + 0.32) / parts.len() as f64);
                if offset >= len {
                    continue;
                }
                let at = shot.start + start + offset;
                if hits.iter().any(|(t, _, s, _): &(f64, f64, &SfxEntry, bool)| {
                    s.name == sound.name && (at - t).abs() < 0.45
                }) {
                    continue;
                }
                hits.push((
                    at,
                    (shot.start + shot.length - at).min(if sound.kind == "ambience" { len } else { 2.4 }),
                    sound,
                    follows,
                ));
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits
}

pub(super) fn design(root: &Path, proj: &Path, ep: &Value, mode: Mode, mut plan: Plan) -> AppResult<Prepared> {
    let creds = resolve_audio_creds(root);
    let mut media = vec![];
    let episode = plan.episode;
    let intent = story::read(proj, &mut plan)?;
    let mut add = |base: &Path, path: &Path, expected: Option<&str>| -> AppResult<String> {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "wav" | "mp3" | "m4a" | "flac" | "ogg") {
            return Err(AppError::invalid("后期素材扩展名无效"));
        }
        let src = MediaSource::plan(base, path, 32 * 1024 * 1024)?
            .ok_or_else(|| AppError::archive("后期素材不可用、越界或大于 32 MiB"))?;
        if expected.is_some_and(|hash| hash != src.sha256()) {
            return Err(AppError::archive("选用的配乐已改变，请核实后重新选用"));
        }
        let id = format!("nw-ep{}-{}", episode, &src.sha256()[..20]);
        if !media.iter().any(|(k, _, _)| *k == id) {
            media.push((id.clone(), format!("post/{id}.{ext}"), src));
        }
        Ok(id)
    };
    if intent.planned {
        if mode != Mode::Effects && (mode == Mode::Score || !plan.shots.iter().all(|s|s.quiet)) {
            if let Some((title,path,sha)) = story::pinned(proj,&intent,&mut plan)? {
                plan.music = Some((add(proj,&path,Some(&sha))?,title.clone()));
                plan.summary.music = Some(title);
            }
        }
    } else if let Some((title, path)) = select_music(root, &creds.bgm_library_dir, ep, mode, &mut plan) {
        plan.music = Some((add(&creds.bgm_library_dir, &path,None)?, title.clone()));
        plan.summary.music = Some(title);
    }
    if mode == Mode::Score {
        for shot in &mut plan.shots {
            shot.quiet = false
        }
    }
    let lib = if intent.no_fx || plan.film.as_ref().is_some_and(|f|f.no_fx) { vec![] } else { crate::drama::story_score::current_library(root) };
    let found = detect(ep, &plan, &lib);
    let mut ids = std::collections::HashMap::new();
    let mut attacks = std::collections::HashMap::new();
    for ((at, length, sound, after_action), detail, mut tail) in story::align(&intent,ep,&mut plan,&lib,found) {
        if plan.cues.len() >= 80 || ids.len() >= 16 {
            plan.summary.notes.push("拟音较多，已限制素材数量。".into());
            break;
        }
        let id = if let Some(v) = ids.get(&sound.path) {
            String::clone(v)
        } else {
            let v = add(&creds.sfx_library_dir, &sound.path,None)?;
            ids.insert(sound.path.clone(), v.clone());
            v
        };
        plan.summary.sounds.push(format!("{at:.2}s · {}", sound.name));
        let ambience = sound.kind == "ambience";
        let (offset, end) = if ambience {
            (0., length)
        } else {
            let measured = *attacks.entry(id.clone()).or_insert_with(|| super::timing::attack(&sound.path));
            if measured.is_none() { tail = None; }
            measured.unwrap_or((0., 2.4))
        };
        plan.cues.push(Cue {
            id,
            name: sound.name.clone(),
            at,
            length: if tail.is_some() { 2.4 } else { length }.min(end - offset),
            tail,
            ambience,
            detail,
            offset,
            after_action,
        });
    }
    if plan.cues.is_empty() {
        plan.summary.notes.push("没有高置信度的拟音匹配，保留原片声音。".into())
    }
    Ok(Prepared { plan, media })
}
