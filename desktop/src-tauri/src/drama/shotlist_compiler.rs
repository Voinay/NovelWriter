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
use crate::drama::music_director::compile_music_pack;
use crate::drama::normalizer::{normalize_drama_pack, normalize_styled_assets, normalize_voice_cast};
use crate::drama::video_prompt_adapter::{
    build_video_model_prompt_directive, collect_locked_voice_tokens, enforce_video_block_limits,
    resolve_video_model_spec,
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
            chapter_nums: Vec::new(), target_episode_sec: 90, block_duration_sec: 15,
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
    client: &LLMClient,
    ep_num: u32,
    title: &str,
    chapter_text: &str,
    bible: &Value,
    profile_directives: &str,
    styled_assets: &Value,
    voice_cast: &Value,
    chapter_appearance: Option<&Value>,
    cfg: &ScriptCompileConfig,
) -> AppResult<Value> {
    let model_spec = resolve_video_model_spec(&cfg.target_video_model);
    let target_sec = cfg.target_episode_sec.clamp(30, 480);
    let blk_sec = cfg.block_duration_sec.clamp(model_spec.min_sec, model_spec.max_sec);
    let blk_count = (target_sec / blk_sec).clamp(2, 32);
    let max_chars = cfg.max_line_chars.clamp(10, 40);

    let asset_tokens: Vec<String> = ["character_sheets", "scene_sheets", "prop_sheets"]
        .iter()
        .flat_map(|k| styled_assets.get(*k).and_then(Value::as_array).cloned().unwrap_or_default())
        .filter_map(|it| Some(format!("@drama{{{}:{}}}", it.get("asset_id")?.as_str()?, it.get("name")?.as_str()?)))
        .collect();
    let voice_tokens = collect_locked_voice_tokens(voice_cast);
    let model_directive = build_video_model_prompt_directive(model_spec, blk_sec);

    let lock_rule = if cfg.no_sub_no_bgm_lock {
        "每个视频块 prompt 开头必须写明：`无字幕，无BGM。`（严禁在视频提示词中混入背景音乐，BGM 全部走后期独立建议单！）"
    } else {
        "保持画面干净无水印"
    };
    let mode_rule = if cfg.dialogue_mode == "silent_post_dub" {
        "【纯画面+后期配音模式】：视频 prompt 内只写角色神态口型动作与物理环境音效，不写开口说话音频；台词单独记录在 `dialogue_lines`。"
    } else {
        "【主流原生音画同步直出模式】：有台词处必须在视频 prompt 中使用 `（人声情绪与具体方言/外语母语口音锁）角色名说：“……”` 物理发声括号，确保嘴型、各地方言/外语发音与现场动作音效一次性同步生成！"
    };
    let silence_rule = if cfg.silence_lock {
        "凡无说话人的镜头切点写明：`无台词，仅有[具体现场物理环境音]`"
    } else {
        "标注清晰现场物理动作音效"
    };
    let accent_guide = build_voice_accent_guide(voice_cast);
    let appearance_hint = chapter_appearance
        .and_then(|v| serde_json::to_string(v).ok())
        .map(|s| format!("\n【本章专职场记核准出场清单（严禁跨章串戏）】：{s}"))
        .unwrap_or_default();

    let sys = format!(
        "你是顶级 AI 短剧/漫剧编导与后期混音指导。请将本章改编为总长约 {target_sec} 秒（共 {blk_count} 个 `{blk_sec}秒` 视频块，画幅 `{}`）的分集剧本、分镜与《后期独立 BGM 卡点建议单》：\n\
{profile_directives}\n\
【硬性规则】：\n\
1. 单句台词 <= {max_chars} 字；{lock_rule}；{silence_rule}；\n\
2. {mode_rule}\n\
3. 角色若带方言（如东北话、粤语、川渝话）或外语（英/日/韩/德/西语），发声括号与台词用词必须严格锁定对应方言/语种，严禁跑偏成播音普通话！\n\
4. {model_directive}
5. 独立输出 `bgm_cue_sheet`（供用户在剪映/AI-Canvas 后期自由铺设或替换 BGM，用 `预计秒数区间 + 对应镜头/台词锚点` 双重标注何处渐入、何处开启 `-16dB` 人声闪避、何处反转硬切静音留白）；`episode_script` 精炼控制在 800～1200 字，严防超长截断。\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"title\": str,\n\
  \"episode_outline\": str,\n\
  \"episode_script\": str,\n\
  \"present_asset_ids\": [\"char-001\"],\n\
  \"bgm_cue_sheet\": {{\n\
    \"recommended_mood\": str,\n\
    \"ducking_db\": -16,\n\
    \"cues\": [{{\"time_range\": \"00:00-00:15\", \"block_id\": \"S01\", \"anchor_quote\": str, \"action\": str, \"note\": str}}]\n\
  }},\n\
  \"video_15s_blocks\": [\n\
    {{\"block_index\": 1, \"duration_sec\": {blk_sec}, \"aspect_ratio\": \"{}\", \"time_range\": \"0-{blk_sec}s\", \"beat_summary\": str, \"referenced_assets\": [\"@drama{{...}}\"], \"dialogue_lines\": [{{\"speaker\": str, \"vocal_bracket\": str, \"line\": str}}], \"silence_lock\": {}, \"prompt\": str}}\n\
  ]\n\
}}",
        cfg.aspect_ratio, cfg.aspect_ratio, cfg.silence_lock
    );

    let voice_token_section = if voice_tokens.is_empty() {
        "（当前尚无已锁定本地参考声纹，台词使用发声括号锁定音色即可）".to_string()
    } else {
        voice_tokens.join(", ")
    };
    let user = format!(
        "【角色语种/方言声线硬锁表】：\n{accent_guide}{appearance_hint}\n\n【可用 `@drama` 视觉资产胶囊】：\n{}\n\n【可用 `@drama` 角色音色胶囊（有说话人时可挂入，单段 ≤ {}）】：\n{voice_token_section}\n\n【最新设定圣经】：\n{}\n\n【第 {ep_num} 章原文《{title}》】：\n{chapter_text}",
        asset_tokens.join(", "), model_spec.max_audios, serde_json::to_string_pretty(bible).unwrap_or_default()
    );
    let mut ep = client.call_json("reasoning", &format!("drama_ep{ep_num:02}"), &sys, &user, Some(8192)).await?;
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for blk in blks.iter_mut() { enforce_video_block_limits(blk, model_spec); }
    }
    let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
    let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
    ep["episode_num"] = json!(ep_num); ep["source_chapter_num"] = json!(ep_num);
    ep["episode_id"] = json!(format!("ep-{ep_num:03}")); ep["target_duration_sec"] = json!(target_sec);
    ep["aspect_ratio"] = json!(cfg.aspect_ratio); ep["dialogue_mode"] = json!(cfg.dialogue_mode);
    ep["target_video_model"] = json!(model_spec.id);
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
    let hints: &[&str] = if cfg.target_video_model.contains("h3") { &["h3", "minimax", "storyboard"] } else { &["seedance", "storyboard"] };
    let directives = format!("{}{}", build_profile_prompt_directives(&profile), build_active_skills_prompt_block(workspace_root, &proj_dir, &["storyboard"], hints));

    let all_nums = list_chapter_numbers(&proj_dir);
    if all_nums.is_empty() {
        return Err(AppError::invalid("当前项目尚无章节，无法编译剧本与分镜"));
    }
    let target_eps: Vec<u32> = if cfg.chapter_nums.is_empty() {
        all_nums.iter().copied().take(24).collect()
    } else {
        cfg.chapter_nums.iter().copied().filter(|n| all_nums.contains(n)).collect()
    };
    if target_eps.is_empty() {
        return Err(AppError::invalid("所选章节范围为空"));
    }

    // 1. 先由专职场记 Agent 逐章无截断同步人物、换装、独立道具与单章出场表
    let _ = sync_project_archivist(app, workspace_root, slug, false).await?;
    let styled_assets = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    emit_progress(app, slug, "drama_voice", "正在对齐全角色多语种/方言音色选角与捏音色提示词...", 28);
    let vc_raw = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let voice_cast = if vc_raw.as_ref().and_then(|v| v.get("generated_at")).is_some() {
        let merged = normalize_voice_cast(vc_raw, &bible, Some(&styled_assets));
        atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &merged)?;
        merged
    } else {
        compile_voice_cast(&client, &proj_dir, &bible, Some(&styled_assets)).await?
    };

    let titles = collect_chapter_titles(&proj_dir);
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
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
        episodes.push(compile_episode_from_chapter(&client, *ch_num, &t, &ch_txt, &bible, &directives, &styled_assets, &voice_cast, ch_app, &cfg).await?);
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
pub async fn recompile_single_episode(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    episode_num: u32,
    config: Option<ScriptCompileConfig>,
) -> AppResult<ProjectDetail> {
    let cfg = config.unwrap_or_default();
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let hints: &[&str] = if cfg.target_video_model.contains("h3") { &["h3", "minimax", "storyboard"] } else { &["seedance", "storyboard"] };
    let directives = format!("{}{}", build_profile_prompt_directives(&profile), build_active_skills_prompt_block(workspace_root, &proj_dir, &["storyboard"], hints));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let voice_cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));
    let ch_app = archivist_ledger.as_ref().and_then(|l| l.pointer(&format!("/chapter_appearances/{episode_num}")));

    let ch_path = proj_dir.join("chapters").join(format!("ch_{episode_num:03}.md"));
    let ch_txt = fs::read_to_string(&ch_path).map_err(|_| AppError::not_found(format!("找不到第 {episode_num} 章原稿")))?;
    let titles = collect_chapter_titles(&proj_dir);
    let title = titles.get(&episode_num).cloned().unwrap_or_else(|| format!("第{episode_num}集"));

    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    emit_progress(app, slug, "drama_shotlist", &format!("正在按最新设定重编 EP{episode_num:03}《{title}》..."), 55);
    let new_ep = compile_episode_from_chapter(&client, episode_num, &title, &ch_txt, &bible, &directives, &styled, &voice_cast, ch_app, &cfg).await?;

    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let mut pack = read_json_opt(&pack_path).unwrap_or_else(|| json!({"schema_version": "nw-drama-pack/2.0", "episodes": []}));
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
pub fn save_drama_pack_doc(
    workspace_root: &Path,
    slug: &str,
    mut drama_pack: Value,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    if let Some(eps) = drama_pack.get_mut("episodes").and_then(Value::as_array_mut) {
        for ep in eps.iter_mut() {
            let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
            let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
            ep["episode_script"] = json!(script);
            ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
            ep["script_sha256"] = json!(sha256_hex(&script));
            ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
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
