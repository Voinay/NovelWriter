//! 可调规格分集剧本、多语种/方言音画同步分镜与松耦合后期 BGM 卡点编译器。
//!
//! 工业级松耦合三层设计：
//! 1. 编译前自动运行「单章场记 Agent（`sync_project_archivist`）」补齐各章出场人物、换装与独立道具；
//! 2. 视频分镜支持 `audio_video_sync`（主流 80%+ 原生音画同步直出，自动把角色方言/外语口音锁写入发声括号，强制 `无BGM` 锁）
//!    与 `silent_post_dub`（20% 纯画面+后期独立配音模式）一键切换；
//! 3. 每集独立产出《后期 BGM 配乐与时间点/台词双锚点建议单（`bgm_cue_sheet`）》，与视频镜头完全松耦合。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::drama::archivist::sync_project_archivist;
use crate::drama::music_director::{build_music_library_brief, compile_music_pack};
use crate::drama::normalizer::{normalize_drama_pack, normalize_styled_assets, normalize_voice_cast};
use crate::drama::shotlist_postprocess::{bind_block_voice_tokens, collect_visual_asset_tokens, hydrate_voice_cast_from_disk, sync_episode_derived_fields};
use crate::drama::video_prompt_adapter::{
    build_episode_pacing_directive, build_neighbor_continuity_hint, build_video_model_prompt_directive,
    collect_locked_voice_tokens, enforce_video_block_limits, resolve_video_model_spec, strip_object_speaker_mouths,
};
use crate::drama::voice_catalog::compile_voice_cast;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::{build_profile_prompt_directives, load_creation_profile};
use crate::novel::skills_store::build_active_skills_prompt_block;
use crate::novel::storage::{
    atomic_write_json, collect_chapter_titles, list_chapter_numbers, read_json_opt, utc_now_iso,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

fn default_video_model() -> String { "minimax_h3".into() }

/// 剧本与分镜转制可调参数配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptCompileConfig {
    pub chapter_nums: Vec<u32>,
    pub target_episode_sec: u32,
    pub block_duration_sec: u32,
    pub aspect_ratio: String,
    pub max_line_chars: u32,
    pub no_sub_no_bgm_lock: bool,
    pub silence_lock: bool,
    pub dialogue_mode: String,
    #[serde(default = "default_video_model")]
    pub target_video_model: String,
}

impl Default for ScriptCompileConfig {
    fn default() -> Self {
        Self {
            chapter_nums: Vec::new(), target_episode_sec: 0, block_duration_sec: 15,
            aspect_ratio: "9:16".into(), max_line_chars: 18, no_sub_no_bgm_lock: true,
            silence_lock: true, dialogue_mode: "audio_video_sync".into(),
            target_video_model: default_video_model(),
        }
    }
}

/// 1:1 对齐 AI-Canvas `episodeAssets.ts` 的双 32-bit UTF-16 剧本指纹：`v1-{u16_len:x}-{first:08x}{second:08x}`。
pub fn aicanvas_episode_script_fingerprint(script: &str) -> String {
    let units: Vec<u16> = script.encode_utf16().collect();
    let mut first: u32 = 0x811C_9DC5;
    let mut second: u32 = 0x9E37_79B9;
    for &code in &units {
        first = (first ^ (code as u32)).wrapping_mul(0x0100_0193);
        second = (second ^ (code as u32)).wrapping_mul(0x85EB_CA6B);
    }
    format!("v1-{:x}-{first:08x}{second:08x}", units.len())
}

/// 计算 UTF-8 文本的 64 位小写 SHA-256。
pub fn sha256_hex(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// 提取剧本真实引用片段与 UTF-16 起止偏移 `(start, end, quote)`。
pub fn build_utf16_evidence(script: &str) -> (usize, usize, String) {
    let line = script.lines().map(str::trim).find(|l| l.chars().count() >= 8 && !l.starts_with('#')).unwrap_or_else(|| script.trim());
    let quote: String = line.chars().take(36).collect();
    if let Some(byte_idx) = script.find(&quote) {
        let start_u16 = script[..byte_idx].encode_utf16().count();
        (start_u16, start_u16 + quote.encode_utf16().count(), quote)
    } else {
        let q: String = script.chars().take(20).collect();
        (0, q.encode_utf16().count(), q)
    }
}

fn build_voice_accent_guide(voice_cast: &Value) -> String {
    voice_cast.get("characters").and_then(Value::as_array).map(|arr| {
        arr.iter().filter_map(|c| {
            let nm = c.get("name")?.as_str()?;
            let lang = c.get("language_or_dialect").or_else(|| c.get("dialect_tag")).and_then(Value::as_str).unwrap_or("中文·普通话");
            let short_p: String = c.get("voice_design_prompt").and_then(Value::as_str).unwrap_or("").chars().take(42).collect();
            Some(format!("- {nm}：强制口音/语种【{lang}】（声线：{short_p}）"))
        }).collect::<Vec<_>>().join("\n")
    }).unwrap_or_default()
}

async fn compile_episode_from_chapter(
    client: &LLMClient, ep_num: u32, title: &str, chapter_text: &str, bible: &Value,
    profile_directives: &str, styled_assets: &Value, voice_cast: &Value,
    chapter_appearance: Option<&Value>, neighbor_hint: &str, music_brief: &str, cfg: &ScriptCompileConfig,
) -> AppResult<Value> {
    let model_spec = resolve_video_model_spec(&cfg.target_video_model);
    let blk_sec = cfg.block_duration_sec.clamp(model_spec.min_sec, model_spec.max_sec);
    let pacing_desc = build_episode_pacing_directive(cfg.target_episode_sec, blk_sec, &cfg.aspect_ratio, chapter_text.chars().count());
    let max_chars = cfg.max_line_chars.clamp(10, 40);
    let asset_tokens = collect_visual_asset_tokens(styled_assets);
    let voice_tokens = collect_locked_voice_tokens(voice_cast);
    let model_directive = build_video_model_prompt_directive(model_spec, blk_sec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, &cfg.dialogue_mode);

    let lock_rule = if cfg.no_sub_no_bgm_lock { "每个视频块末尾【声音】段必须固定落句：`无配乐、无旁白、无字幕、无水印。`（严禁在视频提示词中混入配乐，BGM 全部走后期独立建议单！）" } else { "末尾【声音】段仅允许台词间隙铺垫极克制氛围配乐、人声开口自动压低，并保持无旁白、无字幕、无水印" };
    let mode_rule = if cfg.dialogue_mode == "silent_post_dub" { "【纯画面+后期配音模式】：时间轴只写角色神态微动作与现场物理声，不写同期开口音频；台词单独记录在 `dialogue_lines`。" } else { "【同期音画直出模式】：活人说话镜头才写“嘴部清楚”与口型同步；家具/器物角色（`is_object_speaker`）发声严禁写嘴部或口型，只写原物外观不变、本体微震传声；台词与自然语气/方言提示只写一次在开口那一拍，并保留在 `dialogue_lines`。" };
    let silence_rule = if cfg.silence_lock { "无说话人拍段只写物理动作与真实环境声，不出现多余嘴动或抢话" } else { "自然融入现场动作声与环境底噪" };
    let visual_anchor = styled_assets.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("实拍35mm电影写实质感");
    let accent_guide = build_voice_accent_guide(voice_cast);
    let appearance_hint = chapter_appearance.filter(|v| ["present_character_names", "present_scene_names", "present_prop_names"].iter().any(|k| v.get(*k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()))).and_then(|v| serde_json::to_string(v).ok()).map(|s| format!("\n【本章专职场记核准出场清单（严禁跨章串戏）】：{s}")).unwrap_or_default();

    let sys = format!(
        "你是顶级 AI 短剧/漫剧编导与后期混音指导。请将本章改编为分集剧本、电影小说化分镜与《后期独立 BGM 情绪分段建议单》（{pacing_desc}）：\n\
{profile_directives}\n\
【硬性规则】：\n\
1. 单句台词 <= {max_chars} 字；{lock_rule}；{silence_rule}；\n\
2. {mode_rule}\n\
3. 角色若带方言（如东北话、粤语、川渝话）或外语（英/日/韩/德/西语），开口语气提示与台词用词必须严格锁定对应方言/语种，严禁跑偏成播音普通话！\n\
4. **开篇戏眼保真与剧镜闭环铁律**：\n\
   - 本章标题《{title}》及开篇建立主角动机的核心困境（如具体余额数字、催债压力、接单理由）是全集戏眼，**严禁在分镜块中被删掉或虚化**；若是关键数字/物件/金句，除画面特写外**优先由角色开口直白说出**，防小字模糊丢戏眼；\n\
   - **剧本与分镜 100% 因果一致**：时长有限时只允许删次要过场，绝不删开篇动机与后文要呼应的伏笔；严禁出现“剧本写了、分镜删了，后面分镜却突然引用前文没拍到的痕迹/道具”的脱节穿帮！\n\
5. {model_directive}\n\
6. 独立输出 `bgm_cue_sheet`（供后期在剪映/AI-Canvas 铺独立配乐轨）：**严禁按 15 秒切片机械拆成 S01/S02/S03…，必须按整集剧情起承转合合并为 2~4 个跨切片连续音乐情绪段**（如开篇铺垫 `S01-S03`、反转硬切静音留白 `S04`、冲突升级与尾钩 `S04-S06`），标注预计时间区间、覆盖分镜范围 `block_id`、对位台词/动作锚点与混音操作（渐入 / `-16dB` 人声闪避 / 硬切静音）；`episode_script` 精炼控制在 800～1200 字，严防超长截断。\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"title\": str, \"episode_outline\": str, \"episode_script\": str, \"present_asset_ids\": [\"char-001\"],\n\
  \"bgm_cue_sheet\": {{\"recommended_mood\": str, \"ducking_db\": -16, \"cues\": [{{\"time_range\": \"00:00-00:45\", \"block_id\": \"S01-S03\", \"track_title\": str, \"anchor_quote\": str, \"action\": str, \"note\": str}}]}},\n\
  \"video_15s_blocks\": [{{\"block_index\": 1, \"duration_sec\": {blk_sec}, \"aspect_ratio\": \"{}\", \"time_range\": \"0-{blk_sec}s\", \"beat_summary\": str, \"referenced_assets\": [\"@drama{{...}}\"], \"dialogue_lines\": [{{\"speaker\": str, \"vocal_bracket\": str, \"line\": str}}], \"silence_lock\": {}, \"prompt\": str}}]\n\
}}",
        cfg.aspect_ratio, cfg.silence_lock
    );

    let obj_speakers: Vec<String> = styled_assets.get("character_sheets").and_then(Value::as_array)
        .map(|a| a.iter().filter(|c| c.get("is_object_speaker").and_then(Value::as_bool) == Some(true)).filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from)).collect()).unwrap_or_default();
    let obj_hint = if obj_speakers.is_empty() { String::new() } else { format!("\n【器物发声角色（严禁写“嘴部清楚/口型同步”，保持原物外观绝不长嘴，仅本体震动传声）】：{}", obj_speakers.join("、")) };
    let voice_token_section = if voice_tokens.is_empty() { "（当前尚无已锁定本地参考声纹，按自然语气/方言提示书写即可）".to_string() } else { voice_tokens.join(", ") };
    let user = format!(
        "【本项目视觉画风锚点】：{visual_anchor}\n\n【角色语种/方言声线硬锁表】：\n{accent_guide}{obj_hint}{appearance_hint}{neighbor_hint}{music_brief}\n\n【可用 `@drama` 视觉资产胶囊】：\n{}\n\n【可用 `@drama` 角色音色胶囊（有说话人时可挂入，单段 ≤ {}）】：\n{voice_token_section}\n\n【最新设定圣经】：\n{}\n\n【第 {ep_num} 章原文《{title}》】：\n{chapter_text}",
        asset_tokens.join(", "), model_spec.max_audios, serde_json::to_string_pretty(bible).unwrap_or_default()
    );
    let mut ep = client.call_json("reasoning", &format!("drama_ep{ep_num:02}"), &sys, &user, Some(16384)).await?;
    let mut actual_dur_sec = 0u32;
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for (idx, blk) in blks.iter_mut().enumerate() {
            bind_block_voice_tokens(blk, voice_cast, model_spec);
            enforce_video_block_limits(blk, model_spec);
            strip_object_speaker_mouths(blk, &obj_speakers);
            let d = blk.get("duration_sec").and_then(Value::as_u64).unwrap_or(blk_sec as u64) as u32;
            blk["block_index"] = json!(idx + 1);
            blk["time_range"] = json!(format!("{actual_dur_sec}-{}s", actual_dur_sec + d));
            blk["prompt_dialect"] = json!(model_spec.id);
            if let Some(p) = blk.get("prompt").and_then(Value::as_str).map(String::from) {
                blk["prompt_variants"] = json!({ model_spec.id: p });
            }
            actual_dur_sec += d;
        }
    }
    let has_blocks = ep.get("video_15s_blocks").and_then(Value::as_array).is_some_and(|b| !b.is_empty());
    let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
    if !has_blocks || script.trim().is_empty() {
        let reason = ep.get("episode_outline").and_then(Value::as_str).unwrap_or("模型返回了空剧本或 0 个分镜块");
        return Err(AppError::llm(format!("EP{ep_num:03} 编译未产出有效分镜（已保留原数据未覆盖）：{reason}")));
    }
    let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
    ep["episode_num"] = json!(ep_num); ep["source_chapter_num"] = json!(ep_num);
    ep["episode_id"] = json!(format!("ep-{ep_num:03}")); ep["target_duration_sec"] = json!(actual_dur_sec);
    ep["aspect_ratio"] = json!(cfg.aspect_ratio); ep["dialogue_mode"] = json!(cfg.dialogue_mode);
    ep["target_video_model"] = json!(model_spec.id);
    ep["available_prompt_dialects"] = json!([model_spec.id]);
    ep["episode_script"] = json!(script);
    ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
    ep["script_sha256"] = json!(sha256_hex(&script));
    ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
    Ok(ep)
}

/// 按用户指定的 `ScriptCompileConfig` 一键编译或刷新短剧制片包（先逐章跑专职场记 Agent 防漏项）。
pub async fn compile_full_drama_pack(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    config: Option<ScriptCompileConfig>,
) -> AppResult<ProjectDetail> {
    let cfg = config.unwrap_or_default();
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json"))
        .ok_or_else(|| AppError::not_found("找不到 story_bible.json，请先生成或导入小说章节"))?;
    let profile = load_creation_profile(&proj_dir, &bible);
    let hints: &[&str] = if cfg.target_video_model.contains("h3") { &["h3", "minimax", "storyboard"] } else if cfg.target_video_model.contains("happywan") { &["happywan", "wan", "storyboard"] } else { &["seedance", "storyboard"] };
    let directives = format!("{}{}", build_profile_prompt_directives(&profile), build_active_skills_prompt_block(workspace_root, &proj_dir, &["storyboard"], hints));

    let all_nums = list_chapter_numbers(&proj_dir);
    if all_nums.is_empty() { return Err(AppError::invalid("当前项目尚无章节，无法编译剧本与分镜")); }
    let target_eps: Vec<u32> = if cfg.chapter_nums.is_empty() { all_nums.iter().copied().take(24).collect() } else { cfg.chapter_nums.iter().copied().filter(|n| all_nums.contains(n)).collect() };
    if target_eps.is_empty() { return Err(AppError::invalid("所选章节范围为空")); }

    // 1. 先由专职场记 Agent 逐章无截断同步人物、换装、独立道具与单章出场表
    let _ = sync_project_archivist(app, workspace_root, slug, false).await?;
    let styled_assets = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "drama_shotlist", 55);
    emit_progress(app, slug, "drama_voice", "正在对齐全角色多语种/方言音色选角与捏音色提示词...", 28);
    let vc_raw = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let has_vc = vc_raw.as_ref().and_then(|v| v.get("generated_at")).is_some();
    let mut voice_cast = if has_vc {
        normalize_voice_cast(vc_raw, &bible, Some(&styled_assets))
    } else {
        compile_voice_cast(&client, &proj_dir, &bible, Some(&styled_assets)).await?
    };
    if hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast) || has_vc {
        atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voice_cast)?;
    }

    let titles = collect_chapter_titles(&proj_dir);
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
    let music_brief = build_music_library_brief(music_doc.as_ref());
    let prev_eps = read_json_opt(&pack_path).and_then(|p| p.get("episodes").and_then(Value::as_array).cloned()).unwrap_or_default();
    let mut episodes = Vec::new();
    for (idx, ch_num) in target_eps.iter().enumerate() {
        if let Some(done) = prev_eps.iter().find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(*ch_num as u64) && e.get("video_15s_blocks").and_then(Value::as_array).is_some_and(|b| !b.is_empty())) {
            episodes.push(done.clone());
            continue;
        }
        let pct = 35 + (((idx + 1) * 48) / target_eps.len()) as u8;
        let t = titles.get(ch_num).cloned().unwrap_or_else(|| format!("第{ch_num}集"));
        emit_progress(app, slug, "drama_shotlist", &format!("正在编译 EP{ch_num:03}《{t}》音画分镜与后期 BGM 卡点单..."), pct);
        let ch_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"))).unwrap_or_default();
        let ch_app = archivist_ledger.as_ref().and_then(|l| l.pointer(&format!("/chapter_appearances/{ch_num}")));
        let prev_tail = episodes.last().and_then(|p| p.get("video_15s_blocks")).and_then(Value::as_array).and_then(|a| a.last()).and_then(|b| b.get("prompt")).and_then(Value::as_str);
        let neighbor_hint = build_neighbor_continuity_hint(&proj_dir, *ch_num, prev_tail);
        let mut ep_doc = compile_episode_from_chapter(&client, *ch_num, &t, &ch_txt, &bible, &directives, &styled_assets, &voice_cast, ch_app, &neighbor_hint, &music_brief, &cfg).await?;
        sync_episode_derived_fields(&mut ep_doc, &styled_assets, &voice_cast, music_doc.as_ref());
        episodes.push(ep_doc);
        let ckpt = normalize_drama_pack(Some(json!({"schema_version": "nw-drama-pack/2.0", "generated_at": utc_now_iso(), "compile_config": &cfg, "episode_count": episodes.len(), "episodes": &episodes}))).unwrap_or_else(|| json!({}));
        atomic_write_json(&pack_path, &ckpt)?;
    }
    let drama_pack = normalize_drama_pack(Some(json!({"schema_version": "nw-drama-pack/2.0", "generated_at": utc_now_iso(), "compile_config": cfg, "episode_count": episodes.len(), "episodes": episodes}))).unwrap_or_else(|| json!({}));
    atomic_write_json(&pack_path, &drama_pack)?;

    if !proj_dir.join("drama").join("music_pack.json").is_file() {
        emit_progress(app, slug, "drama_bgm", "正在创作 A/B 双方向独立后期配乐与主题曲...", 90);
        compile_music_pack(&client, &proj_dir, &bible, &voice_cast, target_eps.len()).await?;
    }

    emit_progress(app, slug, "idle", "分集音画分镜、后期 BGM 卡点单与全角色资产已就绪！", 100);
    get_project_detail(workspace_root, slug)
}

/// 改完设定后仅局部重编指定的单集剧本、分镜与本集 BGM 卡点建议单。
pub async fn recompile_single_episode(app: Option<&AppHandle>, workspace_root: &Path, slug: &str, episode_num: u32, config: Option<ScriptCompileConfig>) -> AppResult<ProjectDetail> {
    let cfg = config.unwrap_or_default();
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let hints: &[&str] = if cfg.target_video_model.contains("h3") { &["h3", "minimax", "storyboard"] } else if cfg.target_video_model.contains("happywan") { &["happywan", "wan", "storyboard"] } else { &["seedance", "storyboard"] };
    let directives = format!("{}{}", build_profile_prompt_directives(&profile), build_active_skills_prompt_block(workspace_root, &proj_dir, &["storyboard"], hints));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let mut voice_cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    if hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast) {
        let _ = atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voice_cast);
    }
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));
    let ch_app = archivist_ledger.as_ref().and_then(|l| l.pointer(&format!("/chapter_appearances/{episode_num}")));
    let ch_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{episode_num:03}.md"))).map_err(|_| AppError::not_found(format!("找不到第 {episode_num} 章原稿")))?;
    let title = collect_chapter_titles(&proj_dir).get(&episode_num).cloned().unwrap_or_else(|| format!("第{episode_num}集"));
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let mut pack = read_json_opt(&pack_path).unwrap_or_else(|| json!({"schema_version": "nw-drama-pack/2.0", "episodes": []}));
    let prev_tail = pack.get("episodes").and_then(Value::as_array).and_then(|eps| eps.iter().find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(episode_num.saturating_sub(1) as u64))).and_then(|p| p.get("video_15s_blocks")).and_then(Value::as_array).and_then(|a| a.last()).and_then(|b| b.get("prompt")).and_then(Value::as_str).map(str::to_string);
    let neighbor_hint = build_neighbor_continuity_hint(&proj_dir, episode_num, prev_tail.as_deref());
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
    let music_brief = build_music_library_brief(music_doc.as_ref());
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "drama_shotlist", 55);
    emit_progress(app, slug, "drama_shotlist", &format!("正在按最新设定重编 EP{episode_num:03}《{title}》..."), 55);
    let mut new_ep = compile_episode_from_chapter(&client, episode_num, &title, &ch_txt, &bible, &directives, &styled, &voice_cast, ch_app, &neighbor_hint, &music_brief, &cfg).await?;
    sync_episode_derived_fields(&mut new_ep, &styled, &voice_cast, music_doc.as_ref());
    pack["compile_config"] = json!(&cfg);
    if let Some(eps) = pack.get_mut("episodes").and_then(Value::as_array_mut) {
        if let Some(existing) = eps.iter_mut().find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(episode_num as u64)) {
            *existing = new_ep;
        } else {
            eps.push(new_ep);
            eps.sort_by_key(|e| e.get("episode_num").and_then(Value::as_u64).unwrap_or(0));
        }
    }
    let normalized = normalize_drama_pack(Some(pack)).unwrap_or_else(|| json!({}));
    atomic_write_json(&pack_path, &normalized)?;
    emit_progress(app, slug, "idle", "单集重编完成！", 100);
    get_project_detail(workspace_root, slug)
}

/// 保存用户在「剧本与分镜台」修改的分集剧本、分镜块与 BGM 卡点单（自动重算 UTF-16 指纹）。
pub fn save_drama_pack_doc(workspace_root: &Path, slug: &str, mut drama_pack: Value) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let mut vc = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    hydrate_voice_cast_from_disk(&proj_dir, &mut vc);
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
    if let Some(eps) = drama_pack.get_mut("episodes").and_then(Value::as_array_mut) {
        for ep in eps.iter_mut() {
            let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
            let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
            ep["episode_script"] = json!(script);
            ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
            ep["script_sha256"] = json!(sha256_hex(&script));
            ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
            sync_episode_derived_fields(ep, &styled, &vc, music_doc.as_ref());
        }
    }
    drama_pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("drama").join("drama_pack.json"), &drama_pack)?;
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utf16_fingerprint_matches_aicanvas_v1_format() {
        let fp = aicanvas_episode_script_fingerprint("林响蹲在阶梯教室后门数地砖呢。");
        assert!(fp.starts_with("v1-f-"));
        let (s, e, q) = build_utf16_evidence("# EP001\n\n林响蹲在阶梯教室后门数地砖呢。");
        assert_eq!(e - s, q.encode_utf16().count());
    }
}
