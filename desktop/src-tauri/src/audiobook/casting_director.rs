//! LLM 语义选角导演（Fish Audio 智能音色匹配）。
//!
//! 优先从用户「⭐ 收藏自定义音色库」匹配，再结合 Fish Audio 热门中文音色池，
//! 依据作品画风、角色性别/年龄/性格与代表台词精准选角；容错解析 LLM 多种 JSON 字段形态。

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::audiobook::catalog::load_presets;
use crate::audiobook::saved_voices::list_saved_voices;
use crate::audiobook::script_compiler::is_narrator;
use crate::audiobook::{AudiobookCharacter, AudiobookScript, VoiceCastEntry};
use crate::novel::llm::LLMClient;
use crate::security::audio_config::ResolvedAudioCreds;
use crate::security::role_config::build_routed_http_client;

#[derive(Debug, Clone)]
pub struct FishVoiceCandidate {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub inferred_gender: String,
    pub is_saved: bool,
}

const CASTING_SYSTEM_PROMPT: &str = r#"你是顶级商业有声小说选角导演（Casting Director）。
任务：结合作品题材画风、角色性别/年龄段/人设与代表台词，从候选中文 Fish Audio 音色池中为每个开口角色挑选**最贴合且互不重复**的音色。

铁律：
1. **最高优先级：优先选用标记为 `[⭐用户收藏]` 的音色！** 用户辛苦收藏的音色（如老爷爷、东北话男、央视配音、知性年老女声、跳跳、祁老师等）请优先按性别/年龄/性格精准分配给最匹配的角色；
2. **性别与年龄段严禁错配**：中年男/老年男绝不可选女声、学姐、萝莉、少女或二次元女声；老年女性不可选年轻甜美少女音；
3. 每个角色必须从候选列表中选出真实存在的 32 位十六进制 `voice_id`（不要带 `id=` 前缀），尽量互不重复；
4. 用简短中文写一句 `reason` 说明选角理由（<=18字）。

严格输出单个 JSON Object：
{
  "cast": {
    "旁白": {"voice_id": "59cb5986671546eaa6ca8ae6f29f6d22", "reason": "选用用户收藏的沉稳旁白声线"},
    "角色名": {"voice_id": "...", "reason": "贴合角色年龄与性格"}
  }
}"#;

fn infer_candidate_gender(title: &str, desc: &str) -> String {
    let blob = format!("{title} {desc}").to_ascii_lowercase();
    let f_words = [
        "女", "少女", "御姐", "姐姐", "学姐", "学妹", "萝莉", "甜美", "温婉", "小姐姐",
        "女声", "马娘", "娘", "姬", "妹", "阿姨", "奶奶", "妈妈", "teio", "miku", "female",
    ];
    let m_words = ["男", "大叔", "叔", "少年", "青年男", "男声", "正太", "老头", "爷爷", "先生", "male"];
    let is_f = f_words.iter().any(|k| blob.contains(k));
    let is_m = m_words.iter().any(|k| blob.contains(k));
    if is_f && !is_m {
        "female".to_string()
    } else if is_m && !is_f {
        "male".to_string()
    } else {
        "unknown".to_string()
    }
}

/// 从 Fish Audio 拉取中文音色候选池（仅过滤鬼畜/带货/广告等非叙事噪音）。
pub async fn fetch_fish_voice_candidates(
    creds: &ResolvedAudioCreds,
    proxy_override: &str,
) -> Vec<FishVoiceCandidate> {
    if creds.fish_audio_api_key.trim().is_empty() {
        return Vec::new();
    }
    let presets = load_presets(&creds.workspace_root);
    let banned = presets.fish_banned_voice_keywords;
    let url = format!(
        "{}/model?page_size=80&language=zh&sort_by=task_count",
        creds.fish_audio_base_url.trim_end_matches('/')
    );
    let eff_proxy = if proxy_override.trim().is_empty() {
        &creds.fish_audio_proxy
    } else {
        proxy_override.trim()
    };

    let Ok(client) = build_routed_http_client(&creds.workspace_root, &url, 20, Some(eff_proxy)) else { return Vec::new(); };
    let Ok(resp) = client.get(&url).bearer_auth(creds.fish_audio_api_key.trim()).send().await else { return Vec::new(); };
    let Ok(val) = resp.json::<Value>().await else { return Vec::new(); };
    let Some(arr) = val.get("items").and_then(Value::as_array) else { return Vec::new(); };

    let mut out = Vec::new();
    for it in arr {
        let vid = it.get("_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let title = it.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let desc: String = it.get("description").and_then(Value::as_str).unwrap_or("").replace('\n', " ").chars().take(56).collect();
        let blob = format!("{title} {desc}");
        if vid.is_empty() || title.is_empty() || banned.iter().any(|b| blob.contains(b.as_str())) { continue; }
        let inferred_gender = infer_candidate_gender(&title, &desc);
        out.push(FishVoiceCandidate { id: vid, title, desc, inferred_gender, is_saved: false });
    }
    out
}

fn load_saved_fish_candidates(workspace_root: &Path) -> Vec<FishVoiceCandidate> {
    list_saved_voices(workspace_root)
        .into_iter()
        .filter(|v| v.provider.eq_ignore_ascii_case("fish") && !v.voice_id.trim().is_empty())
        .map(|v| {
            let gender = match v.gender.trim().to_ascii_lowercase().as_str() {
                "male" => "male".to_string(),
                "female" => "female".to_string(),
                _ => infer_candidate_gender(&v.alias, &v.note),
            };
            FishVoiceCandidate {
                id: v.voice_id,
                title: v.alias,
                desc: if v.note.is_empty() { v.fetched_name } else { v.note },
                inferred_gender: gender,
                is_saved: true,
            }
        })
        .collect()
}

fn deterministic_fallback_cast(
    candidates: &[FishVoiceCandidate],
    characters: &[AudiobookCharacter],
) -> HashMap<String, VoiceCastEntry> {
    let males: Vec<&FishVoiceCandidate> = candidates.iter().filter(|c| c.inferred_gender == "male").collect();
    let females: Vec<&FishVoiceCandidate> = candidates.iter().filter(|c| c.inferred_gender == "female").collect();
    let narr_good = ["央视", "旁白", "有声", "故事", "小说", "沉稳", "磁性", "祁老师", "仿真人"];
    let mut used: HashSet<String> = HashSet::new();
    let mut cast = HashMap::new();

    for ch in characters {
        let want_f = ch.gender.eq_ignore_ascii_case("female");
        let primary = if want_f { &females } else { &males };
        let narr = is_narrator(&ch.name);

        // 优先从用户收藏的同性别音色中挑选，再回退公共池
        let picked = if narr {
            primary
                .iter()
                .find(|c| c.is_saved && !used.contains(&c.id) && narr_good.iter().any(|k| c.title.contains(k) || c.desc.contains(k)))
                .or_else(|| primary.iter().find(|c| c.is_saved && !used.contains(&c.id)))
                .or_else(|| primary.iter().find(|c| !used.contains(&c.id) && narr_good.iter().any(|k| c.title.contains(k) || c.desc.contains(k))))
                .or_else(|| primary.iter().find(|c| !used.contains(&c.id)))
                .or_else(|| primary.first())
                .copied()
        } else {
            primary
                .iter()
                .find(|c| c.is_saved && !used.contains(&c.id))
                .or_else(|| primary.iter().find(|c| !used.contains(&c.id)))
                .or_else(|| primary.first())
                .copied()
        };

        if let Some(c) = picked {
            used.insert(c.id.clone());
            cast.insert(
                ch.name.clone(),
                VoiceCastEntry {
                    voice_id: c.id.clone(),
                    voice_name: c.title.clone(),
                    provider: "fish".to_string(),
                    reason: if c.is_saved { "优先选用用户收藏音色".to_string() } else { "按性别与叙事匹配".to_string() },
                },
            );
        } else {
            cast.insert(
                ch.name.clone(),
                VoiceCastEntry {
                    voice_id: String::new(),
                    voice_name: "Fish Default".to_string(),
                    provider: "fish".to_string(),
                    reason: "默认回退".to_string(),
                },
            );
        }
    }
    cast
}

/// 读取当前章节已存在 `cast.json` 中用户手动锁定或来自收藏库的音色，避免重新编译时误覆盖。
pub fn load_user_pinned_cast(
    workspace_root: &Path,
    ep_dir: &Path,
    provider: &str,
) -> Option<HashMap<String, VoiceCastEntry>> {
    let raw = std::fs::read_to_string(ep_dir.join("cast.json")).ok()?;
    let prev = serde_json::from_str::<HashMap<String, VoiceCastEntry>>(&raw).ok()?;
    let saved_ids: HashSet<String> = list_saved_voices(workspace_root)
        .into_iter()
        .filter(|v| v.provider.eq_ignore_ascii_case(provider))
        .map(|v| v.voice_id)
        .collect();
    let pinned: HashMap<String, VoiceCastEntry> = prev
        .into_iter()
        .filter(|(_, e)| {
            e.provider == provider
                && !e.voice_id.trim().is_empty()
                && (e.reason.contains("手动") || saved_ids.contains(&e.voice_id))
        })
        .collect();
    if pinned.is_empty() { None } else { Some(pinned) }
}

/// 调用 LLM 语义选角导演（用户收藏音色置顶优先 + 公共池补充 + 强容错 JSON 解析）。
pub async fn smart_cast_fish_voices(
    workspace_root: &Path,
    proj_dir: Option<&Path>,
    creds: &ResolvedAudioCreds,
    proxy_override: &str,
    script: &AudiobookScript,
) -> HashMap<String, VoiceCastEntry> {
    let mut candidates = load_saved_fish_candidates(workspace_root);
    let saved_ids: HashSet<String> = candidates.iter().map(|c| c.id.clone()).collect();
    for c in fetch_fish_voice_candidates(creds, proxy_override).await {
        if !saved_ids.contains(&c.id) {
            candidates.push(c);
        }
    }
    if candidates.is_empty() {
        return deterministic_fallback_cast(&candidates, &script.characters);
    }

    let fallback = deterministic_fallback_cast(&candidates, &script.characters);
    let cand_map: HashMap<&str, &FishVoiceCandidate> =
        candidates.iter().map(|c| (c.id.as_str(), c)).collect();

    let mut char_payload = Vec::new();
    for ch in &script.characters {
        let samples: Vec<String> = script
            .lines
            .iter()
            .filter(|l| l.speaker == ch.name && !l.sfx_only)
            .take(2)
            .map(|l| l.text.chars().take(42).collect())
            .collect();
        char_payload.push(json!({
            "name": ch.name,
            "gender": ch.gender,
            "role": ch.role,
            "persona": ch.persona,
            "sample_lines": samples,
        }));
    }

    let pool_lines: Vec<String> = candidates
        .iter()
        .take(65)
        .map(|c| {
            let fav_tag = if c.is_saved { "[⭐用户收藏] " } else { "" };
            let desc_part = if c.desc.is_empty() { String::new() } else { format!(" | {}", c.desc) };
            format!("- {fav_tag}voice_id={} | 名称={} | 性别={}{desc_part}", c.id, c.title, c.inferred_gender)
        })
        .collect();

    let user_prompt = format!(
        "作品：《{}》 第{}章（情绪基调：{}）\n\n【需要配音的角色】\n{}\n\n【候选 Fish Audio 中文音色池（请优先选用 [⭐用户收藏]）】\n{}",
        script.series_title,
        script.chapter_num,
        script.mood,
        serde_json::to_string_pretty(&char_payload).unwrap_or_else(|_| "[]".into()),
        pool_lines.join("\n")
    );

    let llm = LLMClient::new(workspace_root, proj_dir.map(|p| p.join("logs")));
    let Ok(val) = llm
        .call_json("fast", "audiobook_fish_casting", CASTING_SYSTEM_PROMPT, &user_prompt, Some(2048))
        .await
    else {
        return fallback;
    };

    // 兼容 LLM 返回 `{"cast": {...}}` 或直接顶层 `{角色名: {...}}`
    let cast_obj = val
        .get("cast")
        .and_then(Value::as_object)
        .or_else(|| val.as_object());
    let Some(cast_obj) = cast_obj else {
        return fallback;
    };

    let mut result = fallback;
    for ch in &script.characters {
        if let Some(entry) = cast_obj.get(&ch.name) {
            let raw_vid = entry
                .get("voice_id")
                .or_else(|| entry.get("voiceId"))
                .or_else(|| entry.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let vid = raw_vid
                .strip_prefix("voice_id=")
                .or_else(|| raw_vid.strip_prefix("id="))
                .unwrap_or(raw_vid)
                .trim();
            let reason = entry
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("语义选角匹配")
                .trim()
                .to_string();
            if let Some(cand) = cand_map.get(vid) {
                let want_m = ch.gender.eq_ignore_ascii_case("male");
                let want_f = ch.gender.eq_ignore_ascii_case("female");
                let conflict = (want_m && cand.inferred_gender == "female")
                    || (want_f && cand.inferred_gender == "male");
                if !conflict {
                    result.insert(
                        ch.name.clone(),
                        VoiceCastEntry {
                            voice_id: cand.id.clone(),
                            voice_name: cand.title.clone(),
                            provider: "fish".to_string(),
                            reason,
                        },
                    );
                }
            }
        }
    }
    result
}
