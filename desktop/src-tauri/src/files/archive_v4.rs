//! AI-Canvas 原生新结构（`formatVersion: 4` · `Project / Episode / Canvas`）封装器。
//!
//! 生成 `manifest.json`、`project.json`、`episodes.json`、`canvases.json`、`contents.json`、`exchange.json`，
//! 自动清理悬空 `@drama{...}` / `@{...}` 引用与本机时间戳字段，确保一键直接作为新结构项目导入。

use super::archive_media::{MediaSource, Payload};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{hash_map::Entry, HashMap, HashSet};

use crate::drama::shotlist_compiler::sha256_hex;
use crate::files::archive_assets::BuiltDramaAssets;
use crate::files::archive_audiobook::{build_illustrated_audiobook_canvas, AudiobookExportChapter};
use crate::files::archive_nodes::{build_episode_canvas, AiCanvasExportOptions};
use crate::files::archive_ref_images::{
    hydrate_setup_nodes_with_images, media_kind_for_path, rewrite_ref_images_for_v4,
};
use crate::files::archive_setup_canvas::{
    build_full_asset_setup_canvas, collect_valid_voice_clips, sanitize_for_v4,
};
use crate::files::archive_shotlist::collect_episode_explicit_asset_ids;
use crate::files::archive_v4_canonical::{build_exchange_bundle_v2, V4FileEntry};
use crate::files::story_graph::{build_episode_roster_and_creative, build_valid_story_graph};
use crate::response::{AppError, AppResult};

#[path = "archive_v4_history.rs"]
pub(super) mod history;
#[path = "archive_v4_projection.rs"]
mod projection;
#[path = "archive_v4_roster.rs"]
mod roster;
pub(super) use projection::V4ExportContext;

/// 单个待写入 `tar.gz` 的顶层 JSON 条目与预计算摘要。
pub struct V4ArchiveEntry {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// 组装完成的 v4 归档写入计划（内存文本和外部媒体）。
pub struct BuiltV4Package {
    pub json_entries: Vec<V4ArchiveEntry>,
    pub asset_files: Vec<(String, Payload)>,
    pub episode_count: usize,
    pub exchange: Value,
}

/// 构建完整通过 `readProjectArchiveV4` 校验的 `formatVersion: 4` 新结构归档包数据。
#[allow(clippy::too_many_arguments)]
pub(super) fn build_v4_project_package(
    clean_slug: &str,
    series_title: &str,
    original_work: &str,
    styled: &Value,
    drama_pack: &Value,
    music_pack: Option<&Value>,
    generated_music_files: &[(String, String, MediaSource)],
    audiobook_chapters: &[AudiobookExportChapter],
    built_assets: &BuiltDramaAssets,
    post: Option<&super::post::Prepared>,
    opts: &AiCanvasExportOptions,
    ts: u64,
    context: &V4ExportContext<'_>,
) -> AppResult<BuiltV4Package> {
    let series_id = context.project_id;
    let package_id = format!("pkg-{clean_slug}-{ts}");
    let drama_re = Regex::new(r"@drama\{([^:{}]+):([^}]*)\}").unwrap();

    let empty_voices = HashMap::new();
    let mut clean_lib = sanitize_for_v4(&built_assets.drama_library, &HashSet::new(), &empty_voices, &drama_re);
    let by_id: HashMap<_, _> = built_assets.media_blobs.iter().rev().map(|m| (m.media_id.as_str(), m)).collect();
    // `drama_library.characters[*].voiceClips` 在 v4 快照内通过 `relativePath` 关联文件
    if let Some(chars) = clean_lib.get_mut("characters").and_then(Value::as_array_mut) {
        for ch in chars {
            for clip in ch["voiceClips"].as_array_mut().into_iter().flatten() {
                let media = clip["audioUrl"].as_str().and_then(|url| url.strip_prefix("aicasset-media:"))
                    .and_then(|id| by_id.get(id)).ok_or_else(|| AppError::archive("角色音频缺少归档引用"))?;
                if let Some(fields) = clip.as_object_mut() { fields.remove("audioUrl"); }
                clip["relativePath"] = json!(media.rel_media_path);
            }
        }
    }
    rewrite_ref_images_for_v4(&mut clean_lib, &by_id);
    context.stabilize_asset_times(&mut clean_lib);
    let valid_assets = roster::collect_valid_asset_ids(&clean_lib);
    let valid_voices = collect_valid_voice_clips(&clean_lib);

    let mut asset_files: Vec<(String, Payload)> = Vec::new();
    let mut v4_files: Vec<V4FileEntry> = Vec::new();
    let mut media_by_id: HashMap<String, Value> = HashMap::new();

    let previous_file_ids = context.previous_file_ids();
    let mut register_file = |rel_path: &str, bytes: Payload, ext: &str, kind: &str| {
        let sha = bytes.sha256();
        let media_id = format!("{sha}_{ext}");
        if let Entry::Vacant(media) = media_by_id.entry(media_id.clone()) {
            media.insert(json!({"id": media_id, "kind": kind, "extension": ext, "bytes": bytes.len(), "sha256": sha}));
            asset_files.push((format!("assets/{rel_path}"), bytes));
        }
        v4_files.push(V4FileEntry {
            id: previous_file_ids.get(rel_path).map(|id| (*id).to_owned())
                .unwrap_or_else(|| format!("file-{}", sha256_hex(rel_path))),
            root_ref: "shared".into(),
            relative_path: rel_path.to_string(),
            media_id,
        });
    };

    register_file("manuscripts/原文.txt", Payload::Text(original_work.as_bytes().to_vec()), "txt", "file");
    for m in &built_assets.media_blobs {
        let ext = m.rel_media_path.rsplit('.').next().unwrap_or("mp3").to_lowercase();
        register_file(&m.rel_media_path, Payload::Media(m.source.clone()), &ext, media_kind_for_path(&m.rel_media_path));
    }

    let mut music_rel_files: Vec<(String, String)> = Vec::new();
    for (fname, rel_path, bytes) in generated_music_files {
        let ext = fname.rsplit('.').next().unwrap_or("mp3").to_ascii_lowercase();
        register_file(rel_path, Payload::Media(bytes.clone()), &ext, "audio");
        music_rel_files.push((fname.clone(), rel_path.clone()));
    }

    let mut editor = None;
    for (_, path, source) in post.into_iter().flat_map(|p| &p.media) {
        register_file(path, Payload::Media(source.clone()), path.rsplit('.').next().unwrap_or("wav"), "audio");
    }
    let raw_eps = drama_pack.get("episodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut v4_episodes = Vec::new();
    let mut v4_canvases = Vec::new();
    let mut v4_ep_contents = Vec::new();
    let mut sg_ep_tuples = Vec::new();
    let mut combined_scripts = Vec::new();

    // 0. 独立置顶「00 · 全剧资产定妆与音色总览」画布（含全量人物/换装 + 场景四视图/反打/变化 + 道具/变化 + 音色 + 成品 BGM）
    let (mut setup_nodes, setup_edges, setup_text) = build_full_asset_setup_canvas(styled, &clean_lib, &music_rel_files);
    hydrate_setup_nodes_with_images(&mut setup_nodes, &clean_lib);
    context.stabilize_setup_canvas_layout(&mut setup_nodes);
    if !setup_nodes.is_empty() {
        let setup_ep_id = "ep-setup-000".to_string();
        let setup_canvas_id = "canvas-setup-000".to_string();
        let setup_fname = "SETUP_ASSETS.txt";
        let rel_setup = format!("manuscripts/{setup_fname}");
        register_file(&rel_setup, Payload::Text(format!("{setup_text}\n").into_bytes()), "txt", "file");
        let (mut setup_roster, setup_creative) = build_episode_roster_and_creative(
            1, "全剧资产定妆与音色总览", "人物/换装 · 场景四视图/反打/变化 · 道具/变化 · 角色音色总览", &setup_text, 60, &clean_lib, context.content_time, None,
        );
        context.stabilize_episode_asset_roster(&setup_ep_id, &mut setup_roster);
        v4_episodes.push(json!({
            "id": setup_ep_id, "projectId": series_id, "canvasId": setup_canvas_id,
            "name": "00 · 全剧资产定妆与音色总览", "orderRank": 0,
            "settingsPolicy": { "mode": "inherit", "overrides": {} }
        }));
        v4_canvases.push(json!({
            "id": setup_canvas_id, "projectId": series_id, "episodeId": setup_ep_id,
            "storageRootRef": "shared", "revisionScope": "project",
            "nodes": sanitize_for_v4(&Value::Array(setup_nodes), &valid_assets, &valid_voices, &drama_re),
            "edges": sanitize_for_v4(&Value::Array(setup_edges), &valid_assets, &valid_voices, &drama_re),
            "groups": []
        }));
        v4_ep_contents.push(json!({
            "episodeId": setup_ep_id,
            "data": {
                "storageRootRef": "shared",
                "outline": "全剧人物定妆/换装、场景四视图/状态变化（独立180°反打按需可选）、道具/状态变化与角色音色参考总览",
                "script": sanitize_for_v4(&json!(setup_text), &valid_assets, &valid_voices, &drama_re),
                "scriptFile": { "fileName": setup_fname, "relativePath": rel_setup, "digest": sha256_hex(&format!("{setup_text}\n")), "sourceName": setup_fname },
                "creative": sanitize_for_v4(&setup_creative, &valid_assets, &valid_voices, &drama_re),
                "assetRoster": sanitize_for_v4(&setup_roster, &valid_assets, &valid_voices, &drama_re)
            }
        }));
    }

    for (idx, ep) in raw_eps.iter().enumerate() {
        let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or((idx + 1) as u64) as u32;
        let ep_id = format!("ep-{ep_num:03}");
        let canvas_id = format!("canvas-ep-{ep_num:03}");
        let ep_title = ep.get("title").and_then(Value::as_str).unwrap_or("分集").to_string();
        let ep_outline = ep.get("episode_outline").and_then(Value::as_str).unwrap_or("").to_string();
        let raw_script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").trim();
        let script = sanitize_for_v4(&json!(raw_script), &valid_assets, &valid_voices, &drama_re)
            .as_str()
            .unwrap_or(raw_script)
            .to_string();
        let target_dur = ep.get("target_duration_sec").and_then(Value::as_u64).unwrap_or(120);

        let ep_fname = format!("EP{ep_num:03}.txt");
        let rel_script = format!("manuscripts/{ep_fname}");
        let file_bytes = format!("{script}\n").into_bytes();
        let ep_digest = sha256_hex(&format!("{script}\n"));
        register_file(&rel_script, Payload::Text(file_bytes), "txt", "file");
        combined_scripts.push(script.clone());

        let ep_explicit_ids = collect_episode_explicit_asset_ids(ep, &drama_re);
        let (mut raw_roster, creative) = build_episode_roster_and_creative(
            ep_num, &ep_title, &ep_outline, &script, target_dur, &clean_lib, context.content_time, Some(&ep_explicit_ids),
        );
        context.stabilize_episode_asset_roster(&ep_id, &mut raw_roster);
        let roster = sanitize_for_v4(&raw_roster, &valid_assets, &valid_voices, &drama_re);
        let (mut ep_nodes, ep_edges, ep_groups) = build_episode_canvas(ep, &ep_id, music_pack, &clean_lib, styled, ep_num, opts);
        if let Some(record) = post.and_then(|p| p.attach(ep_num, &mut ep_nodes)) {
            if editor.replace(record).is_some() { return Err(AppError::invalid("后期分集编号重复")); }
        }
        if ep_id == "ep-001" {
            let mut legacy_nodes = context.preserved_legacy_ep1_nodes();
            if !legacy_nodes.is_empty() {
                legacy_nodes.extend(ep_nodes);
                ep_nodes = legacy_nodes;
            }
        }
        let clean_nodes = sanitize_for_v4(&Value::Array(ep_nodes), &valid_assets, &valid_voices, &drama_re);
        let clean_edges = sanitize_for_v4(&Value::Array(ep_edges), &valid_assets, &valid_voices, &drama_re);
        let clean_groups = sanitize_for_v4(&Value::Array(ep_groups), &valid_assets, &valid_voices, &drama_re);

        let order_rank = v4_episodes.len();
        v4_episodes.push(json!({
            "id": ep_id,
            "projectId": series_id,
            "canvasId": canvas_id,
            "name": format!("第{ep_num}集 {ep_title}"),
            "orderRank": order_rank,
            "displayNo": ep_num,
            "settingsPolicy": { "mode": "inherit", "overrides": {} }
        }));
        v4_canvases.push(json!({
            "id": canvas_id,
            "projectId": series_id,
            "episodeId": ep_id,
            "storageRootRef": "shared",
            "revisionScope": "project",
            "nodes": clean_nodes,
            "edges": clean_edges,
            "groups": clean_groups
        }));
        v4_ep_contents.push(json!({
            "episodeId": ep_id,
            "data": {
                "storageRootRef": "shared",
                "outline": sanitize_for_v4(&json!(ep_outline), &valid_assets, &valid_voices, &drama_re),
                "script": sanitize_for_v4(&json!(script), &valid_assets, &valid_voices, &drama_re),
                "scriptFile": {
                    "fileName": ep_fname,
                    "relativePath": rel_script,
                    "digest": ep_digest,
                    "sourceName": ep_fname
                },
                "creative": sanitize_for_v4(&creative, &valid_assets, &valid_voices, &drama_re),
                "assetRoster": roster
            }
        }));
        sg_ep_tuples.push((ep_id, ep_num, ep_title, ep_outline, script));
    }

    // 方案 A：附带「带图有声读物」画布（共享完全一致的角色、场景与声纹资产，并内嵌成品 MP3）
    for (ab_idx, ab) in audiobook_chapters.iter().enumerate() {
        if let (Some(rel), Some(bytes)) = (ab.audio_rel_path.as_deref(), ab.audio_source.as_ref()) {
            register_file(rel, Payload::Media(bytes.clone()), "mp3", "audio");
        }
        let ep_id = format!("ep-ab-{:03}", ab.chapter_num);
        let canvas_id = format!("canvas-ep-ab-{:03}", ab.chapter_num);
        let order_rank = v4_episodes.len();
        let display_no = (raw_eps.len() + ab_idx + 1) as u32;
        let (ab_nodes, ab_edges, ab_text) = build_illustrated_audiobook_canvas(ab, &clean_lib, &ep_id, opts);
        let ab_fname = format!("AB_CH{:03}.txt", ab.chapter_num);
        let rel_script = format!("manuscripts/{ab_fname}");
        register_file(&rel_script, Payload::Text(format!("{ab_text}\n").into_bytes()), "txt", "file");
        let (mut raw_roster, creative) = build_episode_roster_and_creative(
            display_no, &ab.title, "带图有声读物章节（与短剧共享角色/场景/音色）", &ab_text, 180, &clean_lib, context.content_time, None,
        );
        context.stabilize_episode_asset_roster(&ep_id, &mut raw_roster);
        v4_episodes.push(json!({
            "id": ep_id, "projectId": series_id, "canvasId": canvas_id,
            "name": format!("带图有声·第{}章 {}", ab.chapter_num, ab.title),
            "orderRank": order_rank, "displayNo": display_no,
            "settingsPolicy": { "mode": "inherit", "overrides": {} }
        }));
        v4_canvases.push(json!({
            "id": canvas_id, "projectId": series_id, "episodeId": ep_id,
            "storageRootRef": "shared", "revisionScope": "project",
            "nodes": sanitize_for_v4(&Value::Array(ab_nodes), &valid_assets, &valid_voices, &drama_re),
            "edges": sanitize_for_v4(&Value::Array(ab_edges), &valid_assets, &valid_voices, &drama_re),
            "groups": []
        }));
        v4_ep_contents.push(json!({
            "episodeId": ep_id,
            "data": {
                "storageRootRef": "shared",
                "outline": "带图有声读物（与短剧共享角色造型、场景锚点与音色参考）",
                "script": sanitize_for_v4(&json!(ab_text), &valid_assets, &valid_voices, &drama_re),
                "scriptFile": { "fileName": ab_fname, "relativePath": rel_script, "digest": sha256_hex(&format!("{ab_text}\n")), "sourceName": ab_fname },
                "creative": sanitize_for_v4(&creative, &valid_assets, &valid_voices, &drama_re),
                "assetRoster": sanitize_for_v4(&raw_roster, &valid_assets, &valid_voices, &drama_re)
            }
        }));
    }

    let story_graph = build_valid_story_graph(series_id, &clean_lib, &sg_ep_tuples);
    let visual_style = styled.get("visual_style_anchor").and_then(Value::as_str).unwrap_or("高质感电影光影");

    let v4_project = json!({
        "id": series_id, "name": series_title, "kind": "series",
        "storageRoots": [{ "id": "shared", "role": "shared" }],
        "defaultSettings": {
            "visualStyle": { "styleId": "custom", "styleName": "NovelWriter 锁定剧集母风格", "prompt": visual_style, "locked": true },
            "modelAutoRouting": true,
            "generation": {
                "imageAspectRatio": "4:5", "imageSize": "2K",
                "videoAspectRatio": opts.video_aspect_ratio, "videoResolution": "1080p", "videoDuration": 15
            }
        }
    });
    let v4_contents = json!({
        "project": {
            "projectId": series_id,
            "data": {
                "originalWork": { "fileName": "原文.txt", "relativePath": "manuscripts/原文.txt", "addedAt": context.content_time },
                "script": sanitize_for_v4(&json!(combined_scripts.join("\n\n====================\n\n")), &valid_assets, &valid_voices, &drama_re),
                "storyGraph": story_graph, "dramaAssets": clean_lib
            }
        },
        "episodes": v4_ep_contents
    });

    let media_vec: Vec<Value> = media_by_id.into_values().collect();
    let mut exchange = history::extend(build_exchange_bundle_v2(
        &package_id, context.lineage_id, &v4_project, &v4_episodes, &v4_canvases, &v4_contents, media_vec, &v4_files,
    ), context.previous_exchange)?;
    let package_id = format!("pkg-{}-{ts}", exchange["head"]["revisionId"].as_str().expect("已校验的修订编号"));
    exchange["packageId"] = json!(package_id);

    let (episodes_val, canvases_val) = (json!(v4_episodes), json!(v4_canvases));
    let raw_pairs = [
        ("project.json", &v4_project), ("episodes.json", &episodes_val), ("canvases.json", &canvases_val),
        ("contents.json", &v4_contents), ("exchange.json", &exchange),
    ];
    let (mut body_entries, mut manifest_entries) = (Vec::new(), Vec::new());
    for (p, val) in raw_pairs.into_iter().chain(editor.as_ref().map(|v| ("video-editor.json",v))) {
        let bytes = serde_json::to_vec(val).map_err(|err| AppError::archive(err.to_string()))?;
        manifest_entries.push(json!({ "path": p, "bytes": bytes.len(), "sha256": format!("{:x}", Sha256::digest(&bytes)) }));
        body_entries.push(V4ArchiveEntry { path: p.to_string(), bytes });
    }
    let manifest = json!({
        "formatVersion": 4, "packageId": package_id, "exportedAt": ts, "appVersion": "0.12.0",
        "projectId": series_id, "projectName": series_title, "projectKind": "series",
        "episodeCount": v4_episodes.len(), "canvasCount": v4_canvases.len(), "entries": manifest_entries
    });
    let mut json_entries = vec![V4ArchiveEntry { path: "manifest.json".into(), bytes: serde_json::to_vec(&manifest).map_err(|err| AppError::archive(err.to_string()))? }];
    json_entries.extend(body_entries);
    Ok(BuiltV4Package { json_entries, asset_files, episode_count: v4_episodes.len(), exchange })
}
