//! AI-Canvas 原生新结构（`formatVersion: 4` · `Project / Episode / Canvas`）封装器。
//!
//! 生成 `manifest.json`、`project.json`、`episodes.json`、`canvases.json`、`contents.json`、`exchange.json`，
//! 自动清理悬空 `@drama{...}` / `@{...}` 引用与本机时间戳字段，确保一键直接作为新结构项目导入。

use regex::Regex;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{hash_map::Entry, HashMap, HashSet};

use crate::drama::shotlist_compiler::sha256_hex;
use crate::files::archive_assets::BuiltDramaAssets;
use crate::files::archive_audiobook::{
    build_illustrated_audiobook_canvas, build_variant_setup_nodes, AudiobookExportChapter,
};
use crate::files::archive_nodes::{build_episode_canvas, AiCanvasExportOptions};
use crate::files::archive_v4_canonical::{build_exchange_bundle_v2, V4FileEntry};
use crate::files::story_graph::{build_episode_roster_and_creative, build_valid_story_graph};
use crate::response::{AppError, AppResult};

#[path = "archive_v4_history.rs"]
pub(super) mod history;
#[path = "archive_v4_projection.rs"]
mod projection;
pub(super) use projection::V4ExportContext;

/// 单个待写入 `tar.gz` 的顶层 JSON 条目与预计算摘要。
pub struct V4ArchiveEntry {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// 组装完成的 v4 归档全套内存载荷（JSON 条目 + `assets/` 物理文件）。
pub struct BuiltV4Package {
    pub json_entries: Vec<V4ArchiveEntry>,
    pub asset_files: Vec<(String, Vec<u8>)>,
    pub episode_count: usize,
    pub exchange: Value,
}

fn collect_valid_asset_ids(drama_lib: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    for key in ["characters", "scenes", "props"] {
        if let Some(arr) = drama_lib.get(key).and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    ids.insert(id.to_string());
                }
            }
        }
    }
    ids
}

/// 修复不存在的 `@drama{...}` 资产胶囊并转义游离 `@{`，保留业务实体自身的合法时间戳。
fn sanitize_for_v4(val: &Value, valid_assets: &HashSet<String>, drama_re: &Regex) -> Value {
    match val {
        Value::String(s) => {
            let fixed = drama_re.replace_all(s, |caps: &regex::Captures| {
                let raw_id = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let base_id = raw_id.split('/').next().unwrap_or(raw_id);
                let label = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if valid_assets.contains(base_id) {
                    format!("@drama{{{base_id}:{label}}}")
                } else {
                    label.to_string()
                }
            });
            Value::String(fixed.replace("@{", "＠{"))
        }
        Value::Array(arr) => {
            Value::Array(arr.iter().map(|it| sanitize_for_v4(it, valid_assets, drama_re)).collect())
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), sanitize_for_v4(v, valid_assets, drama_re));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// 在第 1 集画布顶部附加全剧主角 `4:5` 定妆生图快捷区（绑定 `dramaAssetId`）。
fn build_cast_setup_row_for_ep1(styled_assets: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(chars) = styled_assets.get("character_sheets").and_then(Value::as_array) {
        for (idx, item) in chars.iter().take(10).enumerate() {
            let id = item.get("asset_id").and_then(Value::as_str).unwrap_or("char-001");
            let name = item.get("name").and_then(Value::as_str).unwrap_or("角色");
            let prompt = item.get("primary_sheet_prompt").and_then(Value::as_str).unwrap_or("");
            let ratio = item.get("aspect_ratio").and_then(Value::as_str).unwrap_or("4:5");
            out.push(json!({
                "id": format!("node-ep1-cast-setup-{:02}", idx + 1), "type": "ai-image",
                "position": { "x": 80 + (idx as i32) * 360, "y": -480 },
                "data": {
                    "type": "ai-image", "displayId": 100 + (idx as u32), "label": format!("【角色定妆】{name}"),
                    "role": "generator", "status": "idle", "dramaAssetId": id, "dramaAssetKind": "character",
                    "aspectRatio": ratio, "imageSize": "2K", "prompt": prompt, "nodeWidth": 320, "nodeHeight": 400
                }
            }));
        }
    }
    out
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
    audiobook_chapters: &[AudiobookExportChapter],
    built_assets: &BuiltDramaAssets,
    opts: &AiCanvasExportOptions,
    ts: u64,
    context: &V4ExportContext<'_>,
) -> AppResult<BuiltV4Package> {
    let series_id = context.project_id;
    let package_id = format!("pkg-{clean_slug}-{ts}");
    let drama_re = Regex::new(r"@drama\{([^:{}]+):([^}]*)\}").unwrap();

    let mut clean_lib = sanitize_for_v4(&built_assets.drama_library, &HashSet::new(), &drama_re);
    // `drama_library.characters[*].voiceClips` 在 v4 快照内通过 `relativePath` 关联文件
    if let Some(chars) = clean_lib.get_mut("characters").and_then(Value::as_array_mut) {
        for ch in chars {
            let cid = ch.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let media = built_assets.media_blobs.iter().find(|blob| blob.media_id == format!("media-voice-{cid}"));
            if let Some((media, clip)) = media.zip(ch.pointer_mut("/voiceClips/0").and_then(Value::as_object_mut)) {
                clip.remove("audioUrl");
                clip.insert("relativePath".into(), json!(media.rel_media_path));
                clip.insert("label".into(), json!("参考声纹"));
            }
        }
    }
    context.stabilize_asset_times(&mut clean_lib);
    let valid_assets = collect_valid_asset_ids(&clean_lib);

    let mut asset_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut v4_files: Vec<V4FileEntry> = Vec::new();
    let mut media_by_id: HashMap<String, Value> = HashMap::new();

    let previous_file_ids = context.previous_file_ids();
    let mut register_file = |rel_path: &str, bytes: Vec<u8>, ext: &str, kind: &str| {
        let sha = format!("{:x}", Sha256::digest(&bytes));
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

    register_file("manuscripts/原文.txt", original_work.as_bytes().to_vec(), "txt", "file");
    for m in &built_assets.media_blobs {
        let ext = m.rel_media_path.rsplit('.').next().unwrap_or("mp3").to_lowercase();
        register_file(&m.rel_media_path, m.bytes.clone(), &ext, "audio");
    }

    let raw_eps = drama_pack.get("episodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut v4_episodes = Vec::new();
    let mut v4_canvases = Vec::new();
    let mut v4_ep_contents = Vec::new();
    let mut sg_ep_tuples = Vec::new();
    let mut combined_scripts = Vec::new();

    for (idx, ep) in raw_eps.iter().enumerate() {
        let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or((idx + 1) as u64) as u32;
        let ep_id = format!("ep-{ep_num:03}");
        let canvas_id = format!("canvas-ep-{ep_num:03}");
        let ep_title = ep.get("title").and_then(Value::as_str).unwrap_or("分集").to_string();
        let ep_outline = ep.get("episode_outline").and_then(Value::as_str).unwrap_or("").to_string();
        let raw_script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("").trim();
        let script = sanitize_for_v4(&json!(raw_script), &valid_assets, &drama_re)
            .as_str()
            .unwrap_or(raw_script)
            .to_string();
        let target_dur = ep.get("target_duration_sec").and_then(Value::as_u64).unwrap_or(120);

        let ep_fname = format!("EP{ep_num:03}.txt");
        let rel_script = format!("manuscripts/{ep_fname}");
        let file_bytes = format!("{script}\n").into_bytes();
        let ep_digest = sha256_hex(&format!("{script}\n"));
        register_file(&rel_script, file_bytes, "txt", "file");
        combined_scripts.push(script.clone());

        let (raw_roster, creative) = build_episode_roster_and_creative(
            ep_num, &ep_title, &ep_outline, &script, target_dur, &clean_lib, context.content_time,
        );
        let roster = sanitize_for_v4(&raw_roster, &valid_assets, &drama_re);
        let (mut ep_nodes, ep_edges) = build_episode_canvas(ep, &ep_id, music_pack, ep_num, opts);
        if idx == 0 {
            let mut setup_nodes = build_cast_setup_row_for_ep1(styled);
            setup_nodes.extend(build_variant_setup_nodes(styled));
            setup_nodes.extend(ep_nodes);
            ep_nodes = setup_nodes;
        }
        let clean_nodes = sanitize_for_v4(&Value::Array(ep_nodes), &valid_assets, &drama_re);
        let clean_edges = sanitize_for_v4(&Value::Array(ep_edges), &valid_assets, &drama_re);

        v4_episodes.push(json!({
            "id": ep_id,
            "projectId": series_id,
            "canvasId": canvas_id,
            "name": format!("第{ep_num}集 {ep_title}"),
            "orderRank": idx,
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
            "groups": []
        }));
        v4_ep_contents.push(json!({
            "episodeId": ep_id,
            "data": {
                "storageRootRef": "shared",
                "outline": sanitize_for_v4(&json!(ep_outline), &valid_assets, &drama_re),
                "script": sanitize_for_v4(&json!(script), &valid_assets, &drama_re),
                "scriptFile": {
                    "fileName": ep_fname,
                    "relativePath": rel_script,
                    "digest": ep_digest,
                    "sourceName": ep_fname
                },
                "creative": sanitize_for_v4(&creative, &valid_assets, &drama_re),
                "assetRoster": roster
            }
        }));
        sg_ep_tuples.push((ep_id, ep_num, ep_title, ep_outline, script));
    }

    // 方案 A：附带「带图有声读物」画布（共享完全一致的角色、场景与声纹资产，并内嵌成品 MP3）
    for ab in audiobook_chapters {
        if let (Some(rel), Some(bytes)) = (ab.audio_rel_path.as_deref(), ab.audio_bytes.as_ref()) {
            register_file(rel, bytes.clone(), "mp3", "audio");
        }
        let ep_id = format!("ep-ab-{:03}", ab.chapter_num);
        let canvas_id = format!("canvas-ep-ab-{:03}", ab.chapter_num);
        let order_rank = v4_episodes.len();
        let display_no = (order_rank + 1) as u32;
        let (ab_nodes, ab_edges, ab_text) = build_illustrated_audiobook_canvas(ab, &clean_lib, &ep_id, opts);
        let ab_fname = format!("AB_CH{:03}.txt", ab.chapter_num);
        let rel_script = format!("manuscripts/{ab_fname}");
        register_file(&rel_script, format!("{ab_text}\n").into_bytes(), "txt", "file");
        let (raw_roster, creative) = build_episode_roster_and_creative(
            display_no, &ab.title, "带图有声读物章节（与短剧共享角色/场景/音色）", &ab_text, 180, &clean_lib, context.content_time,
        );
        v4_episodes.push(json!({
            "id": ep_id, "projectId": series_id, "canvasId": canvas_id,
            "name": format!("带图有声·第{}章 {}", ab.chapter_num, ab.title),
            "orderRank": order_rank, "displayNo": display_no,
            "settingsPolicy": { "mode": "inherit", "overrides": {} }
        }));
        v4_canvases.push(json!({
            "id": canvas_id, "projectId": series_id, "episodeId": ep_id,
            "storageRootRef": "shared", "revisionScope": "project",
            "nodes": sanitize_for_v4(&Value::Array(ab_nodes), &valid_assets, &drama_re),
            "edges": sanitize_for_v4(&Value::Array(ab_edges), &valid_assets, &drama_re),
            "groups": []
        }));
        v4_ep_contents.push(json!({
            "episodeId": ep_id,
            "data": {
                "storageRootRef": "shared",
                "outline": "带图有声读物（与短剧共享角色造型、场景锚点与音色参考）",
                "script": sanitize_for_v4(&json!(ab_text), &valid_assets, &drama_re),
                "scriptFile": { "fileName": ab_fname, "relativePath": rel_script, "digest": sha256_hex(&format!("{ab_text}\n")), "sourceName": ab_fname },
                "creative": sanitize_for_v4(&creative, &valid_assets, &drama_re),
                "assetRoster": sanitize_for_v4(&raw_roster, &valid_assets, &drama_re)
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
                "script": sanitize_for_v4(&json!(combined_scripts.join("\n\n====================\n\n")), &valid_assets, &drama_re),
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
    for (p, val) in raw_pairs {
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
