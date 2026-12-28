//! 显式重编与续跑共用单集发布路径。续跑不得退回全量编译。
use super::*;
use crate::drama::screenplay;
/// 改完设定后仅局部重编指定的单集剧本、分镜与本集 BGM 卡点建议单。
pub async fn recompile_single_episode(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    episode_num: u32,
    config: Option<ScriptCompileConfig>,
) -> AppResult<ProjectDetail> {
    recompile_with(app, workspace_root, slug, episode_num, config, None).await
}
/// 从编剧断点继续时不调用场记和编剧，不调用其他集。
pub(crate) async fn recompile_with(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    episode_num: u32,
    config: Option<ScriptCompileConfig>,
    resume: Option<Resume>,
) -> AppResult<ProjectDetail> {
    let cfg = config.unwrap_or_default();
    if resume.is_some() && !cfg.screenplay_first {
        return Err(AppError::invalid("仅剧本先行可从导演阶段继续"));
    }
    crate::drama::screenplay::validate_config(&cfg)?;
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = load_creation_profile(&proj_dir, &bible);
    let directives = build_role_directive_bundle(workspace_root, &proj_dir, &profile, &cfg);
    let directives_fp = format!(
        "{}\n{}\n{}",
        directives.writer_directives, directives.director_skills, directives.translator_skills
    );
    let styled = normalize_styled_assets(
        read_json_opt(&proj_dir.join("drama").join("styled_assets.json")),
        &bible,
        None,
    );
    let acting = crate::drama::casting::directions(&proj_dir, &styled)?;
    let mut voice_cast = normalize_voice_cast(
        read_json_opt(&proj_dir.join("drama").join("voice_casting.json")),
        &bible,
        Some(&styled),
    );
    if hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast) && resume.is_none() {
        let _ = atomic_write_json(
            &proj_dir.join("drama").join("voice_casting.json"),
            &voice_cast,
        );
    }
    let archivist_ledger = read_json_opt(&proj_dir.join("drama").join("archivist_ledger.json"));
    let ch_app = archivist_ledger
        .as_ref()
        .and_then(|l| l.pointer(&format!("/chapter_appearances/{episode_num}")));
    let ch_txt = fs::read_to_string(
        proj_dir
            .join("chapters")
            .join(format!("ch_{episode_num:03}.md")),
    )
    .map_err(|_| AppError::not_found(format!("找不到第 {episode_num} 章原稿")))?;
    let acting = crate::drama::screenplay::with_intent(
        &bible,
        crate::drama::actor_launch::guest::for_episode(&proj_dir, episode_num, &acting, &ch_txt)?,
    );
    let title = collect_chapter_titles(&proj_dir)
        .get(&episode_num)
        .cloned()
        .unwrap_or_else(|| format!("第{episode_num}集"));
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let exists = pack_path
        .try_exists()
        .map_err(|e| AppError::io(e.to_string()))?;
    let mut pack = if exists {
        read_json_opt(&pack_path)
            .filter(|p| p["episodes"].is_array())
            .ok_or_else(|| AppError::invalid("现有分集包损坏，未覆盖"))?
    } else {
        json!({"schema_version":"nw-drama-pack/2.0","episodes":[]})
    };
    let expected = resume
        .as_ref()
        .map(|_| exists.then(|| sha256_hex(&pack.to_string())));
    let existing_eps = pack
        .get("episodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let neighbor_hint =
        crate::drama::episode_context::resolve_parent_context(&proj_dir, episode_num, &[], existing_eps);
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
    let music_brief = build_music_library_brief(music_doc.as_ref());
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(
        app,
        slug,
        "drama_shotlist",
        55,
    );
    emit_progress(
        app,
        slug,
        "drama_shotlist",
        &format!("正在按最新设定重编 EP{episode_num:03}《{title}》..."),
        55,
    );
    let eff_neighbor = crate::drama::screenplay::source_scope::neighbor_with_same_scene(
        &neighbor_hint,
        &crate::drama::screenplay::source_scope::load_chapter_with_source(&proj_dir, episode_num, &ch_txt),
    );
    let key = crate::drama::screenplay::input_key(
        &cfg,
        &acting,
        &[&ch_txt, &directives_fp, &eff_neighbor, &music_brief],
        &[&bible, &styled, &voice_cast, ch_app.unwrap_or(&Value::Null)],
        workspace_root,
        &proj_dir.join("drama"),
    );
    let prev_for_ep = existing_eps
        .iter()
        .find(|e| e["episode_num"].as_u64() == Some(episode_num as u64));
    if cfg.force_full_recompile {
        if let Some(prev) = prev_for_ep {
            screenplay::stage_reuse::backup_episode_before_force(&proj_dir, episode_num, prev)?;
        }
    }
    let mut new_ep = compile_episode_from_chapter(
        &client,
        workspace_root,
        &proj_dir,
        episode_num,
        &title,
        &ch_txt,
        &bible,
        &directives,
        &acting,
        &styled,
        &voice_cast,
        ch_app,
        &neighbor_hint,
        &music_brief,
        &cfg,
        &key,
        resume.as_ref(),
        prev_for_ep,
    )
    .await?;
    if let Some(before) = expected {
        if pack_path
            .try_exists()
            .map_err(|e| AppError::io(e.to_string()))?
            != before.is_some()
            || read_json_opt(&pack_path).map(|v| sha256_hex(&v.to_string())) != before
        {
            return Err(AppError::invalid(
                "续跑期间分集包已变更，保留当前版本，未覆盖",
            ));
        }
    }
    sync_episode_derived_fields(&mut new_ep, &styled, &voice_cast, music_doc.as_ref());
    screenplay::stamp(&mut new_ep, key);
    pack["compile_config"] = json!(screenplay::stage_reuse::persisted_compile_config(&cfg));
    if let Some(eps) = pack.get_mut("episodes").and_then(Value::as_array_mut) {
        if let Some(existing) = eps
            .iter_mut()
            .find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(episode_num as u64))
        {
            *existing = new_ep;
        } else {
            eps.push(new_ep);
            eps.sort_by_key(|e| e.get("episode_num").and_then(Value::as_u64).unwrap_or(0));
        }
    }
    let normalized = normalize_drama_pack(Some(pack)).unwrap_or_else(|| json!({}));
    atomic_write_json(&pack_path, &normalized)?;
    screenplay::pending::clear(&proj_dir.join("drama"), episode_num);
    emit_progress(app, slug, "idle", "单集重编完成！", 100);
    get_project_detail(workspace_root, slug)
}
