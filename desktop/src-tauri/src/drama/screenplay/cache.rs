//! 分开处理文本编译复用和已审计划的有效性，不删除任何历史成片。
use super::*;
/// 分开保存故事与各任务的审核指纹。变动后仅失效相关任务及真实接力子链。
pub(super) fn review_keys(ep: &Value) -> Value {
    let hash = |mut value: Value| {
        normalize_numbers(&mut value);
        sha256_hex(&value.to_string())
    };
    let blocks: Vec<_> = ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .cloned()
        .map(hash)
        .collect();
    let mut story = json!([
        ep["screenplay"],
        ep["episode_script"],
        ep["lighting_color_bible"]
    ]);
    if ep.get("screenplay_review").is_some() || ep.get("clock_review").is_some() {
        story
            .as_array_mut()
            .unwrap()
            .extend([ep["screenplay_review"].clone(), ep["clock_review"].clone()]);
    }
    json!({"story":hash(story),"tasks":blocks})
}

// WebView 保存会把 12.0 写成 12，数值相同不应令审核失效。
fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Object(obj) => obj.values_mut().for_each(normalize_numbers),
        Value::Array(items) => items.iter_mut().for_each(normalize_numbers),
        Value::Number(n) if n.is_f64() => {
            let v = n.as_f64().unwrap();
            if v.fract() == 0. && v.abs() < 9007199254740992. {
                *value = json!(v as i64);
            }
        }
        _ => (),
    }
}

/// 编译输入变更后需用户显式重编。只散列模型路由参数，不保存凭证。
pub(in crate::drama) fn input_key(
    cfg: &ScriptCompileConfig,
    acting: &str,
    text: &[&str],
    data: &[&Value],
    root: &std::path::Path,
    drama_dir: &std::path::Path,
) -> String {
    // Preserve the historical key for untouched novels. Targeted adaptations must
    // include source, rule text, model settings and assets even on the planner-first path.
    if !cfg.screenplay_first && cfg.target_episode_sec==0 && !cfg.adaptation_goal.is_some_and(|g| g != crate::novel::adaptation_goal::AdaptationGoal::Original) {
        return if acting.is_empty() { String::new() } else { sha256_hex(acting) };
    }
    let models: Vec<_> = crate::security::config::resolve_slot_chain(root, "reasoning")
        .unwrap_or_default()
        .iter()
        .map(|m| {
            json!([
                m.provider,
                m.protocol,
                m.model,
                m.temperature,
                m.max_tokens_override,
                m.thinking,
                m.base_url,
                m.extra_body
            ])
        })
        .collect();
    let models = crate::accounts::writing_model().unwrap_or(models);
    let mut config = json!(cfg);
    config.as_object_mut().unwrap().remove("chapterNums");
    config.as_object_mut().unwrap().remove("forceFullRecompile");
    config.as_object_mut().unwrap().remove("disableAutoRepair");
    // 素材目录可能只补图而不变更资产 JSON。只比较剧本输入依赖的场景锁图可用性。
    let locked: Vec<_> = data
        .iter()
        .filter(|v| v["scene_sheets"].is_array())
        .flat_map(|v| scenes::locked_ids(v, drama_dir))
        .collect();
    let ver = super::target_version(cfg);
    // 只纳入实际给编导的表演提示。无选角时沿用原指纹，艺名变化也不影响既有作品。
    let mut inputs = json!(data);
    if !cfg.screenplay_first { strip_volatile_timestamps(&mut inputs); }
    let mut parts = vec![json!(ver), json!(if ver == VERSION_V2 { "direction-28" } else if cfg.screenplay_first { "direction-25" } else { "direction-24" }), config, json!(models), json!(text), inputs, json!(locked)];
    if cfg.target_episode_sec > 0 { parts.push(json!([cfg.writer_timing(), cfg.director_timing()])); }
    if !acting.is_empty() {
        parts.push(json!(acting));
    }
    sha256_hex(&Value::Array(parts).to_string())
}

fn strip_volatile_timestamps(v: &mut Value) {
    match v {
        Value::Object(obj) => {
            for k in ["updated_at", "generated_at", "synced_at", "last_synced_at"] {
                obj.remove(k);
            }
            for val in obj.values_mut() {
                strip_volatile_timestamps(val);
            }
        }
        Value::Array(arr) => arr.iter_mut().for_each(strip_volatile_timestamps),
        _ => {}
    }
}

/// 分工序缓存指纹（编剧 / 导演 / 方言转写分开计算，纳入完整真实上下文、表演、前情、资产与模型路由依赖；剥离纯刷新时间戳）。
#[allow(clippy::too_many_arguments)]
pub(in crate::drama) fn stage_keys(
    cfg: &ScriptCompileConfig,
    chapter_text: &str,
    acting: &str,
    neighbor_hint: &str,
    music_brief: &str,
    writer_directives: &str,
    director_skills: &str,
    translator_skills: &str,
    data: &[&Value],
    root: &std::path::Path,
    drama_dir: &std::path::Path,
) -> Value {
    let ver = super::target_version(cfg);
    let models: Vec<_> = crate::security::config::resolve_slot_chain(root, "reasoning")
        .unwrap_or_default()
        .iter()
        .map(|m| json!([m.provider, m.protocol, m.model, m.temperature, m.max_tokens_override, m.thinking, m.base_url, m.extra_body]))
        .collect();
    let models = crate::accounts::writing_model().unwrap_or(models);
    let locked_scenes: Vec<_> = data
        .iter()
        .filter(|v| v["scene_sheets"].is_array())
        .flat_map(|v| scenes::locked_ids(v, drama_dir))
        .collect();
    let clean_data: Vec<Value> = data
        .iter()
        .map(|v| {
            let mut c = (*v).clone();
            strip_volatile_timestamps(&mut c);
            c
        })
        .collect();
    let screenplay_key = sha256_hex(
        &json!([
            ver, if ver == VERSION_V2 { "pacing-4" } else { "pacing-3" }, chapter_text, acting, neighbor_hint, writer_directives, &clean_data, &models,
            cfg.max_line_chars, cfg.writer_timing(), cfg.no_sub_no_bgm_lock
        ])
        .to_string(),
    );
    let direction_key = sha256_hex(
        &json!([
            &screenplay_key, if cfg.target_episode_sec > 0 { cfg.director_timing() } else { "staging-2".into() }, director_skills, music_brief, &locked_scenes,
            cfg.aspect_ratio, cfg.block_duration_sec, cfg.action_timing
        ])
        .to_string(),
    );
    let render_prompt_key = sha256_hex(
        &json!([
            &direction_key, if ver == VERSION_V2 { "sequence-4" } else { "r42-cut5" }, translator_skills, cfg.target_video_model, cfg.dialogue_mode, cfg.silence_lock
        ])
        .to_string(),
    );
    json!({
        "protocol_version": ver,
        "screenplay_key": screenplay_key,
        "direction_key": direction_key,
        "render_prompt_key": render_prompt_key,
    })
}

/// 记录审核时的输入及实际决定，独立于视频缓存。
pub(in crate::drama) fn stamp(ep: &mut Value, key: String) {
    if super::is_supported_version(&ep["director_version"]) {
        ep["director_input_key"] = json!(key);
        ep["director_review_key"] = review_keys(ep);
    } else if ep.get("director_version").is_none() && !key.is_empty() {
        ep["performance_input_key"] = json!(key);
    }
}

/// 不自动重编已有人工修改、未知版本或旧版分镜。
pub(in crate::drama) fn reuse<'a>(
    eps: &'a [Value],
    num: u32,
    key: &str,
    enabled: bool,
) -> AppResult<Option<&'a Value>> {
    let Some(ep) = eps.iter().find(|e| {
        e["episode_num"] == num
            && e["video_15s_blocks"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
    }) else {
        return Ok(None);
    };
    if let Some(err) = super::unknown_version_error(&ep["director_version"]) {
        return Err(AppError::invalid(format!("EP{num:03} {err}")));
    }
    if (!enabled && ep.get("director_version").is_none()
        && ep["performance_input_key"].as_str().unwrap_or_default() == key)
        || (enabled
            && super::is_supported_version(&ep["director_version"])
            && ep["compile_status"] == "completed"
            && ep["director_review_required"] != true
            && ep["director_input_key"] == key
            && ep["director_review_key"] == review_keys(ep))
    {
        Ok(Some(ep))
    } else {
        Err(AppError::invalid(format!(
            "EP{num:03} 编译版本、输入或分镜已变，请明确单集重编或使用隔离项目。已保留原稿。"
        )))
    }
}

/// 局部批量更新不能清除未选中的历史集。
pub(in crate::drama) fn preserve_unselected(episodes: &mut Vec<Value>, existing: Vec<Value>) {
    for e in existing {
        if !episodes
            .iter()
            .any(|a| a["episode_num"] == e["episode_num"])
        {
            episodes.push(e);
        }
    }
    episodes.sort_by_key(|e| e["episode_num"].as_u64());
}

/// 手工保存不触发模型，也不能沿用已失效的终审结果。
pub(in crate::drama) fn invalidate_edits(ep: &mut Value) {
    if !super::is_supported_version(&ep["director_version"]) {
        return;
    }
    let keys = review_keys(ep);
    let old = &ep["director_review_key"];
    let story_changed = keys["story"] != old["story"]
        || keys["tasks"].as_array().map(Vec::len) != old["tasks"].as_array().map(Vec::len);
    let mut invalid = Vec::new();
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if keys["tasks"][i] != old["tasks"][i]
            || (b["continuity_mode"] == "continue_tail"
                && invalid.contains(&b["relay_from_block_key"]))
        {
            invalid.push(b["row_id"].clone());
        }
    }
    ep["director_review_required"] = json!(story_changed);
    if story_changed || !invalid.is_empty() {
        ep["quality_gate_status"] = json!("needs_review");
        if ep.get("action_timing_review").is_some() {
            ep["action_timing_review"] = json!({"status":"stale"});
        }
    }
    ep["director_review_tasks"] = json!(invalid);
}

/// 只在原审核有效且除派生方言外逐任务未变时更新缓存，不能为改过的主稿补签。
pub(in crate::drama) fn refresh_variants(ep: &mut Value, original: &Value) {
    if !super::is_supported_version(&ep["director_version"])
        || !super::is_supported_version(&original["director_version"])
    {
        return;
    }
    let mut copy = ep.clone();
    let Some(tasks) = copy["video_15s_blocks"].as_array_mut() else { return };
    for (i, task) in tasks.iter_mut().enumerate() {
        let Some(obj) = task.as_object_mut() else { return };
        obj.remove("prompt_variants");
        if let Some(old) = original["video_15s_blocks"][i].get("prompt_variants") {
            obj.insert("prompt_variants".into(), old.clone());
        }
    }
    if original["director_review_key"] == review_keys(original)
        && review_keys(&copy) == original["director_review_key"]
    {
        ep["director_review_key"] = review_keys(ep);
    }
}
