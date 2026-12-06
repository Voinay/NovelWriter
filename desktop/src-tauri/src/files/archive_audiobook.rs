//! AI-Canvas 资产变体（同人物多服装 / 同场景多变化）与「带图有声读物」画布构建器。
//!
//! 严格遵循 AI-Canvas v4 原生节点白名单（`source-text` / `ai-shotlist` / `ai-image`），
//! 与短剧分集画布 100% 共享同一批 `character_id`、`scene_id` 与角色 `voiceClips`。

use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::files::archive_nodes::AiCanvasExportOptions;

/// 待封入 AI-Canvas 的单个有声书章节载荷（已编译剧本 + 可选成品 `.mp3`）。
pub struct AudiobookExportChapter {
    pub chapter_num: u32,
    pub title: String,
    pub mood: String,
    pub script: Value,
    pub audio_rel_path: Option<String>,
    pub audio_bytes: Option<Vec<u8>>,
}

/// 在定妆区为「同人物多服装（`outfit_variants`）」与「同场景多状态变化（`state_variants`）」生成关联生图节点。
pub fn build_variant_setup_nodes(styled_assets: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut col = 0i32;
    let mut disp_id = 300u32;

    if let Some(chars) = styled_assets.get("character_sheets").and_then(Value::as_array) {
        for ch in chars {
            let cid = ch.get("asset_id").and_then(Value::as_str).unwrap_or("char-001");
            let name = ch.get("name").and_then(Value::as_str).unwrap_or("角色");
            let ratio = ch.get("aspect_ratio").and_then(Value::as_str).unwrap_or("4:5");
            let Some(vars) = ch.get("outfit_variants").and_then(Value::as_array) else { continue };
            for (vidx, var) in vars.iter().take(6).enumerate() {
                let vname = var.get("variant_name").or_else(|| var.get("label")).and_then(Value::as_str).unwrap_or("").trim();
                let vprompt = var.get("outfit_prompt").or_else(|| var.get("wardrobe_desc")).and_then(Value::as_str).unwrap_or("").trim();
                if vname.is_empty() && vprompt.is_empty() { continue; }
                let label = if vname.is_empty() { format!("换装{}", vidx + 1) } else { vname.to_string() };
                out.push(json!({
                    "id": format!("node-ep1-outfit-{cid}-{:02}", vidx + 1),
                    "type": "ai-image",
                    "position": { "x": 80 + col * 360, "y": -940 },
                    "data": {
                        "type": "ai-image",
                        "displayId": disp_id,
                        "label": format!("【同人换装】{name}·{label}"),
                        "role": "generator",
                        "status": "idle",
                        "dramaAssetId": cid,
                        "dramaAssetKind": "character",
                        "aspectRatio": ratio,
                        "imageSize": "2K",
                        "prompt": format!("@drama{{{cid}:{name}}} 保持角色五官骨相与发型100%一致，仅更换造型服装（{label}）：{vprompt}"),
                        "nodeWidth": 320,
                        "nodeHeight": 400
                    }
                }));
                col += 1;
                disp_id += 1;
            }
        }
    }

    if let Some(scenes) = styled_assets.get("scene_sheets").and_then(Value::as_array) {
        for sc in scenes {
            let sid = sc.get("asset_id").and_then(Value::as_str).unwrap_or("scene-001");
            let sname = sc.get("name").and_then(Value::as_str).unwrap_or("场景");
            let ratio = sc.get("aspect_ratio").and_then(Value::as_str).unwrap_or("16:9");
            let Some(vars) = sc.get("state_variants").and_then(Value::as_array) else { continue };
            for (vidx, var) in vars.iter().take(6).enumerate() {
                let vname = var.get("variant_name").and_then(Value::as_str).unwrap_or("").trim();
                let tod = var.get("time_of_day").and_then(Value::as_str).unwrap_or("").trim();
                let vprompt = var.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim();
                if vname.is_empty() && vprompt.is_empty() { continue; }
                let label = if vname.is_empty() { format!("状态{}", vidx + 1) } else { vname.to_string() };
                let tod_tag = if tod.is_empty() { String::new() } else { format!("（{tod}）") };
                out.push(json!({
                    "id": format!("node-ep1-scenevar-{sid}-{:02}", vidx + 1),
                    "type": "ai-image",
                    "position": { "x": 80 + col * 380, "y": -940 },
                    "data": {
                        "type": "ai-image",
                        "displayId": disp_id,
                        "label": format!("【同景变化】{sname}·{label}"),
                        "role": "generator",
                        "status": "idle",
                        "dramaAssetId": sid,
                        "dramaAssetKind": "scene",
                        "aspectRatio": ratio,
                        "imageSize": "2K",
                        "prompt": format!("@drama{{{sid}:{sname}}} 严格保持母场景户型格局、门窗位置与核心陈设不变，仅变化时间/氛围/状态{tod_tag}（{label}）：{vprompt}"),
                        "nodeWidth": 340,
                        "nodeHeight": 240
                    }
                }));
                col += 1;
                disp_id += 1;
            }
        }
    }
    out
}

/// 扫描项目 `audiobooks/ch_XXX/` 目录，读取已编译的有声剧本与成品 `.mp3`（单文件 <= 24 MiB）。
pub fn load_project_audiobook_chapters(proj_dir: &Path) -> Vec<AudiobookExportChapter> {
    let ab_root = proj_dir.join("audiobooks");
    let Ok(entries) = fs::read_dir(&ab_root) else { return Vec::new() };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() && name.starts_with("ch_") {
            if let Ok(num) = name.trim_start_matches("ch_").parse::<u32>() {
                dirs.push((num, path));
            }
        }
    }
    dirs.sort_by_key(|(n, _)| *n);

    let mut out = Vec::new();
    for (num, dir) in dirs {
        let Ok(raw) = fs::read_to_string(dir.join("script.json")) else { continue };
        let Ok(script) = serde_json::from_str::<Value>(&raw) else { continue };
        let lines = script.get("lines").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        if lines == 0 { continue; }
        let title = script.get("title").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
            .map(String::from).unwrap_or_else(|| format!("第{num}章"));
        let mood = script.get("mood").and_then(Value::as_str).unwrap_or("urban_light").to_string();

        let candidates = [
            dir.join("latest.mp3"),
            dir.join(format!("ch_{num:03}_breeze.mp3")),
            dir.join(format!("ch_{num:03}_doubao.mp3")),
            dir.join(format!("ch_{num:03}_fish.mp3")),
        ];
        let mut audio_rel = None;
        let mut audio_bytes = None;
        for cand in candidates {
            if cand.is_file() {
                if let Ok(bytes) = fs::read(&cand) {
                    if !bytes.is_empty() && bytes.len() <= 24 * 1024 * 1024 {
                        audio_rel = Some(format!("audiobooks/ch_{num:03}.mp3"));
                        audio_bytes = Some(bytes);
                        break;
                    }
                }
            }
        }
        out.push(AudiobookExportChapter {
            chapter_num: num, title, mood, script, audio_rel_path: audio_rel, audio_bytes,
        });
    }
    out
}

/// 将单章有声书组装为 AI-Canvas「带图有声读物」画布（共享同一角色/场景/音色 ID，支持一键生成章节插画）。
pub fn build_illustrated_audiobook_canvas(
    ch: &AudiobookExportChapter,
    clean_lib: &Value,
    ep_id: &str,
    opts: &AiCanvasExportOptions,
) -> (Vec<Value>, Vec<Value>, String) {
    let lines = ch.script.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
    let chars_lib = clean_lib.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
    let scenes_lib = clean_lib.get("scenes").and_then(Value::as_array).cloned().unwrap_or_default();

    // 按场景或每 ~10 句切分为一张带图有声插画卡片（最多 12 张，保证画布清晰易操作）
    let chunk_size = (lines.len().div_ceil(10)).clamp(6, 16);
    let mut beats: Vec<Vec<Value>> = Vec::new();
    let mut cur: Vec<Value> = Vec::new();
    let mut prev_scene = lines.first().and_then(|l| l.get("scene")).and_then(Value::as_u64).unwrap_or(1);
    for ln in &lines {
        let sc = ln.get("scene").and_then(Value::as_u64).unwrap_or(prev_scene);
        if (!cur.is_empty() && sc != prev_scene) || cur.len() >= chunk_size {
            beats.push(std::mem::take(&mut cur));
            prev_scene = sc;
        }
        cur.push(ln.clone());
    }
    if !cur.is_empty() {
        beats.push(cur);
    }
    beats.truncate(12);

    let full_text = lines.iter().map(|l| {
        let sp = l.get("speaker").and_then(Value::as_str).unwrap_or("旁白");
        let tx = l.get("text").and_then(Value::as_str).unwrap_or("");
        format!("【{sp}】{tx}")
    }).collect::<Vec<_>>().join("\n");

    let audio_note = ch.audio_rel_path.as_deref()
        .map(|p| format!("随包成品音轨：{p}（已归档进 assets/{p}）"))
        .unwrap_or_else(|| "尚未渲染成品 MP3（可直接使用角色卡 voiceClips 统一配音）".into());
    let src_nid = format!("node-{ep_id}-ab-script");
    let shot_nid = format!("node-{ep_id}-ab-shotlist");
    let img_ratio = if opts.video_aspect_ratio == "16:9" { "16:9" } else { "9:16" };

    let mut nodes = vec![json!({
        "id": src_nid, "type": "source-text", "position": { "x": 80, "y": 80 },
        "data": {
            "type": "source-text", "displayId": 1,
            "label": format!("带图有声·第{}章《{}》全文脚本", ch.chapter_num, ch.title),
            "role": "source", "output": format!("{audio_note}\n情绪氛围：{}\n\n{full_text}", ch.mood),
            "status": "success", "nodeWidth": 360, "nodeHeight": 380
        }
    })];
    let mut edges = vec![json!({
        "id": format!("edge-{ep_id}-ab-src-shot"), "source": src_nid, "target": shot_nid,
        "sourceHandle": "right", "targetHandle": "left"
    })];
    if let Some(rel) = ch.audio_rel_path.as_deref() {
        let audio_nid = format!("node-{ep_id}-ab-audio");
        let fname = rel.rsplit('/').next().unwrap_or("audiobook.mp3");
        nodes.push(json!({
            "id": audio_nid, "type": "source-audio", "position": { "x": 80, "y": 500 },
            "data": {
                "type": "source-audio", "displayId": 3,
                "label": format!("带图有声·第{}章成品音轨", ch.chapter_num),
                "role": "source", "status": "success", "fileName": fname,
                "relativePath": rel, "nodeWidth": 360, "nodeHeight": 160
            }
        }));
        edges.push(json!({
            "id": format!("edge-{ep_id}-ab-audio-shot"), "source": audio_nid, "target": shot_nid,
            "sourceHandle": "right", "targetHandle": "left"
        }));
    }

    let mut shot_rows = Vec::new();
    let mut disp_id = 10u32;
    for (idx, beat) in beats.iter().enumerate() {
        let joined: String = beat.iter().filter_map(|l| l.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join(" ");
        let dlg: String = beat.iter().map(|l| {
            let sp = l.get("speaker").and_then(Value::as_str).unwrap_or("旁白");
            let tx = l.get("text").and_then(Value::as_str).unwrap_or("");
            format!("{sp}：{tx}")
        }).collect::<Vec<_>>().join("\n");

        // 自动锚定本段登场的统一角色与场景 `@drama{id:name}`
        let mut tags = Vec::new();
        let mut primary_scene_id: Option<String> = None;
        for s in &scenes_lib {
            let sid = s.get("id").and_then(Value::as_str).unwrap_or("");
            let snm = s.get("name").and_then(Value::as_str).unwrap_or("");
            if !sid.is_empty() && !snm.is_empty() && joined.contains(snm) {
                tags.push(format!("@drama{{{sid}:{snm}}}"));
                primary_scene_id.get_or_insert_with(|| sid.to_string());
                break;
            }
        }
        if primary_scene_id.is_none() {
            if let Some(first_s) = scenes_lib.first() {
                let sid = first_s.get("id").and_then(Value::as_str).unwrap_or("");
                let snm = first_s.get("name").and_then(Value::as_str).unwrap_or("");
                if !sid.is_empty() && !snm.is_empty() {
                    tags.push(format!("@drama{{{sid}:{snm}}}"));
                    primary_scene_id = Some(sid.to_string());
                }
            }
        }
        let mut added_chars = 0usize;
        for c in &chars_lib {
            if added_chars >= 3 { break; }
            let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
            let cnm = c.get("name").and_then(Value::as_str).unwrap_or("");
            if cid.is_empty() || cnm.is_empty() || cnm == "旁白" { continue; }
            let spoken = beat.iter().any(|l| l.get("speaker").and_then(Value::as_str) == Some(cnm));
            if spoken || joined.contains(cnm) {
                tags.push(format!("@drama{{{cid}:{cnm}}}"));
                added_chars += 1;
            }
        }
        let summary: String = joined.chars().take(120).collect();
        let prompt = format!("{} 有声书场景插画，保持与短剧完全一致的人物长相服装与场景格局，电影光影构图。剧情画面：{summary}", tags.join(" "));
        let row_id = format!("shot-ab-ch{:03}-{:02}", ch.chapter_num, idx + 1);
        let img_nid = format!("node-{ep_id}-ab-img-{:02}", idx + 1);
        let est_sec = (joined.chars().count() as u64 / 4).clamp(10, 60);

        shot_rows.push(json!({
            "id": row_id,
            "shotNo": (idx + 1).to_string(),
            "frame": Value::Null,
            "shotSize": "中景叙事插画",
            "camera": "静帧/轻推镜",
            "content": prompt,
            "dialogue": dlg,
            "audio": audio_note,
            "transition": "淡入淡出",
            "duration": est_sec,
            "note": format!("带图有声第{}幕（共{}句，复用统一角色音色与视觉资产）", idx + 1, beat.len())
        }));
        let mut img_data = json!({
            "type": "ai-image",
            "displayId": disp_id,
            "label": format!("有声插画·第{}幕", idx + 1),
            "role": "generator",
            "status": "idle",
            "aspectRatio": img_ratio,
            "imageSize": "2K",
            "prompt": prompt,
            "nodeWidth": 340,
            "nodeHeight": 380
        });
        if let Some(sid) = primary_scene_id {
            img_data["dramaAssetId"] = json!(sid);
            img_data["dramaAssetKind"] = json!("scene");
        }
        nodes.push(json!({
            "id": img_nid,
            "type": "ai-image",
            "position": { "x": 80 + (idx as i32) * 380, "y": 720 },
            "data": img_data
        }));
        edges.push(json!({
            "id": format!("edge-{ep_id}-ab-shot-img-{:02}", idx + 1),
            "source": shot_nid,
            "target": img_nid,
            "sourceHandle": "right",
            "targetHandle": "left"
        }));
        disp_id += 1;
    }

    nodes.insert(1, json!({
        "id": shot_nid,
        "type": "ai-shotlist",
        "position": { "x": 480, "y": 80 },
        "data": {
            "type": "ai-shotlist",
            "displayId": 2,
            "label": format!("带图有声·第{}章 声画分幕表 ({}幕)", ch.chapter_num, shot_rows.len()),
            "role": "generator",
            "status": "success",
            "prompt": format!("基于@{src_nid}拆分的带图有声读物配图分幕表"),
            "shotlistRows": shot_rows,
            "shotlistColumns": ["shotNo", "frame", "shotSize", "camera", "content", "dialogue", "audio", "transition", "duration", "note"],
            "shotlistScriptSource": { "episodeId": ep_id, "nodeId": src_nid },
            "nodeWidth": 1820,
            "nodeHeight": 560
        }
    }));

    (nodes, edges, full_text)
}
