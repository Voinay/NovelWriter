//! `nw-music-pack/2.0` 双方向免版税配乐与角色音色主题曲编译及编辑保存。
//!
//! 1:1 对齐磁盘现有 `music_pack.json`（含 `musical_dna`、`suno_api.payload`、`minimax_music_api.payload`），
//! 并支持在界面直接修改主奏乐器、BPM、`-16dB` 闪避分贝、急停静音点、主题曲歌词与选定主推方向。

use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::LLMClient;
use crate::novel::presets::load_creation_profile;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

/// 清洗潜在商业版权指名词汇，确保 100% 原创音乐学描述。
pub fn sanitize_copyright_terms(raw: &str) -> String {
    let banned = [
        "周杰伦", "林俊杰", "陈奕迅", "久石让", "泽野弘之", "坂本龙一", "Hans Zimmer", "火影忍者", "鬼灭之刃", "原神",
    ];
    let mut out = raw.to_string();
    for term in banned {
        let re = Regex::new(&regex::escape(term)).unwrap();
        out = re.replace_all(&out, "original cinematic ensemble").into_owned();
    }
    out
}

/// 生成标准 `nw-music-pack/2.0` 双方向配乐与角色主题曲包。
pub async fn compile_music_pack(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    voice_cast: &Value,
    episode_count: usize,
) -> AppResult<Value> {
    let lead_char = voice_cast.pointer("/characters/0").cloned().unwrap_or_else(|| json!({"name": "主角"}));
    let profile = load_creation_profile(proj_dir, bible);

    let sys = format!(
        "你是院线级配乐总监兼 Suno (`chirp-v6`) / MiniMax Music (`music-01`) 专家。当前作品目标语言代码为 `{}`（主题曲 `lyrics` 请使用该目标语言创作！）。\n\
请设计 **Direction A（原生剧情器乐母题风）** 与 **Direction B（反差网感律动潮酷风）** 两套可选配乐方案，严禁出现任何商业 OST 或歌手名。\n\
每套方向包含：",
        profile.content_language
    );
    let sys = format!(
        "{sys}\n\
1. `musical_dna`: `lead_instruments`（3件标志乐器）、`key_and_mode`、`default_bpm`、`mixing_notes`；\n\
2. `pure_instrumental_beds`: 纯音乐循环底床（避开人声中频）；\n\
3. `episode_scene_cues`: 覆盖前 {episode_count} 集的情景卡点（含 `dialogue_ducking_db: -16` 与 `hard_mute_points` 反转静音点）；\n\
4. `character_vocal_songs`: 绑定主角声线特征的原创角色主题曲；`lyrics` 严格只用英文方括号结构标签（`[Intro]`、`[Verse]`、`[Pre-Chorus]`、`[Chorus]`、`[Bridge]`、`[Instrumental]`、`[Outro]`），**严禁在歌词中写中文圆括号演奏提示如 `（口簧琴渐弱）`（Suno 与 ACE-Step 都会把圆括号内容当作伴唱直接唱出来！）**，乐器变化请全写在 `style`/`prompt` 里。\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"selected_direction_id\": \"A\",\n\
  \"directions\": [\n\
    {{\n\
      \"direction_id\": \"A\",\n\
      \"direction_name\": str,\n\
      \"recommended\": true,\n\
      \"musical_dna\": {{\"lead_instruments\": [str], \"key_and_mode\": str, \"default_bpm\": 108, \"style_anchor_en\": str, \"mixing_notes\": str}},\n\
      \"pure_instrumental_beds\": [\n\
        {{\n\
          \"track_id\": \"bgm-dira-bed-01\",\n\
          \"title\": str,\n\
          \"usage_scenario\": str,\n\
          \"bpm\": 108,\n\
          \"dialogue_ducking_db\": -16,\n\
          \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"customMode\": true, \"instrumental\": true, \"title\": str, \"style\": str, \"prompt\": \"[Instrumental]\"}}}},\n\
          \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": true, \"prompt\": str, \"lyrics\": \"[Intro]\\n##\\n[Main Groove]\"}}}}\n\
        }}\n\
      ],\n\
      \"episode_scene_cues\": [\n\
        {{\n\
          \"episode_num\": 1,\n\
          \"cue_title\": str,\n\
          \"dialogue_ducking_db\": -16,\n\
          \"hard_mute_points\": [str],\n\
          \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"instrumental\": true, \"style\": str, \"prompt\": str}}}},\n\
          \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": true, \"prompt\": str}}}}\n\
        }}\n\
      ],\n\
      \"character_vocal_songs\": [\n\
        {{\n\
          \"title\": str,\n\
          \"singer_character\": str,\n\
          \"lyrics\": str,\n\
          \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"instrumental\": false, \"title\": str, \"style\": str, \"personaName\": str, \"prompt\": str}}}},\n\
          \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": false, \"refer_voice\": str, \"prompt\": str, \"lyrics\": str}}}}\n\
        }}\n\
      ]\n\
    }},\n\
    {{\"direction_id\": \"B\", \"direction_name\": str, \"recommended\": false, \"musical_dna\": {{\"lead_instruments\": [str], \"key_and_mode\": str, \"default_bpm\": 120, \"style_anchor_en\": str, \"mixing_notes\": str}}, \"pure_instrumental_beds\": [], \"episode_scene_cues\": [], \"character_vocal_songs\": []}}\n\
  ]\n\
}}"
    );

    let user = format!(
        "【故事圣经】：\n{}\n\n【主角声线锚点】：\n{}",
        serde_json::to_string_pretty(bible).unwrap_or_default(),
        serde_json::to_string_pretty(&lead_char).unwrap_or_default()
    );
    let raw = client.call_json("reasoning", "drama_music_pack", &sys, &user, Some(8000)).await?;
    let clean_str = sanitize_copyright_terms(&serde_json::to_string(&raw).unwrap_or_else(|_| "{}".into()));
    let mut sanitized: Value = serde_json::from_str(&clean_str).unwrap_or(raw);
    sanitized["schema_version"] = json!("nw-music-pack/2.0");
    sanitized["generated_at"] = json!(utc_now_iso());
    sanitized["series_title"] = bible.get("series_title").cloned().unwrap_or_else(|| json!(""));
    sanitized["copyright_compliance"] = json!({
        "policy": "AIGC_COMMERCIAL_ORIGINAL_ONLY",
        "can_use_existing_commercial_ost": false
    });

    atomic_write_json(&proj_dir.join("drama").join("music_pack.json"), &sanitized)?;
    Ok(sanitized)
}

/// 持久化用户在配乐工作台修改的 `music_pack.json`（含主推方向 A/B、歌词、BPM 与闪避参数）。
pub fn save_music_pack_doc(
    workspace_root: &Path,
    slug: &str,
    mut music_pack: Value,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    music_pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("drama").join("music_pack.json"), &music_pack)?;
    get_project_detail(workspace_root, slug)
}
