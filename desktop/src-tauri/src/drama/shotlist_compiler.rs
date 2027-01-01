//! 可调规格分集剧本、多语种/方言音画同步分镜与松耦合后期 BGM 卡点编译器。
//! 1. 编译前自动运行「单章场记 Agent（`sync_project_archivist`）」补齐各章出场人物、换装与独立道具；
//! 2. 视频分镜支持 `audio_video_sync`（主流 80%+ 原生音画同步直出，自动把角色方言/外语口音锁写入发声括号，强制 `无BGM` 锁）
//!    与 `silent_post_dub`（20% 纯画面+后期独立配音模式）一键切换；
//! 3. 每集独立产出《后期 BGM 配乐与时间点/台词双锚点建议单（`bgm_cue_sheet`）》，与视频镜头完全松耦合。
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use tauri::AppHandle;
use crate::drama::archivist::sync_project_archivist;
use crate::drama::director_plan::{lint_and_enrich_episode_blocks, plan_episode_cinematography};
use crate::drama::episode_context::{build_role_directive_bundle, compiler_engine_tag, resolve_effective_clip_ceiling, resolve_parent_context, RoleDirectiveBundle};
use crate::drama::episode_verifier::{assign_dynamic_clip_timings, finalize_episode_compile_status, sync_and_verify_episode_refs};
use crate::drama::prompt_load_guard::{analyze_episode_prompt_load, assess_plan_structural_load};
use crate::drama::music_director::compile_music_pack;
use crate::drama::normalizer::{normalize_drama_pack, normalize_styled_assets, normalize_voice_cast};
use crate::drama::shotlist_postprocess::{bind_block_voice_tokens, collect_visual_asset_tokens, hydrate_voice_cast_from_disk, sync_episode_derived_fields};
use crate::drama::{storyboard_critic::audit_and_polish_episode, subshot_compiler::compile_episode_shots_in_batches};
use crate::drama::video_prompt_adapter::{build_episode_pacing_directive, build_video_model_prompt_directive, collect_locked_voice_tokens, enforce_video_block_limits, resolve_video_model_spec, strip_object_speaker_mouths};
use crate::drama::voice_catalog::compile_voice_cast;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::load_creation_profile;
use crate::novel::storage::{atomic_write_json, collect_chapter_titles, list_chapter_numbers, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;
mod config;
pub use config::ScriptCompileConfig;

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

fn postprocess_block_and_subshots(blk: &mut Value, vc: &Value, spec: crate::drama::video_prompt_adapter::VideoModelSpec, objs: &[String]) {
    bind_block_voice_tokens(blk, vc, spec); enforce_video_block_limits(blk, spec); strip_object_speaker_mouths(blk, objs);
    for sub in blk.get_mut("subshots").and_then(Value::as_array_mut).into_iter().flatten() {
        bind_block_voice_tokens(sub, vc, spec); enforce_video_block_limits(sub, spec); strip_object_speaker_mouths(sub, objs);
    }
}
// 运行中用户可编辑工作区。版本有变化时保护磁盘上的稿件。
fn check_pack(path:&Path, expected:&Option<Option<String>>)->AppResult<()> {
    if let Some(before) = expected {
        if path.try_exists().map_err(|e|AppError::io(e.to_string()))? != before.is_some()
            || read_json_opt(path).map(|v|sha256_hex(&v.to_string())) != *before {
            return Err(AppError::invalid("编译期间分集包已变更，保留当前版本，未覆盖"));
        }
    }
    Ok(())
}
mod episode;
use episode::compile_episode_from_chapter;

/// 按用户指定的 `ScriptCompileConfig` 一键编译或刷新短剧制片包（先逐章跑专职场记 Agent 防漏项）。
pub async fn compile_full_drama_pack(
    app: Option<&AppHandle>, workspace_root: &Path, slug: &str, config: Option<ScriptCompileConfig>,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    crate::novel::workspace_descriptor::ensure_workspace_action(&proj_dir, "compile_drama")?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).ok_or_else(|| AppError::not_found("找不到 story_bible.json，请先生成或导入小说章节"))?;
    let profile = load_creation_profile(&proj_dir, &bible);
    let mut cfg = ScriptCompileConfig::resolve(config, &proj_dir, &profile);
    super::screenplay::validate_config(&cfg)?;
    cfg.adaptation_goal = cfg.adaptation_goal.or(profile.adaptation_goal);
    let directives = build_role_directive_bundle(workspace_root, &proj_dir, &profile, &cfg);
    let directives_fp = format!("{}\n{}\n{}", directives.writer_directives, directives.director_skills, directives.translator_skills) + &directives.review;
    let all_nums = list_chapter_numbers(&proj_dir);
    if all_nums.is_empty() { return Err(AppError::invalid("当前项目尚无章节，无法编译剧本与分镜")); }
    let target_eps: Vec<u32> = if cfg.chapter_nums.is_empty() { all_nums.iter().copied().take(24).collect() } else { cfg.chapter_nums.iter().copied().filter(|n| all_nums.contains(n)).collect() };
    if target_eps.is_empty() { return Err(AppError::invalid("所选章节范围为空")); }
    let _ = sync_project_archivist(app, workspace_root, slug, false).await?;
    let styled_assets = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let regular = super::casting::directions(&proj_dir, &styled_assets)?;
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "drama_shotlist", 55);
    emit_progress(app, slug, "drama_voice", "正在对齐全角色多语种/方言音色选角与捏音色提示词...", 28);
    let vc_raw = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let has_vc = vc_raw.as_ref().and_then(|v| v.get("generated_at")).is_some();
    let mut voice_cast = if has_vc { normalize_voice_cast(vc_raw, &bible, Some(&styled_assets)) } else { compile_voice_cast(&client, &proj_dir, &bible, Some(&styled_assets)).await? };
    if hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast) || has_vc { atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voice_cast)?; }
    let titles = collect_chapter_titles(&proj_dir);
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let music_doc = crate::drama::story_score::for_use(&proj_dir);
    let music_brief = crate::drama::story_score::brief(music_doc.as_ref());
    let baseline = read_json_opt(&pack_path);
    let mut expected = cfg.screenplay_v2.then(||baseline.as_ref().map(|p|sha256_hex(&p.to_string())));
    let prev_eps = baseline.and_then(|p| p.get("episodes").and_then(Value::as_array).cloned()).unwrap_or_default();
    let mut episodes: Vec<Value> = Vec::new();
    let mut finished=Vec::new();
    for (idx, ch_num) in target_eps.iter().enumerate() {
        let pct = 35 + (((idx + 1) * 48) / target_eps.len()) as u8;
        let t = titles.get(ch_num).cloned().unwrap_or_else(|| format!("第{ch_num}集"));
        emit_progress(app, slug, "drama_shotlist", &format!("正在编译 EP{ch_num:03}《{t}》音画分镜与后期 BGM 卡点单..."), pct);
        let ch_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"))).unwrap_or_default();
        let ch_app = archivist_ledger.as_ref().and_then(|l| l.pointer(&format!("/chapter_appearances/{ch_num}")));
        let neighbor_hint = resolve_parent_context(&proj_dir, *ch_num, &episodes, &prev_eps);
        let eff_neighbor = super::screenplay::source_scope::neighbor_with_same_scene(&neighbor_hint, &super::screenplay::source_scope::load_chapter_with_source(&proj_dir, *ch_num, &ch_txt));
        let acting = super::screenplay::with_intent(&bible, super::actor_launch::guest::for_episode(&proj_dir,*ch_num,&regular,&ch_txt)?);
        let key=super::screenplay::input_key(&cfg,&acting,&[&ch_txt,&directives_fp,&eff_neighbor,&music_brief],&[&bible,&styled_assets,&voice_cast,ch_app.unwrap_or(&Value::Null)],workspace_root,&proj_dir.join("drama"));
        if !cfg.force_full_recompile {
            if let Some(done) = super::screenplay::reuse(&prev_eps,*ch_num,&key,cfg.screenplay_first)? {
                episodes.push(done.clone()); continue;
            }
        }
        let prev_for_ep = prev_eps.iter().find(|e| e["episode_num"].as_u64() == Some(*ch_num as u64));
        if cfg.force_full_recompile { if let Some(p) = prev_for_ep { super::screenplay::stage_reuse::backup_episode_before_force(&proj_dir, *ch_num, p)?; } }
        let mut ep_doc = compile_episode_from_chapter(&client, workspace_root, &proj_dir, *ch_num, &t, &ch_txt, &bible, &directives, &acting, &styled_assets, &voice_cast, ch_app, &neighbor_hint, &music_brief, &cfg,&key,None,prev_for_ep).await?;
        sync_episode_derived_fields(&mut ep_doc, &styled_assets, &voice_cast, music_doc.as_ref());
        super::screenplay::stamp(&mut ep_doc,key);
        episodes.push(ep_doc);
        finished.push(*ch_num);
        if !prev_eps.is_empty() { continue; }
        let persisted_cfg = super::screenplay::stage_reuse::persisted_compile_config(&cfg);
        let ckpt = normalize_drama_pack(Some(json!({"schema_version": "nw-drama-pack/2.0", "generated_at": utc_now_iso(), "compile_config": &persisted_cfg, "episode_count": episodes.len(), "episodes": &episodes}))).unwrap_or_else(|| json!({}));
        check_pack(&pack_path,&expected)?;
        atomic_write_json(&pack_path, &ckpt)?;
        if expected.is_some() {expected=Some(Some(sha256_hex(&ckpt.to_string())))}
        super::screenplay::pending::clear(&proj_dir.join("drama"),*ch_num);
    }
    super::screenplay::preserve_unselected(&mut episodes,prev_eps);
    let engine = compiler_engine_tag(&cfg);
    let persisted_cfg = super::screenplay::stage_reuse::persisted_compile_config(&cfg);
    let drama_pack = normalize_drama_pack(Some(json!({"schema_version": "nw-drama-pack/2.0", "compiler_engine": engine, "generated_at": utc_now_iso(), "compile_config": persisted_cfg, "episode_count": episodes.len(), "episodes": episodes}))).unwrap_or_else(|| json!({}));
    check_pack(&pack_path,&expected)?;
    atomic_write_json(&pack_path, &drama_pack)?;
    for n in finished {super::screenplay::pending::clear(&proj_dir.join("drama"),n);}

    if !proj_dir.join("drama").join("music_pack.json").is_file() {
        emit_progress(app, slug, "drama_bgm", "正在创作 A/B 双方向独立后期配乐与主题曲...", 90);
        compile_music_pack(&client, &proj_dir, &bible, &voice_cast, target_eps.len()).await?;
    }

    emit_progress(app, slug, "idle", "分集音画分镜、后期 BGM 卡点单与全角色资产已就绪！", 100);
    get_project_detail(workspace_root, slug)
}

mod single;
pub use single::recompile_single_episode;
pub(crate) use single::recompile_with;
pub(crate) use super::screenplay::pending::{list as pending_list, Resume};

/// 保存用户在「剧本与分镜台」修改的分集剧本、分镜块与 BGM 卡点单（自动重算 UTF-16 指纹）。
pub fn save_drama_pack_doc(workspace_root: &Path, slug: &str, mut drama_pack: Value) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let mut vc = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    hydrate_voice_cast_from_disk(&proj_dir, &mut vc);
    let music_doc = crate::drama::story_score::for_use(&proj_dir);
    if let Some(eps) = drama_pack.get_mut("episodes").and_then(Value::as_array_mut) {
        for ep in eps.iter_mut() {
            let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
            let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
            ep["episode_script"] = json!(script);
            ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
            ep["script_sha256"] = json!(sha256_hex(&script));
            ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
            sync_episode_derived_fields(ep, &styled, &vc, music_doc.as_ref());
            super::screenplay::invalidate_edits(ep);
            super::screenplay::runtime::refresh_saved(ep);
        }
    }
    drama_pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("drama").join("drama_pack.json"), &drama_pack)?;
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
#[path = "shotlist_compiler_tests.rs"]
mod tests;
