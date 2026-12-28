//! `2.0` 声画分镜、多语种音色与双方向配乐归一化子模块。
//!
//! 被 `drama::normalizer` 聚合导出，专注处理 `voice_casting.json`、`drama_pack.json` 与 `music_pack.json`。

use serde_json::{json, Value};

pub use crate::drama::voice_prompt_sanitizer::{
    ensure_voice_prompt_gender, sanitize_timbre_transcript, sanitize_voice_design_prompt,
};

/// 按作品题材、基调与叙事腔调自动推导兜底旁白音色设定（避免每本书千篇一律套用同一个轻松讲书人）。
fn build_book_tailored_narrator(story_bible: &Value) -> Value {
    let blob = format!(
        "{} {} {} {}",
        story_bible.get("series_title").and_then(Value::as_str).unwrap_or(""),
        story_bible.get("genre_and_tone").and_then(Value::as_str).unwrap_or(""),
        story_bible.get("narrative_voice_guide").and_then(Value::as_str).unwrap_or(""),
        story_bible.get("logline").and_then(Value::as_str).unwrap_or(""),
    );
    let has = |keys: &[&str]| keys.iter().any(|k| blob.contains(k));
    let (gender_age, prompt, line) = if has(&["喜剧", "搞笑", "吐槽", "沙雕", "爆笑", "相声", "荒诞"]) {
        (
            "30岁男",
            "一位松弛接地气的成年男性讲书人，使用标准普通话，声音温暖清晰，语速轻快，语气风趣自然、富有节奏感。",
            "这事乍一听离谱得很，可真摊到自己头上，换谁都得先愣三秒，再盘算怎么把场子圆回来。",
        )
    } else if has(&["恐怖", "诡异", "灵异", "民俗", "凶宅", "惊悚", "克苏鲁", "怪谈"]) {
        (
            "35岁男",
            "一位声音低沉微哑的中青年男性讲书人，使用标准普通话，音色沉静有故事感，语速偏慢，语气克制神秘。",
            "夜风顺着门缝钻进来的时候，屋里的指针刚刚停住，没人听见走廊尽头那声极轻的叹息。",
        )
    } else if has(&["西幻", "魔法", "奇幻", "禁魔", "学院", "教廷", "权谋", "宫斗", "悬疑", "推理", "智斗"]) {
        (
            "30岁女",
            "一位声音清冷知性的成年女性讲书人，使用标准普通话，音色清澈沉稳，语速适中，语气冷静克制、富有叙事张力。",
            "刻盘上的指针静止在零位，四周一片寂静，却没人注意到石台边缘那道微微亮起的旧刻痕。",
        )
    } else if has(&["仙侠", "玄幻", "修仙", "武侠", "江湖", "古风", "历史", "朝堂"]) {
        (
            "36岁男",
            "一位声音沉朗醇厚的中青年男性讲书人，使用标准普通话，吐字清晰大气，语速沉稳，语气从容隽永。",
            "风雪掠过青石长阶，旧剑尚未出鞘，山门之外的钟声却已先一步震碎了十年的沉寂。",
        )
    } else if has(&["科幻", "赛博", "末世", "废土", "星际", "机甲"]) {
        (
            "32岁男",
            "一位声音冷静清朗的成年男性讲书人，使用标准普通话，音色干练通透，语速平稳，语气理性克制、富有纪实感。",
            "隔离舱的指示灯在暗处逐一熄灭，系统日志停留在一行无人认领的异常回执上。",
        )
    } else if has(&["言情", "甜宠", "虐恋", "盐选", "情感", "都市爱情", "大女主"]) {
        (
            "28岁女",
            "一位声音温润清透的年轻女性讲书人，使用标准普通话，音色柔和细腻，语速舒缓，语气真挚克制、带画面感。",
            "窗外的雨停在凌晨两点，她把折好的纸页收进口袋，第一次没有回头看那盏亮着的灯。",
        )
    } else {
        (
            "32岁男",
            "一位声音沉稳清晰的成年男性讲书人，使用标准普通话，音色自然耐听，语速适中，语气从容克制、层次分明。",
            "事情真正失控之前往往毫无征兆，直到所有细节拼在一起，才显出背后早已埋好的暗线。",
        )
    };
    json!({
        "character_id": "char-narrator",
        "name": "旁白",
        "role": "旁白 / 讲述人",
        "is_narrator": true,
        "gender_age": gender_age,
        "dialect_tag": "中文·普通话",
        "language_or_dialect": "中文·普通话",
        "voice_design_prompt": prompt,
        "audition_line": line
    })
}

/// 归一化 `drama/voice_casting.json`（自动补齐 `styled_assets` 新角色、多语种/方言标签与试音词）。
pub fn normalize_voice_cast(
    raw: Option<Value>,
    story_bible: &Value,
    styled_assets: Option<&Value>,
) -> Value {
    let mut doc = raw.unwrap_or_else(|| json!({ "narrator_enabled": true, "characters": [] }));
    if doc.get("narrator_enabled").is_none() {
        doc["narrator_enabled"] = json!(true);
    }
    let mut list = doc.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
    if list.is_empty() {
        list = story_bible.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
    }

    let has_narrator = list.iter().any(|c| {
        let nm = c.get("name").or_else(|| c.get("character_name")).and_then(Value::as_str).unwrap_or("").trim();
        c.get("is_narrator").and_then(Value::as_bool).unwrap_or(false)
            || matches!(nm, "旁白" | "叙述" | "叙述者" | "Narrator" | "narrator")
    });
    if !has_narrator {
        list.insert(0, build_book_tailored_narrator(story_bible));
    }

    if let Some(char_sheets) = styled_assets.and_then(|s| s.get("character_sheets")).and_then(Value::as_array) {
        for sheet in char_sheets {
            let s_name = sheet.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if s_name.is_empty() {
                continue;
            }
            let exists = list.iter().any(|c| {
                c.get("name").or_else(|| c.get("character_name")).and_then(Value::as_str).unwrap_or("").trim() == s_name
            });
            if !exists {
                list.push(json!({
                    "character_id": sheet.get("asset_id").and_then(Value::as_str).unwrap_or(""),
                    "name": s_name,
                    "role": sheet.get("role").and_then(Value::as_str).unwrap_or(""),
                    "gender_age": sheet.get("gender_age").and_then(Value::as_str).unwrap_or("")
                }));
            }
        }
    }

    // 合并历史有声书自动补录造成的简称重复行（如 “参会长” vs “参会长（老海参）”）
    let base_of = |v: &Value| -> String {
        v.get("name")
            .or_else(|| v.get("character_name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .split(['（', '('])
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let primary_bases: std::collections::HashSet<String> = list
        .iter()
        .filter(|c| !c.get("voice_only").and_then(Value::as_bool).unwrap_or(false))
        .map(base_of)
        .filter(|b| !b.is_empty())
        .collect();
    list.retain(|c| {
        let is_vo = c.get("voice_only").and_then(Value::as_bool).unwrap_or(false);
        if !is_vo {
            return true;
        }
        let b = base_of(c);
        b.is_empty() || !primary_bases.contains(&b)
    });

    let normalized: Vec<Value> = list
        .into_iter()
        .enumerate()
        .map(|(idx, mut item)| {
            let name = item.get("name").or_else(|| item.get("character_name")).and_then(Value::as_str).unwrap_or("角色").to_string();
            let cid = item.get("character_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("char-{:03}", idx + 1));
            let dialect = item.get("language_or_dialect").or_else(|| item.get("dialect_tag")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("中文·普通话").to_string();
            let raw_design_prompt = [
                item.get("voice_design_prompt"),
                item.pointer("/minimax_speech_2_8/voice_design_prompt"),
                item.get("voice_notes"),
                item.get("vocal_persona_tag"),
            ]
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|prompt| !prompt.trim().is_empty())
                .unwrap_or("");
            let design_prompt = sanitize_voice_design_prompt(&item, raw_design_prompt);
            let raw_primary_line = item
                .pointer("/voice_samples/primary_timbre/transcript")
                .or_else(|| item.get("audition_line"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let primary_line = sanitize_timbre_transcript(raw_primary_line, &name);

            item["character_id"] = json!(cid);
            item["name"] = json!(name);
            item["dialect_tag"] = json!(dialect);
            item["language_or_dialect"] = json!(dialect);
            item["voice_design_prompt"] = json!(design_prompt);
            if let Some(mm) = item.get_mut("minimax_speech_2_8").and_then(Value::as_object_mut) {
                if mm.contains_key("voice_design_prompt") {
                    mm.insert("voice_design_prompt".to_string(), json!(design_prompt));
                }
            }
            if item.get("doubao_tts_2_0").is_none() {
                item["doubao_tts_2_0"] = json!({"voice_id": "zh_male_yangguangqingnian_emo_v2_mars_bigtts", "voice_label": "清爽阳光青年·多情感", "speed": 1.0});
            }
            if item.get("minimax_speech_2_8").is_none() {
                item["minimax_speech_2_8"] = json!({"voice_id": "male-qn-qingse", "voice_label": "青涩接地气青年男声", "speed": 1.0, "emotion": "neutral"});
            }
            if item.get("voice_samples").is_none() {
                item["voice_samples"] = json!({
                    "primary_timbre": {
                        "clip_id": format!("voice-char-{:03}-timbre", idx + 1),
                        "kind": "timbre",
                        "label": "主干参考声纹",
                        "minimax_emotion": "neutral",
                        "vocal_bracket": format!("（人声自然清晰，{}口音）", dialect),
                        "transcript": primary_line
                    },
                    "emotion_clips": []
                });
            } else if let Some(pt) = item.pointer_mut("/voice_samples/primary_timbre").and_then(Value::as_object_mut) {
                pt.insert("transcript".to_string(), json!(primary_line));
            }
            item
        })
        .collect();

    doc["characters"] = json!(normalized);
    doc
}

/// 归一化 `drama/drama_pack.json`（补齐 `dialogue_mode` 与松耦合 `bgm_cue_sheet`）。
pub fn normalize_drama_pack(raw: Option<Value>) -> Option<Value> {
    let mut doc = raw?;
    if let Some(eps) = doc.get_mut("episodes").and_then(Value::as_array_mut) {
        for ep in eps.iter_mut() {
            let title = ep.get("title").or_else(|| ep.get("episode_title")).and_then(Value::as_str).unwrap_or("分集剧本").to_string();
            let script = ep.get("episode_script").or_else(|| ep.get("dehydrated_script")).and_then(Value::as_str).unwrap_or("").to_string();
            let outline = ep.get("episode_outline").or_else(|| ep.get("one_line_conflict")).and_then(Value::as_str).unwrap_or("").to_string();
            let mut blocks = ep.get("video_15s_blocks").or_else(|| ep.get("blocks_15s")).and_then(Value::as_array).cloned().unwrap_or_default();
            for (b_i, blk) in blocks.iter_mut().enumerate() {
                if let Some(obj) = blk.as_object_mut() {
                    let has_subs = obj.get("subshots").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
                    let mode = obj.get("production_mode").and_then(Value::as_str).unwrap_or(if has_subs { "relay_action" } else { "dynamic_clip" });
                    let valid_mode = match mode { "relay_action" | "hybrid_cutaway" if has_subs => mode, "single_15s" => "single_15s", _ => "dynamic_clip" };
                    obj.insert("production_mode".into(), json!(valid_mode));
                    let cm = obj.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
                    obj.insert("continuity_mode".into(), json!(if cm == "continue_tail" { "continue_tail" } else { "independent" }));
                    let nt = obj.get("narrative_time").and_then(Value::as_str).unwrap_or("sequential");
                    obj.insert("narrative_time".into(), json!(if matches!(nt, "simultaneous" | "insert" | "flashback" | "time_skip") { nt } else { "sequential" }));
                    let gen_d = obj.get("generation_duration_sec").or_else(|| obj.get("duration_sec")).and_then(Value::as_u64).unwrap_or(15);
                    obj.entry("generation_duration_sec".to_string()).or_insert_with(|| json!(gen_d));
                    obj.entry("target_duration_sec".to_string()).or_insert_with(|| json!(gen_d as f64));
                    if let Some(subs) = obj.get_mut("subshots").and_then(Value::as_array_mut) {
                        for (s_i, sub) in subs.iter_mut().enumerate() {
                            if let Some(so) = sub.as_object_mut() {
                                so.entry("subshot_id".to_string()).or_insert_with(|| json!(format!("s{:02}-{}", b_i + 1, s_i + 1)));
                                so.entry("index".to_string()).or_insert_with(|| json!(s_i + 1));
                                so.entry("relay_mode".to_string()).or_insert_with(|| json!(if s_i == 0 { "initial" } else { "continue_tail" }));
                                so.entry("generation_duration_sec".to_string()).or_insert_with(|| json!(5));
                            }
                        }
                    }
                }
            }

            ep["title"] = json!(title);
            ep["episode_script"] = json!(script);
            ep["episode_outline"] = json!(outline);
            if ep.get("dialogue_mode").is_none() {
                ep["dialogue_mode"] = json!("audio_video_sync");
            }
            if ep.get("bgm_cue_sheet").is_none() {
                let mut cues = Vec::new();
                let n = blocks.len();
                if n > 0 {
                    let mut starts = Vec::with_capacity(n + 1);
                    let mut acc = 0u64;
                    starts.push(0);
                    for b in &blocks {
                        acc += b.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
                        starts.push(acc);
                    }
                    let fmt_range = |a: u64, b: u64| format!("{:02}:{:02}-{:02}:{:02}", a / 60, a % 60, b / 60, b % 60);
                    let beat_of = |idx: usize| -> String {
                        blocks
                            .get(idx)
                            .and_then(|b| b.get("beat_summary").or_else(|| b.get("summary")))
                            .and_then(Value::as_str)
                            .unwrap_or("剧情推进")
                            .chars()
                            .take(30)
                            .collect()
                    };
                    if n <= 2 {
                        cues.push(json!({
                            "time_range": fmt_range(0, starts[n]),
                            "block_id": if n == 1 { "S01".to_string() } else { format!("S01-S{n:02}") },
                            "anchor_quote": beat_of(0),
                            "action": "整段连续铺底（对白处闪避 -16dB）",
                            "note": "整集一曲贯通，结尾反转处轻停半拍留白"
                        }));
                    } else {
                        let mid = (n / 2).max(1);
                        let end_start = (n - 1).max(mid);
                        cues.push(json!({
                            "time_range": fmt_range(0, starts[mid]),
                            "block_id": if mid == 1 { "S01".to_string() } else { format!("S01-S{mid:02}") },
                            "anchor_quote": beat_of(0),
                            "action": "① 开篇铺垫 · 主氛围底曲连续铺入 (-14dB)",
                            "note": "跨切片保持同一首底曲不切断，对白密集处开启智能闪避 -16dB"
                        }));
                        if end_start > mid {
                            cues.push(json!({
                                "time_range": fmt_range(starts[mid], starts[end_start]),
                                "block_id": if end_start == mid + 1 { format!("S{:02}", mid + 1) } else { format!("S{:02}-S{:02}", mid + 1, end_start) },
                                "anchor_quote": beat_of(mid),
                                "action": "② 剧情转折 · 急停静音留白 1.5s 后切换情绪",
                                "note": "在冲突转折或金句前硬切静音突出反差，随后平滑切入紧张/反差副曲"
                            }));
                        }
                        cues.push(json!({
                            "time_range": fmt_range(starts[end_start], starts[n]),
                            "block_id": format!("S{:02}-S{n:02}", end_start + 1).replace(&format!("S{n:02}-S{n:02}"), &format!("S{n:02}")),
                            "anchor_quote": beat_of(n - 1),
                            "action": "③ 高潮推进与尾钩 · 抬升张力 (-10dB) 并干脆收尾",
                            "note": "配合终镜定格推高节奏或留悬念余音，切勿用无关淡出拖沓"
                        }));
                    }
                }
                ep["bgm_cue_sheet"] = json!({
                    "recommended_mood": "按剧情起承转合连续铺底的纯器乐（独立音轨，后期可自由换曲）",
                    "ducking_db": -16,
                    "cues": cues
                });
            }
            ep["video_15s_blocks"] = json!(blocks);
        }
    }
    Some(doc)
}

/// 归一化 `drama/music_pack.json`（保留 `musical_dna`、Suno `chirp-v6` 与 MiniMax `music-01` 双载荷）。
pub fn normalize_music_pack(raw: Option<Value>) -> Option<Value> {
    let mut doc = raw?;
    if doc.get("selected_direction_id").is_none() {
        doc["selected_direction_id"] = json!("A");
    }
    if let Some(dirs) = doc.get_mut("directions").and_then(Value::as_array_mut) {
        for dir in dirs.iter_mut() {
            if dir.get("musical_dna").is_none() {
                let instr = dir.get("instrumentation_palette").and_then(Value::as_str).unwrap_or("pizzicato strings, acoustic guitar, light percussion");
                let bpm_txt = dir.get("bpm_and_key").and_then(Value::as_str).unwrap_or("108 BPM");
                dir["musical_dna"] = json!({
                    "lead_instruments": [instr],
                    "key_and_mode": bpm_txt,
                    "default_bpm": 108,
                    "style_anchor_en": instr,
                    "mixing_notes": "对白期间自动压低 -16dB；反转点急停静音。"
                });
            }
        }
    }
    Some(doc)
}
