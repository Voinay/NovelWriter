//! 小说章节 -> 有声读物编译器（支持 100% 原著完整模式：内心独白归属 + 精选 SFX 清单 + 独立拟声替换 + 角色短反应前置）。

use chrono::Utc;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub use crate::audiobook::anti_breath::{
    enforce_anti_breath_rules, format_tts_text, is_narrator, is_pure_onomatopoeia_line,
    sanitize_line_tags, split_narrator_text,
};
use crate::audiobook::catalog::load_presets;
use crate::audiobook::sfx_matcher::{format_sfx_catalog_for_prompt, parse_sfx_cue_value, scan_foley_sfx_library};
use crate::audiobook::verbatim_parser::parse_chapter_verbatim;
use crate::audiobook::{AudiobookCharacter, AudiobookLine, AudiobookScript, VoiceCastEntry};
use crate::novel::llm::LLMClient;
use crate::novel::sync_guard::chapter_text_hash;
use crate::response::{AppError, AppResult};
use crate::security::audio_config::resolve_audio_creds;

const VERBATIM_TAGGER_PROMPT: &str = r#"你是顶级商业多人有声小说（喜马拉雅/猫耳有声剧级）配音导演。
下面是一整章【已拆好编号的原著文本】，你**绝不能删减或改写原文**，只需输出以下 6 项精准 JSON 标注：

1. `mood`：本章情绪（suspense_tension | urban_light | comedy_quirky | warm_emotional | epic_action | none）；
2. `characters`：仅列出本章**真正开口说话或有内心独白/遗言念白**的角色（含"旁白"；0台词纯龙套或标为无对白的哑巴角色不要列出，除非明确是其内心独白）。**命名铁律：优先严格使用下方【全剧规范角色花名册】里的标准名（原文用外号/简称必须归并到对应标准名，严禁同一人起两个名字）；仅当正文出现花名册外的新发声人物（如未露面中介、电话老板、路人）时才可新增说话人名**；标明 `gender`(male/female)、`role`(narrator/protagonist/supporting)与年龄/性格声线 `persona`（旁白默认推荐温润沉稳讲书人声线）；
3. `dialogue_cast`：仅针对 `is_dialogue: true` 的编号，给出说话人 `speaker` 与 0~2 个表演标签 `tags`（仅限 [shouting], [nervous], [whispering], [soft tone], [excited], [angry], [laughing], [calm], [surprised], [sad]）；
4. `thought_cast`：**纯心里话 / 纯第一人称内心独白 / 书信遗言念白**！仅当整条文本**纯属某角色心理念白或手写信/遗言**（不含第三人称动作描写）时才填 `{"编号": {"speaker": "角色名", "tags": ["soft tone"], "pause_ms": 420}}`；**严禁将包含第三人称主语动作描写（如“他把胶带卷揣回兜里，开始检查柜子”“陆拾把手收回来，深呼吸三次”）的段落标为 `thought_cast`，此类必须留给 `旁白`**；
5. `sfx_cues` & `sfx_only_ids`：
   - 从下方提供的【可用标准音效清单】中挑选 **6~12 处**与该句内容**严格发生在该时刻**的物理动作/环境编号填入 `sfx_cues`（严禁错位：如大白天绝不可标 `夏夜虫鸣`、断电绝不可标 `水缸冒泡`、没开门绝不可标 `木门打开`；必须直接选用清单里的精确名称，宁缺毋滥）；支持写对象 `{"cue": "猫叫", "pos": "middle", "anchor": "野猫叫"}` 标明动作发生在句首(`start`)/句中(`middle`)/句尾(`end`)及原文触发词 `anchor`；
   - 若某编号是**独立成行/独立短句的纯拟声词**（例如整段只有 `咚。` / `咔哒。`），且清单里有对应音效（如 `深沉重音_咚`），把该编号加入 `sfx_only_ids` 数组，让系统直接用震撼真实音效替代人声念出；
6. `inline_reactions`：若某旁白句中出现 `某人"啊/咦/啧/哼"了一声`（如 `她"啊"了一声——不是尖叫……`），填 `{"编号": {"speaker": "沈潮生", "utterance": "啊？"}}`（用 `？` 引导二声短促惊诧，用 `！` 引导四声），系统将在该旁白前用角色本人声线紧凑插入这声短促反应音，同时保持原著一字不删！

严格输出单个 JSON Object：
{
  "title": "本集章节标题",
  "mood": "comedy_quirky",
  "characters": [{"name": "旁白", "gender": "male", "role": "narrator", "persona": "温润沉稳的有声书讲书人"}],
  "dialogue_cast": {"2": {"speaker": "周律师", "tags": ["calm"]}},
  "thought_cast": {"48": {"speaker": "沈潮生", "tags": ["soft tone"], "pause_ms": 420}},
  "sfx_cues": {"15": {"cue": "敲木门", "pos": "start", "anchor": "敲门"}, "17": {"cue": "木门打开", "pos": "middle", "anchor": "推门"}, "60": "深沉重音_咚"},
  "sfx_only_ids": ["60"],
  "inline_reactions": {"22": {"speaker": "沈潮生", "utterance": "啊？"}}
}"#;

const TEASER_SYSTEM_PROMPT: &str = r#"你是商业多人有声小说预告片导演，负责把章节精编为 50~65 秒闭眼可听懂的高光试听切片。
规则：1) 旁白必须交代人物与画面再引出对白，严禁无铺垫空降台词；2) 聚焦 1~2 场核心戏、最多 3~4 个角色；3) 旁白零标签且每句 <= 22 字；4) 从标准音效库标出 2~4 处物理 sfx_cue 与 bgm_cue（climax_mute / scene_break_silence / ending_return）。
严格输出 JSON Object：{"title":"...","mood":"...","characters":[...],"lines":[{"scene":1,"speaker":"旁白","text":"...","tags":[],"bgm_cue":"normal","sfx_cue":"","gap_after_ms":240}]}"#;

/// 按性别与角色定位为每个角色自动分配互不重复的豆包 Seed-TTS 3.0 官方音色。
pub fn auto_assign_doubao_voices(
    workspace_root: &Path,
    characters: &[AudiobookCharacter],
) -> HashMap<String, VoiceCastEntry> {
    let presets = load_presets(workspace_root);
    let voices = presets.doubao_v3_voices;
    let mut used: HashSet<String> = HashSet::new();
    let mut cast = HashMap::new();

    for ch in characters {
        let gender = ch.gender.to_ascii_lowercase();
        let role = if is_narrator(&ch.name) { "narrator".to_string() } else { ch.role.to_ascii_lowercase() };
        let picked = voices
            .iter()
            .find(|v| !used.contains(&v.id) && v.gender == gender && v.role == role)
            .or_else(|| voices.iter().find(|v| !used.contains(&v.id) && v.gender == gender))
            .or_else(|| voices.iter().find(|v| !used.contains(&v.id)))
            .or_else(|| voices.first());
        if let Some(v) = picked {
            used.insert(v.id.clone());
            cast.insert(
                ch.name.clone(),
                VoiceCastEntry {
                    voice_id: v.id.clone(),
                    voice_name: v.name.clone(),
                    provider: "doubao".to_string(),
                    reason: v.description.clone(),
                },
            );
        }
    }
    cast
}

/// 为阿里百炼 Qwen TTS 或自定义 OpenAI 兼容 TTS 生成默认角色音色表。
pub fn auto_assign_generic_voices(
    provider: &str,
    characters: &[AudiobookCharacter],
    custom_default_voice: &str,
) -> HashMap<String, VoiceCastEntry> {
    if provider == "qwen" {
        let qwen_voices = [
            ("longanlufeng", "龙安陆风（沉稳男声）"),
            ("longanlingxin", "龙安灵心（青年男声）"),
            ("longanlingxi", "龙安灵汐（灵动女声）"),
        ];
        return characters
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                let (vid, vname) = if ch.gender.eq_ignore_ascii_case("female") { qwen_voices[2] } else { qwen_voices[i % 2] };
                (ch.name.clone(), VoiceCastEntry { voice_id: vid.into(), voice_name: vname.into(), provider: "qwen".into(), reason: "默认百炼声线".into() })
            })
            .collect();
    }
    let v = if custom_default_voice.trim().is_empty() { "alloy" } else { custom_default_voice.trim() };
    characters
        .iter()
        .map(|ch| (ch.name.clone(), VoiceCastEntry { voice_id: v.into(), voice_name: format!("Custom ({v})"), provider: "custom".into(), reason: "自定义声线".into() }))
        .collect()
}

fn read_bible_context(proj_dir: &Path, slug: &str) -> (String, String) {
    let mut series_title = slug.to_string();
    let mut roster: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Ok(raw) = fs::read_to_string(proj_dir.join("story_bible.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(t) = v.get("series_title").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                series_title = t.to_string();
            }
            if let Some(chars) = v.get("characters").and_then(Value::as_array) {
                for c in chars {
                    let nm = c.get("name").and_then(Value::as_str).unwrap_or("").trim();
                    if nm.is_empty() || !seen.insert(nm.to_string()) { continue; }
                    let role = c.get("role").and_then(Value::as_str).unwrap_or("");
                    roster.push(format!("- {nm}（{role}）"));
                }
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(proj_dir.join("drama").join("styled_assets.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(sheets) = v.get("character_sheets").and_then(Value::as_array) {
                for s in sheets {
                    let nm = s.get("name").and_then(Value::as_str).unwrap_or("").trim();
                    if nm.is_empty() { continue; }
                    let aliases: Vec<&str> = s.get("aliases").and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).filter(|x| !x.trim().is_empty()).collect())
                        .unwrap_or_default();
                    let role = s.get("role").and_then(Value::as_str).unwrap_or("");
                    let alias_note = if aliases.is_empty() { String::new() } else { format!("，别名：{}", aliases.join("/")) };
                    if seen.insert(nm.to_string()) {
                        roster.push(format!("- {nm}（{role}{alias_note}）"));
                    } else if !alias_note.is_empty() {
                        roster.push(format!("- {nm}别名补充：{alias_note}"));
                    }
                }
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(proj_dir.join("drama").join("voice_casting.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(chars) = v.get("characters").and_then(Value::as_array) {
                for c in chars {
                    let nm = c.get("name").and_then(Value::as_str).unwrap_or("").trim();
                    if nm.is_empty() || is_narrator(nm) { continue; }
                    let muted = c.get("no_dialogue").and_then(Value::as_bool).unwrap_or(false);
                    let role = c.get("role").and_then(Value::as_str).unwrap_or("");
                    let tag = if muted { "【无对白/静音】" } else { "" };
                    if seen.insert(nm.to_string()) {
                        roster.push(format!("- {nm}（{role}）{tag}"));
                    } else if muted {
                        roster.push(format!("- {nm}：{tag}（仅当有明确内心独白时才分配声音）"));
                    }
                }
            }
        }
    }
    let summary = if roster.is_empty() {
        String::new()
    } else {
        format!("【全剧规范角色花名册（必须优先沿用此标准名）】：\n{}", roster.join("\n"))
    };
    (series_title, summary)
}

fn parse_string_vec(entry: Option<&Value>, key: &str) -> Vec<String> {
    entry
        .and_then(|e| e.get(key))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

/// 编译整章有声读物：`mode == "full"` 100% 一字不删朗读全文；`mode == "teaser"` 生成 55s 试听切片。
pub async fn compile_chapter_script(
    workspace_root: &Path,
    proj_dir: &Path,
    slug: &str,
    chapter_num: u32,
    mode: &str,
    target_duration_sec: u32,
) -> AppResult<AudiobookScript> {
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    let chapter_text = fs::read_to_string(&ch_path)
        .map_err(|_| AppError::not_found(format!("找不到第 {chapter_num} 章正文文件")))?;
    let (series_title, bible_summary) = read_bible_context(proj_dir, slug);
    let llm = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let creds = resolve_audio_creds(workspace_root);
    let sfx_entries = scan_foley_sfx_library(workspace_root, &creds.sfx_library_dir);
    let sfx_list_str = format_sfx_catalog_for_prompt(&sfx_entries);

    if mode.eq_ignore_ascii_case("teaser") {
        let excerpt: String = chapter_text.chars().take(6000).collect();
        let prompt = format!(
            "作品：《{series_title}》第 {chapter_num} 章\n目标时长：{target_duration_sec}秒\n{bible_summary}\n【可用标准音效清单】{sfx_list_str}\n\n【原文】\n{excerpt}"
        );
        let val = llm.call_json("fast", &format!("audiobook_teaser_ch_{chapter_num:03}"), TEASER_SYSTEM_PROMPT, &prompt, Some(4096)).await?;
        let raw_script = AudiobookScript {
            schema_version: "4.3".to_string(),
            project_slug: slug.to_string(),
            chapter_num,
            series_title: series_title.clone(),
            title: val.get("title").and_then(Value::as_str).unwrap_or(&format!("《{series_title}》第{chapter_num}章")).to_string(),
            mood: val.get("mood").and_then(Value::as_str).unwrap_or("urban_light").to_string(),
            mode: "teaser".to_string(),
            target_duration_sec,
            characters: val.get("characters").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
            lines: val.get("lines").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
            source_chapter_hash: chapter_text_hash(&chapter_text),
            compiled_at: Utc::now().to_rfc3339(),
        };
        return Ok(enforce_anti_breath_rules(workspace_root, raw_script));
    }

    // === 默认：完整原文无删减模式（100% 保留原文每一字，支持内心独白、精准音效清单、独立拟声词替换与短反应前置） ===
    let segments = parse_chapter_verbatim(&chapter_text);
    if segments.is_empty() {
        return Err(AppError::invalid("章节正文为空，无法编译有声读物"));
    }
    let seg_json = serde_json::to_string(&segments).unwrap_or_else(|_| "[]".to_string());
    let prompt = format!(
        "作品名：《{series_title}》第 {chapter_num} 章（完整原文无删减有声书，共 {} 段）\n{bible_summary}\n【可用标准音效清单（请直接选用下列精确名称）】\n{sfx_list_str}\n\n【已编号原文列表】\n{seg_json}",
        segments.len()
    );
    let val = llm
        .call_json("fast", &format!("audiobook_verbatim_tag_ch_{chapter_num:03}"), VERBATIM_TAGGER_PROMPT, &prompt, Some(4096))
        .await?;

    let dialogue_cast = val.get("dialogue_cast").and_then(Value::as_object);
    let thought_cast = val.get("thought_cast").and_then(Value::as_object);
    let sfx_cues = val.get("sfx_cues").and_then(Value::as_object);
    let inline_reactions = val.get("inline_reactions").and_then(Value::as_object);
    let sfx_only_set: HashSet<String> = val
        .get("sfx_only_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from).or_else(|| x.as_u64().map(|n| n.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let mut lines = Vec::with_capacity(segments.len() + 4);
    for seg in &segments {
        let id_str = seg.id.to_string();

        // 若该旁白句带角色短促反应（如 她"啊"了一声），在其前面无缝插入该角色本人的极短反应音
        if !seg.is_dialogue {
            if let Some(react) = inline_reactions.and_then(|m| m.get(&id_str)) {
                let rsp = react.get("speaker").and_then(Value::as_str).unwrap_or("").trim();
                let utt = react.get("utterance").and_then(Value::as_str).unwrap_or("").trim();
                if !rsp.is_empty() && !is_narrator(rsp) && !utt.is_empty() && utt.chars().count() <= 4 {
                    lines.push(AudiobookLine {
                        index: lines.len(),
                        scene: seg.scene,
                        speaker: rsp.to_string(),
                        text: utt.to_string(),
                        tags: vec!["surprised".to_string()],
                        bgm_cue: "normal".to_string(),
                        sfx_cue: String::new(),
                        sfx_position: "auto".to_string(),
                        sfx_anchor: String::new(),
                        sfx_only: false,
                        inner_thought: false,
                        speed: 1.05,
                        gap_after_ms: 55,
                    });
                }
            }
        }

        let thought_entry = thought_cast.and_then(|m| m.get(&id_str));
        let (speaker, tags, inner_thought, custom_pause) = if let Some(te) = thought_entry {
            let sp = te.get("speaker").and_then(Value::as_str).unwrap_or("旁白").trim().to_string();
            let tgs = parse_string_vec(Some(te), "tags");
            let pause = te.get("pause_ms").and_then(Value::as_u64).map(|v| v as u32);
            (if sp.is_empty() { "旁白".to_string() } else { sp }, tgs, true, pause)
        } else if seg.is_dialogue {
            let entry = dialogue_cast.and_then(|m| m.get(&id_str));
            let sp = entry.and_then(|e| e.get("speaker")).and_then(Value::as_str).unwrap_or("旁白").trim().to_string();
            let tgs = parse_string_vec(entry, "tags");
            (if sp.is_empty() { "旁白".to_string() } else { sp }, tgs, false, None)
        } else {
            ("旁白".to_string(), Vec::new(), false, None)
        };

        let (sfx_cue, sfx_position, sfx_anchor) = parse_sfx_cue_value(sfx_cues.and_then(|m| m.get(&id_str)));
        let sfx_only = sfx_only_set.contains(&id_str) && !sfx_cue.is_empty() && is_pure_onomatopoeia_line(&seg.text);
        let gap_ms = custom_pause.unwrap_or(if seg.paragraph_end { 360 } else { 180 });

        lines.push(AudiobookLine {
            index: lines.len(),
            scene: seg.scene,
            speaker,
            text: seg.text.clone(),
            tags,
            bgm_cue: "normal".to_string(),
            sfx_cue,
            sfx_position,
            sfx_anchor,
            sfx_only,
            inner_thought,
            speed: if inner_thought { 0.96 } else { 1.0 },
            gap_after_ms: gap_ms,
        });
    }

    let raw_script = AudiobookScript {
        schema_version: "4.3".to_string(),
        project_slug: slug.to_string(),
        chapter_num,
        series_title: series_title.clone(),
        title: val.get("title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from).unwrap_or_else(|| format!("《{series_title}》第{chapter_num}章")),
        mood: val.get("mood").and_then(Value::as_str).unwrap_or("urban_light").to_string(),
        mode: "full".to_string(),
        target_duration_sec: (lines.len() as u32 * 5).max(60),
        characters: val.get("characters").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
        lines,
        source_chapter_hash: chapter_text_hash(&chapter_text),
        compiled_at: Utc::now().to_rfc3339(),
    };
    Ok(enforce_anti_breath_rules(workspace_root, raw_script))
}
