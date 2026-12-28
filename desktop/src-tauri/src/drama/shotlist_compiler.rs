//! 可调规格分集剧本、多语种/方言音画同步分镜与松耦合后期 BGM 卡点编译器。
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
use crate::drama::director_plan::{lint_and_enrich_episode_blocks, plan_episode_cinematography};
use crate::drama::episode_context::{build_role_directive_bundle, compiler_engine_tag, resolve_effective_clip_ceiling, resolve_parent_context, RoleDirectiveBundle};
use crate::drama::episode_verifier::{assign_dynamic_clip_timings, finalize_episode_compile_status, sync_and_verify_episode_refs};
use crate::drama::prompt_load_guard::{analyze_episode_prompt_load, assess_plan_structural_load};
use crate::drama::music_director::{build_music_library_brief, compile_music_pack};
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
fn default_video_model() -> String { "minimax_h3".into() }

/// 剧本与分镜转制可调参数配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptCompileConfig {
    pub chapter_nums: Vec<u32>, pub target_episode_sec: u32, pub block_duration_sec: u32,
    pub aspect_ratio: String, pub max_line_chars: u32, pub no_sub_no_bgm_lock: bool,
    pub silence_lock: bool, pub dialogue_mode: String, pub screenplay_first: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub action_timing: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub screenplay_v2: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub disable_auto_repair: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub force_full_recompile: bool,
    #[serde(default = "default_video_model")] pub target_video_model: String,
}

impl Default for ScriptCompileConfig {
    fn default() -> Self {
        Self {
            chapter_nums: Vec::new(), target_episode_sec: 0, block_duration_sec: 15,
            aspect_ratio: "9:16".into(), max_line_chars: 18, no_sub_no_bgm_lock: true,
            silence_lock: true, dialogue_mode: "audio_video_sync".into(),
            target_video_model: default_video_model(), screenplay_first: false, action_timing: false, screenplay_v2: false, disable_auto_repair: false, force_full_recompile: false,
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

fn postprocess_block_and_subshots(blk: &mut Value, vc: &Value, spec: crate::drama::video_prompt_adapter::VideoModelSpec, objs: &[String]) {
    bind_block_voice_tokens(blk, vc, spec); enforce_video_block_limits(blk, spec); strip_object_speaker_mouths(blk, objs);
    for sub in blk.get_mut("subshots").and_then(Value::as_array_mut).into_iter().flatten() {
        bind_block_voice_tokens(sub, vc, spec); enforce_video_block_limits(sub, spec); strip_object_speaker_mouths(sub, objs);
    }
}
#[allow(clippy::too_many_arguments)]
async fn compile_episode_from_chapter(
    client: &LLMClient, workspace_root: &Path, proj_dir: &Path, ep_num: u32, title: &str, chapter_text: &str, bible: &Value,
    directives: &RoleDirectiveBundle, acting: &str, styled_assets: &Value, voice_cast: &Value,
    chapter_appearance: Option<&Value>, neighbor_hint: &str, music_brief: &str, cfg: &ScriptCompileConfig, input_key:&str, resume: Option<&super::screenplay::pending::Resume>, prev_ep: Option<&Value>,
) -> AppResult<Value> {
    let mut repairs = super::screenplay::repair::Budget::new(cfg, proj_dir.join("drama"), input_key);
    let model_spec = resolve_video_model_spec(&cfg.target_video_model);
    let (max_clip_sec, clip_cap_note) = resolve_effective_clip_ceiling(cfg, model_spec);
    let pacing_desc = build_episode_pacing_directive(cfg.target_episode_sec, max_clip_sec, &cfg.aspect_ratio, chapter_text.chars().count());
    let max_chars = cfg.max_line_chars.clamp(10, 40);
    let asset_tokens = super::visual_review::chapter_tokens(collect_visual_asset_tokens(styled_assets),styled_assets,chapter_text,cfg.screenplay_first);
    let voice_tokens = collect_locked_voice_tokens(voice_cast);
    let base_dialect = if cfg.screenplay_first && model_spec.id=="minimax_h3" {super::video_prompt_dialects::locked_h3(model_spec,max_clip_sec,&cfg.aspect_ratio,cfg.no_sub_no_bgm_lock)} else {build_video_model_prompt_directive(model_spec, max_clip_sec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, &cfg.dialogue_mode)};
    let model_directive = format!("{base_dialect}{}", directives.translator_skills);

    let lock_rule = if cfg.no_sub_no_bgm_lock { "严格执行无配乐、无旁白、无字幕、无水印硬锁（BGM 全部走后期独立建议单）" } else { "仅允许台词间隙极克制氛围配乐、无旁白、无字幕、无水印" };
    let mode_rule = if cfg.dialogue_mode == "silent_post_dub" { "【纯画面+后期配音模式】：台词单独记录在 `dialogue_lines`。" } else { "【同期音画直出模式】：台词逐字保留在 `dialogue_lines`，活人清晰口型、器物角色本体微震不长嘴。" };
    let visual_anchor = styled_assets.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("实拍35mm电影写实质感");
    let accent_guide = super::screenplay::build_voice_accent_guide(voice_cast);
    let appearance_hint = chapter_appearance.filter(|v| ["present_character_names", "present_scene_names", "present_prop_names", "dramatic_anchors", "weapon_prop_states", "chapter_state_observations"].iter().any(|k| v.get(*k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()))).and_then(|v| serde_json::to_string(v).ok()).map(|s| format!("\n【本章场记出场清单、剧情锚点与武器持有状态（严禁跨章串戏，章内状态观察按原文时序发生，勿预置到起幅）】：{s}")).unwrap_or_default();

    let obj_speakers: Vec<String> = styled_assets.get("character_sheets").and_then(Value::as_array)
        .map(|a| a.iter().filter(|c| c.get("is_object_speaker").and_then(Value::as_bool) == Some(true)).filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from)).collect()).unwrap_or_default();
    let obj_hint = if obj_speakers.is_empty() { String::new() } else { format!("\n【器物发声角色（严禁写“嘴部清楚/口型同步”，保持原物外观绝不长嘴，仅本体震动传声）】：{}", obj_speakers.join("、")) };
    let hybrid_hint = super::visual_review::direction(ep_num, bible, styled_assets, !cfg.screenplay_first);
    let model_directive = format!("{model_directive}\n{hybrid_hint}");
    let hybrid_hint = if cfg.screenplay_first {hybrid_hint + acting} else {hybrid_hint + &super::visual_review::outfit_evidence(chapter_text, chapter_appearance, styled_assets) + acting};
    let voice_token_section = if voice_tokens.is_empty() { "（当前尚无已锁定本地参考声纹，按自然语气/方言提示书写即可）".to_string() } else { voice_tokens.join(", ") };
    let mut bible_brief = json!({"series_title": bible.get("series_title").cloned().unwrap_or_else(|| json!("")), "logline": bible.get("logline").cloned().unwrap_or_else(|| json!("")), "world_rules": bible.get("world_rules").cloned().unwrap_or_else(|| json!([])), "character_agency_anchors": crate::drama::production_guards::extract_bible_agency_anchors(bible)});
    let (mut ep,director_plan,plan_load) = if cfg.screenplay_first {
        super::screenplay::source_scope::scope(&mut bible_brief, chapter_text);
        let scene_ctx = super::screenplay::source_scope::load_chapter_with_source(proj_dir, ep_num, chapter_text);
        let eff_neighbor = super::screenplay::source_scope::neighbor_with_same_scene(neighbor_hint, &scene_ctx);
        let stage_data = [bible, styled_assets, voice_cast, chapter_appearance.unwrap_or(&Value::Null)];
        let skeys = super::screenplay::stage_keys(cfg, chapter_text, acting, &eff_neighbor, music_brief, &directives.writer_directives, &directives.director_skills, &directives.translator_skills, &stage_data, workspace_root, &proj_dir.join("drama"));
        let context = super::screenplay::source_scope::build_isolated_episode_context_with_scene(ep_num, title, visual_anchor, &hybrid_hint, &appearance_hint, neighbor_hint, &super::visual_review::writer_tokens(&asset_tokens), lock_rule, &bible_brief, chapter_text, &scene_ctx);
        let reuse_plan = if resume.is_some() { super::screenplay::StageReuse::None } else { super::screenplay::resolve_stage_reuse(prev_ep, &skeys, cfg)? };
        let voice_ctx = format!("{accent_guide}{obj_hint}\n可用音色 {voice_token_section}。");
        let (mut episode, plan) = match reuse_plan {
            super::screenplay::StageReuse::DirectionLocked(reused_ep, reused_bp) => (reused_ep, reused_bp),
            super::screenplay::StageReuse::ScreenplayLocked { doc, script_text } => {
                let (mut e, p) = super::screenplay::compile(client,&mut repairs,ep_num,chapter_text,&context,&voice_ctx,music_brief,&asset_tokens,chapter_appearance,directives,cfg,model_spec.min_sec,max_clip_sec,model_spec,styled_assets,voice_cast,&proj_dir.join("drama"),input_key,None,Some((doc, script_text))).await?;
                e["stage_reuse_mode"] = json!("screenplay_locked");
                (e, p)
            }
            super::screenplay::StageReuse::None => super::screenplay::compile(client,&mut repairs,ep_num,chapter_text,&context,&voice_ctx,music_brief,&asset_tokens,chapter_appearance,directives,cfg,model_spec.min_sec,max_clip_sec,model_spec,styled_assets,voice_cast,&proj_dir.join("drama"),input_key,resume,None).await?,
        };
        episode["title"]=json!(title); episode["skill_injection_manifest"] = directives.manifests.clone(); episode["stage_cache_keys"] = skeys;
        let load=assess_plan_structural_load(&plan,model_spec.max_images);
        (episode,plan,load)
    } else {
        let profile_directives = &directives.legacy_directives;
        let sys = format!(
            "你是顶级 AI 短剧/漫剧总编剧与分镜架构师。现在是【第 2A 阶段：按第 1 阶段全剧本动态时长蓝图输出完整影视剧本、BGM 建议单与扁平动态镜头骨架】（暂不写长英文/中文提示词，由 Pass-2B 分批精编防截断）：\n\
{profile_directives}\n\
【硬性规则】：\n\
1. 单句台词 <= {max_chars} 字；{lock_rule}；{mode_rule}\n\
2. 角色若带方言或外语，台词用词严格锁定对应方言/语种；未指定身份且无需固定音色的一次性无线电通报用 anonymous_radio，具名或持续出场者用 named_offscreen 并按角色表绑定，禁止以画外或无口型规避；\n\
3. 按导演蓝图顺序覆盖全部任务。按接力子镜入场需求设计上镜末机位，保留物件支撑与事件内动作链。每块必填原蓝图号 `source_blueprint_index`，`block_index` 与接力父镜 `relay_from_block_index` 用拆分后的任务序号。按自然动作分配 `target_duration_sec`，`generation_duration_sec` 在 `{}~{max_clip_sec}s`，不凑满时长。短动作按裁剪策略留余量，keep_tail 延持起姿，keep_head 延持尾姿。剧本和 beat_summary 保留完整 7 要素因果链及画外动机，逐块填写素材引用和对白。\n\
未拆分（同一原蓝图号仅一块）：沿用蓝图时长，省略 entry_state、exit_state、physical_events、motion_designs、spatial_interactions、must_keep_beats、gear_states、source_beat_indices、source_gear_indices、source_motion_indices、source_spatial_indices，程序按原蓝图号补全事实。\n\
确需减载（含 split_recommended=true）可沿 safe_split_boundaries 或自然动作结束点拆成连续任务，严禁切断 avoid_during_action，多形态切换放在任务边界。仅拆分子块在下方通用骨架上追加以下字段，每个子块都要填：\n\
- entry_state、exit_state 各为对象，至少含 characters、completed_events、environment_damage、weapons_props、world_physics 中一个字符串数组。交界状态衔接，保留已发生的不可逆变化。\n\
- 子块按本任务局部秒数填写 camera_cut_points，确认无切镜写 []，未定则省略，不照搬父镜切点。每个子块必填 source_beat_indices、source_gear_indices、source_motion_indices、source_spatial_indices，分别引用原蓝图 must_keep_beats、gear_states、motion_designs、spatial_interactions 内从 1 开始的序号，无则 []。关键拍恰好一次，装备按出现范围分配。高风险蓝图若前后各有独立结果，优先在两者之间按自然时长拆任务，使用局部 action_feasibility，不必继承整块风险。动作与空间关系按实际发生子块分配，全组覆盖每个原序号，切勿复制到无关子块。physical_events 以子块起点为零计秒，无则 []，受保护事件保留 event_id 且完整归属一块。程序按索引还原动作及空间条目，勿照抄。仅当确有局部变化时输出该子块对应字段的完整新数组，按需填 gear_states 与 offscreen_entity_ids。\n\
4. `bgm_cue_sheet` 合并为 2~4 个跨镜情绪段（**必须同时填准确 `block_id` 如 `S01-S04` 与稳定镜头 ID 数组 `block_keys` 如 `[\"shot-ep01-01\",\"shot-ep01-02\"]`**，后期插删镜头时按稳定 ID 自动重映射）；`episode_script` 控制在 800～1100 字。\n\
仅输出单行紧凑 JSON 对象，无缩进、无代码围栏，剧本内换行用 JSON 转义。通用骨架（拆分子块须按第 3 条追加字段）：\n\
{{\
  \"title\": str, \"episode_outline\": str, \"episode_script\": str, \"present_asset_ids\": [\"char-001\"],\
  \"bgm_cue_sheet\": {{\"recommended_mood\": str, \"ducking_db\": -16, \"cues\": [{{\"time_range\": \"00:00-00:32\", \"block_id\": \"S01-S04\", \"block_keys\": [\"shot-ep01-01\"], \"track_title\": str, \"anchor_quote\": str, \"action\": str, \"note\": str}}]}},\
  \"video_15s_blocks\": [{{\"block_index\": 1, \"source_blueprint_index\": 1, \"target_duration_sec\": 7.0, \"generation_duration_sec\": 7, \"continuity_mode\": \"independent\", \"relay_from_block_index\": null, \"aspect_ratio\": \"{}\", \"shot_size\": str, \"lens_mm\": \"35mm\", \"camera\": str, \"lighting\": str, \"transition\": str, \"beat_summary\": str, \"referenced_assets\": [\"@drama{{...}}\"], \"dialogue_lines\": [{{\"speaker\": str, \"voice_source_type\": \"named_character|named_offscreen|named_announcer|anonymous_pa|anonymous_radio|crowd_ambience|device_prompt\", \"vocal_bracket\": str, \"line\": str}}], \"silence_lock\": {}}}]}}",
            model_spec.min_sec, cfg.aspect_ratio, cfg.silence_lock
        );

            let director_plan = match plan_episode_cinematography(
            client, ep_num, title, chapter_text, bible, styled_assets, chapter_appearance,
            &pacing_desc, &cfg.aspect_ratio, max_clip_sec, model_spec.min_sec, model_spec.max_images, &hybrid_hint, neighbor_hint,
        ).await {
            Ok(p) => p,
            Err(e) => {
                let diag = proj_dir.join("drama").join(format!("ep{ep_num:03}_director_plan_failed_diag.json"));
                let diag_note = match atomic_write_json(&diag, &json!({"episode_num": ep_num, "compile_status": "director_plan_failed", "error_code": e.code.as_str(), "error_message": e.message, "failed_at": utc_now_iso()})) {
                    Ok(()) => format!("诊断：{}", diag.display()),
                    Err(we) => format!("诊断写盘失败：{}", we.message),
                };
                return Err(AppError::llm(format!("EP{ep_num:03} director_plan_failed（已中止下游编译并保留原稳定产物，{diag_note}）：{}", e.message)));
            }
        };
        let plan_load = assess_plan_structural_load(&director_plan, model_spec.max_images);
        let split_hint = plan_load.get("blocks").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(super::staging::planning_note).collect::<Vec<_>>())
            .filter(|v| !v.is_empty())
            .and_then(|v| serde_json::to_string(&v).ok())
            .map(|s| format!("\n\n【蓝图复核。先修支撑与接力构图、错开次要表演；风险提示不等于拆镜。split_recommended 为真时须减载或沿安全边界拆分】：\n{s}")).unwrap_or_default();
        let plan_section = serde_json::to_string(&director_plan).ok().map(|s| format!("\n\n【第 1 阶段已定稿动态时长导演蓝图（必须 100% 严格落实）】:\n{s}")).unwrap_or_default();
        let user = format!(
            "【本项目视觉画风锚点】：{visual_anchor}{hybrid_hint}\n\n【角色语种/方言声线硬锁表】：\n{accent_guide}{obj_hint}{appearance_hint}{neighbor_hint}{music_brief}{split_hint}{plan_section}\n\n【可用 `@drama` 视觉资产胶囊】：\n{}\n\n【可用 `@drama` 角色音色胶囊（有说话人时可挂入，单段 ≤ {}）】：\n{voice_token_section}\n\n【故事核心设定摘要】：\n{}\n\n【第 {ep_num} 章原文《{title}》】：\n{chapter_text}",
            asset_tokens.join(", "), model_spec.max_audios, serde_json::to_string(&bible_brief).unwrap_or_default()
        );
        let ep = client.call_json("reasoning", &format!("drama_ep{ep_num:02}"), &sys, &user, Some(16_384)).await?;
        (ep,director_plan,plan_load)
    };
    ep["episode_num"] = json!(ep_num); ep["director_plan_status"] = json!("completed"); ep["director_plan_load_check"] = plan_load.clone();
    lint_and_enrich_episode_blocks(&mut ep, Some(&director_plan));
    let actual_dur_sec = assign_dynamic_clip_timings(&mut ep, ep_num, model_spec.min_sec, max_clip_sec);
    if cfg.screenplay_first && cfg.action_timing {
        super::screenplay::action_timing::review(client, ep_num, &mut ep).await;
    }
    let mut compile_errors: Vec<String> = Vec::new();
    let shots_partial = match compile_episode_shots_in_batches(client, &mut repairs, chapter_text, ep_num, &mut ep, Some(&director_plan), styled_assets, voice_cast, &obj_speakers, &asset_tokens, &voice_tokens, &model_directive, &directives.translator_skills, model_spec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, &cfg.dialogue_mode).await {
        Ok(rep) if !rep.failed_batches.is_empty() || rep.completed_blocks < rep.expected_blocks => {
            compile_errors.extend(rep.failed_batches);
            if rep.completed_blocks < rep.expected_blocks { compile_errors.push(format!("仅完成 {}/{} 镜", rep.completed_blocks, rep.expected_blocks)); }
            compile_errors.push("提示词批次不完整，已跳过整集终审".into()); true
        }
        Err(e) => { compile_errors.push(format!("Pass-2B 异常，已跳过整集终审: {}", e.message)); true }
        Ok(_) => false,
    };
    let pre_audit_load = analyze_episode_prompt_load(&mut ep, model_spec);
    let audit_pending = shots_partial || match audit_and_polish_episode(client, &mut repairs, &proj_dir.join("drama"), ep_num, &mut ep, chapter_text, bible, chapter_appearance, Some(&director_plan), styled_assets, voice_cast, &obj_speakers, model_spec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, Some(&pre_audit_load)).await {
        Ok(_) => false,
        Err(e) => { compile_errors.push(format!("Pass-3 未完成: {}", e.message)); true }
    };
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for blk in blks.iter_mut() {
            if let Some(obj) = blk.as_object_mut() { obj.remove("action_timing_notes"); }
            postprocess_block_and_subshots(blk, voice_cast, model_spec, &obj_speakers);
        }
    }
    lint_and_enrich_episode_blocks(&mut ep, Some(&director_plan));
    super::screenplay::review::check_clocks(&mut ep,chapter_text);
    let sv = sync_and_verify_episode_refs(&mut ep, proj_dir, styled_assets, voice_cast, model_spec);
    let audit_pending = audit_pending || ep["director_checks"]["passed"] == false;
    compile_errors.extend(ep["director_checks"]["issues"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
    finalize_episode_compile_status(&mut ep, proj_dir, ep_num, shots_partial, audit_pending, &compile_errors, &sv)?;
    let has_blocks = ep.get("video_15s_blocks").and_then(Value::as_array).is_some_and(|b| !b.is_empty());
    let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n");
    if !has_blocks || script.trim().is_empty() {
        return Err(AppError::llm(format!("EP{ep_num:03} 编译未产出有效分镜（已保留原数据未覆盖）：{}", ep.get("episode_outline").and_then(Value::as_str).unwrap_or("空剧本或 0 个分镜块"))));
    }
    let (ev_s, ev_e, ev_q) = build_utf16_evidence(&script);
    ep["source_chapter_num"] = json!(ep_num); ep["episode_id"] = json!(format!("ep-{ep_num:03}"));
    ep["compiler_engine"] = json!(compiler_engine_tag(cfg)); ep["effective_max_clip_sec"] = json!(max_clip_sec);
    if let Some(note) = clip_cap_note { ep["config_adjustments"] = json!([note]); }
    ep["target_duration_sec"] = json!(actual_dur_sec.round() as u32); ep["aspect_ratio"] = json!(cfg.aspect_ratio); ep["dialogue_mode"] = json!(cfg.dialogue_mode);
    ep["target_video_model"] = json!(model_spec.id); ep["available_prompt_dialects"] = json!([model_spec.id]);
    ep["episode_script"] = json!(script); ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
    ep["script_sha256"] = json!(sha256_hex(&script)); ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
    Ok(ep)
}

/// 按用户指定的 `ScriptCompileConfig` 一键编译或刷新短剧制片包（先逐章跑专职场记 Agent 防漏项）。
pub async fn compile_full_drama_pack(
    app: Option<&AppHandle>, workspace_root: &Path, slug: &str, config: Option<ScriptCompileConfig>,
) -> AppResult<ProjectDetail> {
    let cfg = config.unwrap_or_default();
    super::screenplay::validate_config(&cfg)?;
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    crate::novel::workspace_descriptor::ensure_workspace_action(&proj_dir, "compile_drama")?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).ok_or_else(|| AppError::not_found("找不到 story_bible.json，请先生成或导入小说章节"))?;
    let profile = load_creation_profile(&proj_dir, &bible);
    let directives = build_role_directive_bundle(workspace_root, &proj_dir, &profile, &cfg);
    let directives_fp = format!("{}\n{}\n{}", directives.writer_directives, directives.director_skills, directives.translator_skills);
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
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
    let music_brief = build_music_library_brief(music_doc.as_ref());
    let prev_eps = read_json_opt(&pack_path).and_then(|p| p.get("episodes").and_then(Value::as_array).cloned()).unwrap_or_default();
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
        atomic_write_json(&pack_path, &ckpt)?;
        super::screenplay::pending::clear(&proj_dir.join("drama"),*ch_num);
    }
    super::screenplay::preserve_unselected(&mut episodes,prev_eps);
    let engine = compiler_engine_tag(&cfg);
    let persisted_cfg = super::screenplay::stage_reuse::persisted_compile_config(&cfg);
    let drama_pack = normalize_drama_pack(Some(json!({"schema_version": "nw-drama-pack/2.0", "compiler_engine": engine, "generated_at": utc_now_iso(), "compile_config": persisted_cfg, "episode_count": episodes.len(), "episodes": episodes}))).unwrap_or_else(|| json!({}));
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
            super::screenplay::invalidate_edits(ep);
        }
    }
    drama_pack["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("drama").join("drama_pack.json"), &drama_pack)?;
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
#[path = "shotlist_compiler_tests.rs"]
mod tests;
