//! 单集编译。只有新稿的可定位终审冲突允许在本集共享额度内重入一次。
use super::*;
#[allow(clippy::too_many_arguments)]
pub(super) async fn compile_episode_from_chapter(
    client: &LLMClient, workspace_root: &Path, proj_dir: &Path, ep_num: u32, title: &str, chapter_text: &str, bible: &Value,
    directives: &RoleDirectiveBundle, acting: &str, styled_assets: &Value, voice_cast: &Value,
    chapter_appearance: Option<&Value>, neighbor_hint: &str, music_brief: &str, cfg: &ScriptCompileConfig, input_key:&str, resume: Option<&crate::drama::screenplay::pending::Resume>, prev_ep: Option<&Value>,
) -> AppResult<Value> {
    let mut repairs = crate::drama::screenplay::repair::Budget::new(cfg, proj_dir.join("drama"), input_key);
    let mut first = None;
    loop {
        let result = attempt(client,workspace_root,proj_dir,ep_num,title,chapter_text,bible,directives,acting,styled_assets,
            voice_cast,chapter_appearance,neighbor_hint,music_brief,cfg,input_key,resume,prev_ep,&mut repairs).await;
        if repairs.replaying() {
            return match result {
                Ok(mut ep) => {
                    repairs.finish_retake(&mut ep)?;
                    Ok(ep)
                }
                Err(err) => Err(AppError::llm(format!("{}；跨阶段修订未通过，保留原待审稿：{}", first.unwrap_or_default(), err.message))),
            };
        }
        let Err(err) = result else {return result};
        if resume.is_some() || !repairs.begin_retake(client,ep_num,chapter_text,cfg).await {
            return Err(err);
        }
        first=Some(err.message);
    }
}

#[allow(clippy::too_many_arguments)]
async fn attempt(
    client: &LLMClient, workspace_root: &Path, proj_dir: &Path, ep_num: u32, title: &str, chapter_text: &str, bible: &Value,
    directives: &RoleDirectiveBundle, acting: &str, styled_assets: &Value, voice_cast: &Value,
    chapter_appearance: Option<&Value>, neighbor_hint: &str, music_brief: &str, cfg: &ScriptCompileConfig, input_key:&str, resume: Option<&crate::drama::screenplay::pending::Resume>, prev_ep: Option<&Value>,
    repairs: &mut crate::drama::screenplay::repair::Budget,
) -> AppResult<Value> {
    let model_spec = resolve_video_model_spec(&cfg.target_video_model);
    let (max_clip_sec, clip_cap_note) = resolve_effective_clip_ceiling(cfg, model_spec);
    let pacing_desc = build_episode_pacing_directive(&cfg.director_timing(), max_clip_sec, &cfg.aspect_ratio) + &directives.planner;
    let max_chars = cfg.max_line_chars.clamp(10, 40);
    let asset_tokens = crate::drama::visual_review::chapter_tokens(collect_visual_asset_tokens(styled_assets),styled_assets,chapter_text,cfg.screenplay_first);
    let filtered = cfg.screenplay_first.then(||crate::drama::screenplay::contract::screen_cast(voice_cast));
    let screen_cast = filtered.as_ref().unwrap_or(voice_cast);
    let voice_tokens = collect_locked_voice_tokens(screen_cast);
    let prompt_mode = if cfg.adaptation_goal == Some(crate::novel::adaptation_goal::AdaptationGoal::Silent) { "silent_story" } else { &cfg.dialogue_mode };
    let base_dialect = if cfg.screenplay_first && model_spec.id=="minimax_h3" {crate::drama::video_prompt_dialects::locked_h3(model_spec,max_clip_sec,&cfg.aspect_ratio,cfg.no_sub_no_bgm_lock,prompt_mode)} else {build_video_model_prompt_directive(model_spec, max_clip_sec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, prompt_mode)};
    let model_directive = format!("{base_dialect}{}", directives.translator_skills);
    let lock_rule = if cfg.no_sub_no_bgm_lock { "严格执行无配乐、无旁白、无字幕、无水印硬锁（BGM 全部走后期独立建议单）" } else { "仅允许台词间隙极克制氛围配乐、无旁白、无字幕、无水印" };
    let mode_rule = if cfg.dialogue_mode == "silent_post_dub" { "【纯画面+后期配音模式】：台词单独记录在 `dialogue_lines`。" } else { "【同期音画直出模式】：台词逐字保留在 `dialogue_lines`，只在说话人口部清楚可见时同步口型，可切听者或操作对象并延续原声，器物角色本体微震不长嘴。" };
    let visual_anchor = styled_assets.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("实拍35mm电影写实质感");
    let accent_guide = crate::drama::screenplay::build_voice_accent_guide(screen_cast);
    let appearance_hint = chapter_appearance.filter(|v| ["present_character_names", "present_scene_names", "present_prop_names", "dramatic_anchors", "weapon_prop_states", "chapter_state_observations"].iter().any(|k| v.get(*k).and_then(Value::as_array).is_some_and(|a| !a.is_empty()))).and_then(|v| serde_json::to_string(v).ok()).map(|s| format!("\n【本章场记出场清单、剧情锚点与武器持有状态（严禁跨章串戏，章内状态观察按原文时序发生，勿预置到起幅）】：{s}")).unwrap_or_default();

    let obj_speakers: Vec<String> = styled_assets.get("character_sheets").and_then(Value::as_array)
        .map(|a| a.iter().filter(|c| c.get("is_object_speaker").and_then(Value::as_bool) == Some(true)).filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from)).collect()).unwrap_or_default();
    let obj_hint = if obj_speakers.is_empty() { String::new() } else { format!("\n【器物发声角色（严禁写“嘴部清楚/口型同步”，保持原物外观绝不长嘴，仅本体震动传声）】：{}", obj_speakers.join("、")) };
    let hybrid_hint = crate::drama::visual_review::direction(ep_num, bible, styled_assets, !cfg.screenplay_first);
    let model_directive = format!("{model_directive}\n{hybrid_hint}");
    let hybrid_hint = if cfg.screenplay_first {hybrid_hint + acting} else {hybrid_hint + &crate::drama::visual_review::outfit_evidence(chapter_text, chapter_appearance, styled_assets) + acting};
    let voice_token_section = if voice_tokens.is_empty() { "（当前尚无已锁定本地参考声纹，按自然语气/方言提示书写即可）".to_string() } else { voice_tokens.join(", ") };
    let mut bible_brief = json!({"series_title": bible.get("series_title").cloned().unwrap_or_else(|| json!("")), "logline": bible.get("logline").cloned().unwrap_or_else(|| json!("")), "world_rules": bible.get("world_rules").cloned().unwrap_or_else(|| json!([])), "character_agency_anchors": crate::drama::production_guards::extract_bible_agency_anchors(bible)});
    let (mut ep,mut director_plan,plan_load) = if cfg.screenplay_first {
        crate::drama::screenplay::source_scope::scope(&mut bible_brief, chapter_text);
        let scene_ctx = crate::drama::screenplay::source_scope::load_chapter_with_source(proj_dir, ep_num, chapter_text);
        let eff_neighbor = crate::drama::screenplay::source_scope::neighbor_with_same_scene(neighbor_hint, &scene_ctx);
        let stage_data = [bible, styled_assets, voice_cast, chapter_appearance.unwrap_or(&Value::Null)];
        let skeys = crate::drama::screenplay::stage_keys(cfg, chapter_text, acting, &eff_neighbor, music_brief, &directives.writer_directives, &directives.director_skills, &directives.translator_skills, &stage_data, workspace_root, &proj_dir.join("drama"));
        let context = crate::drama::screenplay::source_scope::build_isolated_episode_context_with_scene(ep_num, title, visual_anchor, &hybrid_hint, &appearance_hint, neighbor_hint, &crate::drama::visual_review::writer_tokens(&asset_tokens), lock_rule, &bible_brief, chapter_text, &scene_ctx);
        let reuse_plan = if resume.is_some() { crate::drama::screenplay::StageReuse::None } else { crate::drama::screenplay::resolve_stage_reuse(prev_ep, &skeys, cfg)? };
        let voice_ctx = format!("{accent_guide}{obj_hint}\n可用音色 {voice_token_section}。");
        let (mut episode, plan) = match reuse_plan {
            crate::drama::screenplay::StageReuse::DirectionLocked(reused_ep, reused_bp) => (reused_ep, reused_bp),
            crate::drama::screenplay::StageReuse::ScreenplayLocked { doc, script_text } => {
                let (mut e, p) = crate::drama::screenplay::compile(client,repairs,ep_num,chapter_text,&context,&voice_ctx,music_brief,&asset_tokens,chapter_appearance,directives,cfg,model_spec.min_sec,max_clip_sec,model_spec,styled_assets,voice_cast,&proj_dir.join("drama"),input_key,None,Some((doc, script_text))).await?;
                e["stage_reuse_mode"] = json!("screenplay_locked");
                (e, p)
            }
            crate::drama::screenplay::StageReuse::None => crate::drama::screenplay::compile(client,repairs,ep_num,chapter_text,&context,&voice_ctx,music_brief,&asset_tokens,chapter_appearance,directives,cfg,model_spec.min_sec,max_clip_sec,model_spec,styled_assets,voice_cast,&proj_dir.join("drama"),input_key,resume,None).await?,
        };
        episode["title"]=json!(title); episode["skill_injection_manifest"] = directives.manifests.clone(); episode["stage_cache_keys"] = skeys;
        let load=assess_plan_structural_load(&plan,model_spec.max_images);
        (episode,plan,load)
    } else {
        let profile_directives = format!("{}\n{}", directives.legacy_directives, cfg.writer_timing());
        let silent = cfg.adaptation_goal == Some(crate::novel::adaptation_goal::AdaptationGoal::Silent);
        let mode_rule = if silent { "【无对白短片】dialogue_lines 必须为空数组，保留环境声。" } else { mode_rule };
        let dialogue_example = if silent { "[]" } else { r#"[{"speaker": str, "voice_source_type": "named_character|named_offscreen|named_announcer|anonymous_pa|anonymous_radio|crowd_ambience|device_prompt", "vocal_bracket": str, "line": str}]"# };
        let cause_rule = if directives.planner.is_empty() { "保留原文关键因果与画外动机，逐块填写素材引用和对白" } else { "按改编目标保留关键依据、操作依赖与变化，按需填写引用和对白，无人物时不强加动机或对话" };
        let music_rule = "按实际内容分段，可只用现场声";
        let length_rule = "按素材自然收束，不扩写凑字数";
        let sys = format!(
            "你是顶级 AI 短剧/漫剧总编剧与分镜架构师。现在是【第 2A 阶段：按第 1 阶段全剧本动态时长蓝图输出完整影视剧本、BGM 建议单与扁平动态镜头骨架】（暂不写长英文/中文提示词，由 Pass-2B 分批精编防截断）：\n\
{profile_directives}\n\
【硬性规则】：\n\
1. 台词建议单句约 {max_chars} 字内，按语义和语速安排，不截断完整原声；{lock_rule}；{mode_rule}\n\
2. 角色若带方言或外语，台词用词严格锁定对应方言/语种；未指定身份且无需固定音色的一次性无线电通报用 anonymous_radio，具名或持续出场者用 named_offscreen 并按角色表绑定，禁止以画外或无口型规避；\n\
3. 按导演蓝图顺序覆盖全部任务。按接力子镜入场需求设计上镜末机位，保留物件支撑与事件内动作链。每块必填原蓝图号 `source_blueprint_index`，`block_index` 与接力父镜 `relay_from_block_index` 用拆分后的任务序号。按自然动作分配 `target_duration_sec`，`generation_duration_sec` 在 `{}~{max_clip_sec}s`，不凑满时长。短动作按裁剪策略留余量，keep_tail 延持起姿，keep_head 延持尾姿。剧本和 beat_summary {cause_rule}。\n\
未拆分（同一原蓝图号仅一块）：沿用蓝图时长，省略 entry_state、exit_state、physical_events、motion_designs、spatial_interactions、must_keep_beats、gear_states、source_beat_indices、source_gear_indices、source_motion_indices、source_spatial_indices，程序按原蓝图号补全事实。\n\
确需减载（含 split_recommended=true）可沿 safe_split_boundaries 或自然动作结束点拆成连续任务，严禁切断 avoid_during_action，多形态切换放在任务边界。仅拆分子块在下方通用骨架上追加以下字段，每个子块都要填：\n\
- entry_state、exit_state 各为对象，至少含 characters、completed_events、environment_damage、weapons_props、world_physics 中一个字符串数组。交界状态衔接，保留已发生的不可逆变化。\n\
- 子块按本任务局部秒数填写 camera_cut_points，确认无切镜写 []，未定则省略，不照搬父镜切点。每个子块必填 source_beat_indices、source_gear_indices、source_motion_indices、source_spatial_indices，分别引用原蓝图 must_keep_beats、gear_states、motion_designs、spatial_interactions 内从 1 开始的序号，无则 []。关键拍恰好一次，装备按出现范围分配。高风险蓝图若前后各有独立结果，优先在两者之间按自然时长拆任务，使用局部 action_feasibility，不必继承整块风险。动作与空间关系按实际发生子块分配，全组覆盖每个原序号，切勿复制到无关子块。physical_events 以子块起点为零计秒，无则 []，受保护事件保留 event_id 且完整归属一块。程序按索引还原动作及空间条目，勿照抄。仅当确有局部变化时输出该子块对应字段的完整新数组，按需填 gear_states 与 offscreen_entity_ids。\n\
4. `bgm_cue_sheet` {music_rule}（**必须同时填准确 `block_id` 如 `S01-S04` 与稳定镜头 ID 数组 `block_keys` 如 `[\"shot-ep01-01\",\"shot-ep01-02\"]`**，后期插删镜头时按稳定 ID 自动重映射）；`episode_script` {length_rule}。\n\
仅输出单行紧凑 JSON 对象，无缩进、无代码围栏，剧本内换行用 JSON 转义。通用骨架（拆分子块须按第 3 条追加字段）：\n\
{{\
  \"title\": str, \"episode_outline\": str, \"episode_script\": str, \"present_asset_ids\": [\"char-001\"],\
  \"bgm_cue_sheet\": {{\"recommended_mood\": str, \"ducking_db\": -16, \"cues\": [{{\"time_range\": \"00:00-00:32\", \"block_id\": \"S01-S04\", \"block_keys\": [\"shot-ep01-01\"], \"track_title\": str, \"anchor_quote\": str, \"action\": str, \"note\": str}}]}},\
  \"video_15s_blocks\": [{{\"block_index\": 1, \"source_blueprint_index\": 1, \"target_duration_sec\": 7.0, \"generation_duration_sec\": 7, \"continuity_mode\": \"independent\", \"relay_from_block_index\": null, \"aspect_ratio\": \"{}\", \"shot_size\": str, \"lens_mm\": \"35mm\", \"camera\": str, \"lighting\": str, \"transition\": str, \"beat_summary\": str, \"referenced_assets\": [\"@drama{{...}}\"], \"dialogue_lines\": {dialogue_example}, \"silence_lock\": {}}}]}}",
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
            .map(|a| a.iter().filter_map(crate::drama::staging::planning_note).collect::<Vec<_>>())
            .filter(|v| !v.is_empty())
            .and_then(|v| serde_json::to_string(&v).ok())
            .map(|s| format!("\n\n【蓝图复核。先修支撑与接力构图、错开次要表演；风险提示不等于拆镜。split_recommended 为真时须减载或沿安全边界拆分】：\n{s}")).unwrap_or_default();
        let plan_section = serde_json::to_string(&director_plan).ok().map(|s| format!("\n\n【第 1 阶段已定稿动态时长导演蓝图（必须 100% 严格落实）】:\n{s}")).unwrap_or_default();
        let user = format!(
            "【本项目视觉画风锚点】：{visual_anchor}{hybrid_hint}\n\n【角色语种/方言声线硬锁表】：\n{accent_guide}{obj_hint}{appearance_hint}{neighbor_hint}{music_brief}{split_hint}{plan_section}\n\n【可用 `@drama` 视觉资产胶囊】：\n{}\n\n【可用 `@drama` 角色音色胶囊（有说话人时可挂入，单段 ≤ {}）】：\n{voice_token_section}\n\n【故事核心设定摘要】：\n{}\n\n【第 {ep_num} 章原文《{title}》】：\n{chapter_text}",
            asset_tokens.join(", "), model_spec.max_audios, serde_json::to_string(&bible_brief).unwrap_or_default()
        );
        let ep = client.call_json("reasoning", &format!("drama_ep{ep_num:02}"), &sys, &user, Some(16_384)).await?;
        let mut ep = ep;
        if !directives.planner.is_empty() { ep["skill_injection_manifest"]=directives.manifests.clone(); }
        (ep,director_plan,plan_load)
    };
    cfg.check_silence(&ep)?;
    ep["episode_num"] = json!(ep_num); ep["director_plan_status"] = json!("completed"); ep["director_plan_load_check"] = plan_load.clone();
    crate::drama::asset_gear_policy::bind_assets(&mut director_plan, styled_assets);
    crate::drama::asset_gear_policy::bind_assets(&mut ep, styled_assets);
    lint_and_enrich_episode_blocks(&mut ep, Some(&director_plan));
    cfg.bind_timing(&mut ep,max_clip_sec)?;
    assign_dynamic_clip_timings(&mut ep, ep_num, model_spec.min_sec, max_clip_sec);
    crate::drama::screenplay::rehearse_length::check(&ep).map_err(AppError::invalid)?;
    if cfg.screenplay_first && cfg.action_timing {
        crate::drama::screenplay::action_timing::review(client, ep_num, &mut ep).await;
    }
    let mut compile_errors: Vec<String> = Vec::new();
    if let Some(goal) = cfg.adaptation_goal { ep["adaptation_goal"] = json!(goal); }
    let shots_partial = match compile_episode_shots_in_batches(client, repairs, chapter_text, ep_num, &mut ep, Some(&director_plan), styled_assets, voice_cast, &obj_speakers, &asset_tokens, &voice_tokens, &model_directive, &directives.translator_skills, model_spec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, prompt_mode).await {
        Ok(rep) if !rep.failed_batches.is_empty() || rep.completed_blocks < rep.expected_blocks => {
            compile_errors.extend(rep.failed_batches);
            if rep.completed_blocks < rep.expected_blocks { compile_errors.push(format!("仅完成 {}/{} 镜", rep.completed_blocks, rep.expected_blocks)); }
            compile_errors.push("提示词批次不完整，已跳过整集终审".into()); true
        }
        Err(e) => { compile_errors.push(format!("Pass-2B 异常，已跳过整集终审: {}", e.message)); true }
        Ok(_) => false,
    };
    let pre_audit_load = analyze_episode_prompt_load(&mut ep, model_spec);
    let audit_pending = shots_partial || match audit_and_polish_episode(client, repairs, &proj_dir.join("drama"), ep_num, &mut ep, chapter_text, bible, chapter_appearance, Some(&director_plan), styled_assets, voice_cast, &obj_speakers, model_spec, &cfg.aspect_ratio, cfg.no_sub_no_bgm_lock, Some(&pre_audit_load), &directives.review).await {
        Ok(_) => false,
        Err(e) => { compile_errors.push(format!("Pass-3 未完成: {}", e.message)); true }
    };
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for blk in blks.iter_mut() {
            if let Some(obj) = blk.as_object_mut() { obj.remove("action_timing_notes"); }
            postprocess_block_and_subshots(blk, voice_cast, model_spec, &obj_speakers);
        }
    }
    crate::drama::asset_gear_policy::bind_assets(&mut ep, styled_assets);
    lint_and_enrich_episode_blocks(&mut ep, Some(&director_plan));
    crate::drama::screenplay::review::check_clocks(&mut ep,chapter_text);
    cfg.check_silence(&ep)?;
    crate::drama::shot_review::publish(&mut ep, chapter_text);
    let sv = sync_and_verify_episode_refs(&mut ep, proj_dir, styled_assets, voice_cast, model_spec);
    let length_error = crate::drama::screenplay::rehearse_length::check(&ep).err();
    let audit_pending = audit_pending || length_error.is_some() || ep["director_checks"]["passed"] == false;
    compile_errors.extend(length_error);
    compile_errors.extend(ep["director_checks"]["issues"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
    if audit_pending && !shots_partial && compile_errors.len() == 1 {
        repairs.locate(&mut ep);
    }
    if repairs.replaying() && (audit_pending || shots_partial || ep["quality_gate_status"] != "passed") {
        return Err(AppError::llm(format!("修订仍存在冲突或待复核项 {}",compile_errors.join("；"))));
    }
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
    ep["aspect_ratio"] = json!(cfg.aspect_ratio); ep["dialogue_mode"] = json!(cfg.dialogue_mode);
    ep["target_video_model"] = json!(model_spec.id); ep["available_prompt_dialects"] = json!([model_spec.id]);
    ep["episode_script"] = json!(script); ep["script_fingerprint"] = json!(aicanvas_episode_script_fingerprint(&script));
    ep["script_sha256"] = json!(sha256_hex(&script)); ep["story_event_evidence"] = json!({"start": ev_s, "end": ev_e, "quote": ev_q});
    crate::drama::screenplay::runtime::publish_from(&mut ep,prev_ep,chapter_text);
    Ok(ep)
}

