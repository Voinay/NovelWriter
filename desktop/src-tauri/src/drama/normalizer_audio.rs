//! `2.0` 声画分镜、多语种音色与双方向配乐归一化子模块。
//!
//! 被 `drama::normalizer` 聚合导出，专注处理 `voice_casting.json`、`drama_pack.json` 与 `music_pack.json`。

use serde_json::{json, Value};

fn clean_dialect_phrase(dialect: &str) -> Option<String> {
    let d = dialect.trim();
    if d.is_empty() || d == "中文·普通话" {
        return None;
    }
    let stripped = d.strip_prefix("中文·").unwrap_or(d).trim();
    if stripped.is_empty() || stripped == "普通话" {
        return None;
    }
    if let Some(inner) = stripped.strip_prefix("普通话（").and_then(|s| s.strip_suffix('）')) {
        return Some(inner.trim().to_string());
    }
    Some(stripped.to_string())
}

fn format_gender_prefix(ga: &str, is_female: bool) -> String {
    let clean = ga.replace("（拟人）", "").replace("(拟人)", "").trim().to_string();
    if is_female {
        if clean.is_empty() {
            "女性声音".into()
        } else if clean.ends_with('女') {
            format!("{clean}声")
        } else {
            format!("{clean}女声")
        }
    } else if clean.is_empty() {
        "男性声音".into()
    } else if clean.ends_with('男') {
        format!("{clean}声")
    } else {
        format!("{clean}男声")
    }
}

/// 补齐音色描述中的性别/年龄与方言口音（并修复历史遗留的纯外观文案或重叠词）。
pub fn ensure_voice_prompt_gender(item: &Value, raw_prompt: &str) -> String {
    let mut prompt = raw_prompt
        .trim()
        .replace("女性女声", "女声")
        .replace("男性男声", "男声")
        .replace("（拟人）性", "");
    let role = item.get("role").and_then(Value::as_str).unwrap_or("").trim();
    // 若历史场记把家具外观（如“三人位深棕人造皮沙发、高约八十公分”）误填进了音色词，替换为角色性格/身份
    let looks_visual_only = ["人造皮", "藤条泛黄", "高约", "公分", "包浆", "坐簧塌陷", "侧板漆"]
        .iter()
        .any(|k| prompt.contains(k));
    if looks_visual_only && !role.is_empty() {
        prompt = role.to_string();
    }
    if prompt.is_empty() {
        return prompt;
    }

    let dialect = item
        .get("language_or_dialect")
        .or_else(|| item.get("dialect_tag"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(d_phrase) = clean_dialect_phrase(dialect) {
        let key_token = d_phrase.split(['（', '(', '，', ',']).next().unwrap_or(&d_phrase).trim();
        if !key_token.is_empty() && !prompt.contains(key_token) {
            prompt = format!("{d_phrase}，{prompt}");
        }
    }

    let low = prompt.to_ascii_lowercase();
    let has_gender = ["女声", "女性", "少女", "御姐", "阿姨", "大妈", "奶奶", "老太", "男声", "男性", "少年", "青年男", "大叔", "老头", "大爷", "爷爷", "female", "male", "woman", "man"]
        .iter()
        .any(|k| prompt.contains(k) || low.contains(k));
    if has_gender {
        return prompt;
    }
    let ga = item.get("gender_age").and_then(Value::as_str).unwrap_or("").trim();
    let gender = item.get("gender").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let db_vid = item.pointer("/doubao_tts_2_0/voice_id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let mm_vid = item.pointer("/minimax_speech_2_8/voice_id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();

    let is_female = ga.contains('女')
        || role.contains("女主")
        || role.contains("女配")
        || role.contains("阿姨")
        || role.contains("姐姐")
        || role.contains("母亲")
        || role.contains("少女")
        || gender == "female"
        || db_vid.contains("female")
        || mm_vid.contains("female");
    let is_male = !is_female
        && (ga.contains('男')
            || role.contains("男主")
            || role.contains("男配")
            || role.contains("大爷")
            || role.contains("大叔")
            || role.contains("老头")
            || role.contains("大哥")
            || gender == "male"
            || db_vid.contains("male")
            || mm_vid.contains("male"));

    if !is_female && !is_male {
        return prompt;
    }
    format!("{}，{prompt}", format_gender_prefix(ga, is_female))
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
        list.insert(
            0,
            json!({
                "character_id": "char-narrator",
                "name": "旁白",
                "role": "旁白 / 讲述人",
                "is_narrator": true,
                "dialect_tag": "中文·普通话",
                "language_or_dialect": "中文·普通话",
                "voice_design_prompt": "沉稳克制的讲述人旁白，声线温润自然，吐字清晰，语速平稳娓娓道来，适合长篇小说与广播剧叙述",
                "audition_line": "夜色慢慢沉了下来，街角的路灯亮起一层微弱的暖光，故事正从这里开始。"
            }),
        );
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
                    "speech_style": sheet.get("role").and_then(Value::as_str).unwrap_or("自然口语声线，吐字清晰")
                }));
            }
        }
    }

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
                item.get("speech_style"),
            ]
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|prompt| !prompt.trim().is_empty())
                .unwrap_or("自然口语声线，吐字清晰，贴合角色年龄与地域特征");
            let design_prompt = ensure_voice_prompt_gender(&item, raw_design_prompt);
            let primary_line = item
                .pointer("/voice_samples/primary_timbre/transcript")
                .or_else(|| item.get("audition_line"))
                .or_else(|| item.get("speech_style"))
                .and_then(Value::as_str)
                .unwrap_or("这单事情咱们先把规矩摆在桌面上讲清楚。")
                .to_string();

            item["character_id"] = json!(cid);
            item["name"] = json!(name);
            item["dialect_tag"] = json!(dialect);
            item["language_or_dialect"] = json!(dialect);
            item["voice_design_prompt"] = json!(design_prompt);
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
            let blocks = ep.get("video_15s_blocks").or_else(|| ep.get("blocks_15s")).and_then(Value::as_array).cloned().unwrap_or_default();

            ep["title"] = json!(title);
            ep["episode_script"] = json!(script);
            ep["episode_outline"] = json!(outline);
            if ep.get("dialogue_mode").is_none() {
                ep["dialogue_mode"] = json!("audio_video_sync");
            }
            if ep.get("bgm_cue_sheet").is_none() {
                let mut cues = Vec::new();
                let mut cursor_sec = 0u64;
                for (i, b) in blocks.iter().enumerate() {
                    let dur = b.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
                    let end_sec = cursor_sec + dur;
                    let beat = b.get("beat_summary").or_else(|| b.get("summary")).and_then(Value::as_str).unwrap_or("镜头推进");
                    let anchor: String = beat.chars().take(34).collect();
                    let (action, note) = if i == 0 {
                        ("铺底渐入 (-12dB)", "开场3秒带入氛围，不盖过环境音")
                    } else if i + 1 == blocks.len() {
                        ("反转骤停 → 尾钩重音 (-8dB)", "章末钩子前硬切静音1.5秒，再推悬念尾音")
                    } else {
                        ("人声闪避 (-16dB)", "对白密集段开启剪映“智能闪避”压低配乐")
                    };
                    cues.push(json!({
                        "time_range": format!("{:02}:{:02}-{:02}:{:02}", cursor_sec / 60, cursor_sec % 60, end_sec / 60, end_sec % 60),
                        "block_id": format!("S{:02}", i + 1),
                        "anchor_quote": anchor,
                        "action": action,
                        "note": note
                    }));
                    cursor_sec = end_sec;
                }
                ep["bgm_cue_sheet"] = json!({
                    "recommended_mood": "市井悬疑冷暖反差纯器乐（独立音轨，可自由替换任意本地音乐）",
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
