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
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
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

/// 从 ④ 配乐台当前选定的主推方向提取真实曲库摘要，供 ③ 分镜编译器指名贴曲。
pub fn build_music_library_brief(music_pack: Option<&Value>) -> String {
    let Some(pack) = music_pack else { return String::new() };
    let Some(dirs) = pack.get("directions").and_then(Value::as_array) else { return String::new() };
    let selected_id = pack.get("selected_direction_id").and_then(Value::as_str).unwrap_or("A");
    let Some(dir) = dirs
        .iter()
        .find(|d| d.get("direction_id").and_then(Value::as_str) == Some(selected_id))
        .or_else(|| dirs.first())
    else {
        return String::new();
    };
    let dir_name = dir.get("direction_name").and_then(Value::as_str).unwrap_or("主推配乐方向");
    let instr = dir
        .pointer("/musical_dna/lead_instruments")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("、"))
        .unwrap_or_default();
    let beds: Vec<String> = dir
        .get("pure_instrumental_beds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    let title = b.get("title").and_then(Value::as_str)?.trim();
                    if title.is_empty() { return None; }
                    let usage = b.get("usage_scenario").and_then(Value::as_str).unwrap_or("").trim();
                    if usage.is_empty() { Some(format!("《{title}》")) } else { Some(format!("《{title}》（{usage}）")) }
                })
                .collect()
        })
        .unwrap_or_default();
    if beds.is_empty() {
        return String::new();
    }
    format!(
        "\n\n【④ 配乐台当前主推方向（方向 {selected_id} · {dir_name}；乐器：{instr}）现成纯音乐曲库】：\n{}\n（请在 `bgm_cue_sheet.cues[].track_title` 中优先指名选用上述曲目名，反转急停段填 `静音留白`，严禁另编一套与 ④ 曲库无关的乐器风格！）",
        beds.join("；")
    )
}

fn summarize_drama_episodes(drama_pack: Option<&Value>) -> String {
    let Some(eps) = drama_pack.and_then(|d| d.get("episodes")).and_then(Value::as_array) else { return String::new() };
    let lines: Vec<String> = eps
        .iter()
        .take(12)
        .map(|ep| {
            let n = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(0);
            let t = ep.get("title").and_then(Value::as_str).unwrap_or("");
            let out: String = ep.get("episode_outline").and_then(Value::as_str).unwrap_or("").chars().take(180).collect();
            format!("- EP{n:02}《{t}》：{out}")
        })
        .collect();
    if lines.is_empty() { String::new() } else { format!("\n\n【最新已编译分集真实剧情（严禁脱离真实剧情瞎猜）】：\n{}", lines.join("\n")) }
}

/// 生成标准 `nw-music-pack/2.0` 双方向配乐与角色主题曲包（支持结合真实剧本与用户风格偏好）。
pub async fn compile_music_pack_with_context(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    voice_cast: &Value,
    drama_pack: Option<&Value>,
    episode_count: usize,
    user_note: &str,
) -> AppResult<Value> {
    let lead_char = voice_cast.pointer("/characters/0").cloned().unwrap_or_else(|| json!({"name": "主角"}));
    let profile = load_creation_profile(proj_dir, bible);
    let note_block = if user_note.trim().is_empty() {
        String::new()
    } else {
        format!("\n【用户指定全新配乐方向/换曲要求（必须最高优先落实）】：{}", user_note.trim())
    };
    let ep_digest = summarize_drama_episodes(drama_pack);

    let sys = format!(
        "你是院线级音乐总监兼顶级华语/英文作词人，精通 Suno / Google Lyria / MiniMax Music / ACE-Step / YuE 提示词工程。当前作品歌词目标语种为 `{}`。\n\
请设计 **Direction A（贴合剧情主调的标志性母题风）** 与 **Direction B（鲜明差异化的备选律动/情绪风）** 两套可选配乐方案，严禁出现任何商业 OST 或真实歌手/作曲家名。{note_block}\n\
【核心铁律（决定生曲成败，必须严格遵守）】：\n\
1. **所有生曲提示词与调式设置一律用精炼、地道的英文音乐制作语言（Pure English）**：\n\
   - `key_and_mode` 只写标准调式（如 `D Dorian`、`A minor`、`F# minor`），严禁塞剧情说明！\n\
   - 每首曲目的 `suno_api.payload.style` 与 `minimax_music_api.payload.prompt`（30~55 英文词）**必须写纯英文编曲制作提示词**（流派、氛围、核心乐器、节奏律动、人声质感、BPM、调式；纯音乐结尾加 `pure instrumental score, no vocals`）。\n\
   - **严禁**在 `style`/`prompt` 里写小节数论文（如“共54小节、前奏4主歌8”）、后期对白闪避参数（如“-16 dB / 1.5–4 kHz”）或小说剧情解说！后期混音说明只写在 `mixing_notes`。\n\
2. **中文主题曲歌词作词铁律（院线/国漫精品 OST 水准，彻底消灭打油诗）**：\n\
   - **严禁写剧情流水账/汇报式顺口溜**（如“我们替城市管怪样”“货单下一页是回收”“那记者没留下去向”这类直白复述情节的机械七言句！）；\n\
   - **必须长短句错落、有呼吸气口**（例如 4~11 字自然交替，切忌每行都是工整七字句）；\n\
   - 用**具象感官意象 + 人物内心执念/羁绊**写词，副歌必须有一听就能哼出、有情绪爆点与回响的**核心金句钩子**；\n\
   - 仅使用独立成行的英文方括号结构标签（`[Intro]`、`[Verse 1]`、`[Pre-Chorus]`、`[Chorus]`、`[Bridge]`、`[Outro]`），严禁中文圆括号演奏提示。\n\
3. 每套方向包含：\n\
   - `musical_dna`: `lead_instruments`（3件标志乐器，中英皆可但简洁）、`key_and_mode`（纯英文标准调式）、`default_bpm`、`style_anchor_en`、`mixing_notes`；\n\
   - `pure_instrumental_beds`: **3~4 首可跨集复用的纯音乐底床**（清晰区分日常/轻喜、悬疑/探索、高燃动作/奇观、尾钩/留白，每首中文 `title` + `usage_scenario` + 纯英文精炼 `style`/`prompt`）；\n\
   - `episode_scene_cues`: 对齐最新真实分集剧情的前 {episode_count} 集情景卡点（含 `dialogue_ducking_db: -16` 与 `hard_mute_points`）；\n\
   - `character_vocal_songs`: 1 首精品角色主题曲（`title`、`singer_character`、精品 `lyrics`、纯英文精炼 `style`/`prompt`）。\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"selected_direction_id\": \"A\",\n\
  \"directions\": [\n\
    {{\n\
      \"direction_id\": \"A\", \"direction_name\": str, \"recommended\": true,\n\
      \"musical_dna\": {{\"lead_instruments\": [str], \"key_and_mode\": \"D Dorian\", \"default_bpm\": 108, \"style_anchor_en\": str, \"mixing_notes\": str}},\n\
      \"pure_instrumental_beds\": [{{\"track_id\": \"bgm-dira-bed-01\", \"title\": str, \"usage_scenario\": str, \"bpm\": 108, \"dialogue_ducking_db\": -16, \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"customMode\": true, \"instrumental\": true, \"title\": str, \"style\": str, \"prompt\": \"[Instrumental]\"}}}}, \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": true, \"prompt\": str, \"lyrics\": \"[Intro]\\n##\\n[Main Groove]\"}}}}}}],\n\
      \"episode_scene_cues\": [{{\"episode_num\": 1, \"cue_title\": str, \"dialogue_ducking_db\": -16, \"hard_mute_points\": [str], \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"instrumental\": true, \"style\": str, \"prompt\": str}}}}, \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": true, \"prompt\": str}}}}}}],\n\
      \"character_vocal_songs\": [{{\"title\": str, \"singer_character\": str, \"lyrics\": str, \"suno_api\": {{\"payload\": {{\"model\": \"chirp-v6\", \"instrumental\": false, \"title\": str, \"style\": str, \"personaName\": str, \"prompt\": str}}}}, \"minimax_music_api\": {{\"payload\": {{\"model\": \"music-01\", \"is_instrumental\": false, \"refer_voice\": str, \"prompt\": str, \"lyrics\": str}}}}}}]\n\
    }},\n\
    {{\"direction_id\": \"B\", \"direction_name\": str, \"recommended\": false, \"musical_dna\": {{\"lead_instruments\": [str], \"key_and_mode\": \"A minor\", \"default_bpm\": 120, \"style_anchor_en\": str, \"mixing_notes\": str}}, \"pure_instrumental_beds\": [], \"episode_scene_cues\": [], \"character_vocal_songs\": []}}\n\
  ]\n\
}}",
        profile.content_language
    );

    let user = format!(
        "【故事圣经】：\n{}\n\n【主角声线锚点】：\n{}{ep_digest}",
        serde_json::to_string_pretty(bible).unwrap_or_default(),
        serde_json::to_string_pretty(&lead_char).unwrap_or_default()
    );
    let raw = client.call_json("reasoning", "drama_music_pack", &sys, &user, Some(10000)).await?;
    let clean_str = sanitize_copyright_terms(&serde_json::to_string(&raw).unwrap_or_else(|_| "{}".into()));
    let mut sanitized: Value = serde_json::from_str(&clean_str).unwrap_or(raw);
    sanitized["schema_version"] = json!("nw-music-pack/2.0");
    sanitized["generated_at"] = json!(utc_now_iso());
    sanitized["series_title"] = bible.get("series_title").cloned().unwrap_or_else(|| json!(""));
    sanitized["copyright_compliance"] = json!({"policy": "AIGC_COMMERCIAL_ORIGINAL_ONLY", "can_use_existing_commercial_ost": false});

    atomic_write_json(&proj_dir.join("drama").join("music_pack.json"), &sanitized)?;
    Ok(sanitized)
}

/// 兼容既有调用：基于最新剧本生成双方向配乐包。
pub async fn compile_music_pack(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    voice_cast: &Value,
    episode_count: usize,
) -> AppResult<Value> {
    let drama_pack = read_json_opt(&proj_dir.join("drama").join("drama_pack.json"));
    compile_music_pack_with_context(client, proj_dir, bible, voice_cast, drama_pack.as_ref(), episode_count, "").await
}

/// 按最新剧本与用户风格要求整包重做 ④ 的 A/B 双方向配乐方案与曲库。
pub async fn regenerate_music_pack_from_drama(
    workspace_root: &Path,
    slug: &str,
    user_note: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let voice_cast = read_json_opt(&proj_dir.join("drama").join("voice_casting.json")).unwrap_or_else(|| json!({}));
    let drama_pack = read_json_opt(&proj_dir.join("drama").join("drama_pack.json"));
    let ep_count = drama_pack.as_ref().and_then(|d| d.get("episodes")).and_then(Value::as_array).map(|a| a.len()).unwrap_or(3).max(1);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    compile_music_pack_with_context(&client, &proj_dir, &bible, &voice_cast, drama_pack.as_ref(), ep_count, user_note).await?;
    get_project_detail(workspace_root, slug)
}

/// 单首纯音乐底床（BGM）AI 重写提示词、曲名、适用剧情场景与 BPM。
pub async fn regenerate_bgm_bed(
    workspace_root: &Path,
    slug: &str,
    direction_id: &str,
    bed_index: usize,
    user_note: &str,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let pack_path = proj_dir.join("drama").join("music_pack.json");
    let mut pack = read_json_opt(&pack_path).ok_or_else(|| AppError::not_found("尚未生成配乐方案 music_pack.json"))?;
    let dir_obj = pack.get("directions").and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|d| d.get("direction_id").and_then(Value::as_str) == Some(direction_id)))
        .cloned().ok_or_else(|| AppError::not_found(format!("未找到配乐方向 {direction_id}")))?;
    let cur_bed = dir_obj.get("pure_instrumental_beds").and_then(Value::as_array).and_then(|a| a.get(bed_index)).cloned().unwrap_or_else(|| json!({}));
    let note_block = if user_note.trim().is_empty() { String::new() } else { format!("\n用户指定换曲/改风格要求：{}", user_note.trim()) };
    let sys = format!(
        "你是顶级影视配乐总监兼 Suno / Lyria / MiniMax / ACE-Step 纯器乐提示词专家。请按要求重写这一首纯音乐循环底床（100% 纯器乐无人声，严禁提及商业 OST 或作曲家名）。{note_block}\n\
【严格要求】：\n\
1. `title`、`usage_scenario` 用简洁中文写明曲名与适用剧情；\n\
2. `style` **必须使用 25~50 词精炼地道英文音乐制作提示词**（流派、情绪质感、具体乐器、节奏律动、BPM、调式，结尾加 `pure instrumental score, no vocals`）；严禁写小节数、`-16dB` 闪避参数或剧情解说！\n\
严格输出单个 JSON Object：{{\"title\": str, \"usage_scenario\": str, \"bpm\": 104, \"style\": str}}"
    );
    let user = format!(
        "【作品梗概】：{}\n【当前方向 DNA】：{}\n【原底曲信息】：{}\n请输出重写后的纯器乐底床 JSON：",
        bible.get("logline").and_then(Value::as_str).unwrap_or(""),
        serde_json::to_string_pretty(&dir_obj.get("musical_dna").cloned().unwrap_or_else(|| json!({}))).unwrap_or_default(),
        serde_json::to_string_pretty(&cur_bed).unwrap_or_default(),
    );
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let raw = client.call_json("reasoning", "regen_bgm_bed", &sys, &user, Some(2000)).await?;
    let title = sanitize_copyright_terms(raw.get("title").and_then(Value::as_str).unwrap_or("原创纯音乐底曲"));
    let usage = sanitize_copyright_terms(raw.get("usage_scenario").and_then(Value::as_str).unwrap_or("通用剧情铺底"));
    let bpm = raw.get("bpm").and_then(Value::as_u64).unwrap_or(104).clamp(55, 180);
    let style = sanitize_copyright_terms(raw.get("style").and_then(Value::as_str).unwrap_or("original cinematic instrumental bed"));
    if let Some(dirs) = pack.get_mut("directions").and_then(Value::as_array_mut) {
        if let Some(d) = dirs.iter_mut().find(|d| d.get("direction_id").and_then(Value::as_str) == Some(direction_id)) {
            if let Some(beds) = d.get_mut("pure_instrumental_beds").and_then(Value::as_array_mut) {
                if let Some(slot) = beds.get_mut(bed_index) {
                    slot["title"] = json!(title);
                    slot["usage_scenario"] = json!(usage);
                    slot["bpm"] = json!(bpm);
                    slot["suno_api"] = json!({"payload": {"model": "chirp-v6", "customMode": true, "instrumental": true, "title": title, "style": style, "prompt": "[Instrumental]"}});
                    slot["minimax_music_api"] = json!({"payload": {"model": "music-01", "is_instrumental": true, "prompt": style, "lyrics": "[Intro]\n##\n[Main Groove]"}});
                }
            }
        }
    }
    pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&pack_path, &pack)?;
    get_project_detail(workspace_root, slug)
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
