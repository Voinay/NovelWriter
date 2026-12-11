//! AI-Canvas 独立置顶「00 · 全剧资产定妆与音色总览」画布构建器（人物/换装 · 场景/反打/变化 · 道具/变化 · 音色 · BGM）。

use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

use crate::files::archive_scene_anchors::{apply_scene_parent_and_anchors, build_outfit_variant_prompt, build_scene_variant_prompt, collect_scene_anchors, scene_tree_depth};

const COLS: i32 = 8;

/// 构建独立置顶「00 · 全剧资产定妆与音色总览」画布节点与边，以及配套说明文本。
pub fn build_full_asset_setup_canvas(
    styled: &Value,
    clean_lib: &Value,
    music_rel_files: &[(String, String)],
) -> (Vec<Value>, Vec<Value>, String) {
    let mut nodes: Vec<Value> = Vec::new();
    let edges: Vec<Value> = Vec::new();
    let mut disp_id = 10u32;
    let mut cursor_y = 80i32;
    let mut summary_lines = vec!["【00 · 全剧资产定妆与音色总览（人物/换装 · 场景/反打/变化 · 道具/变化 · 音色）】".to_string()];

    // 1. 人物基础定妆（全量）
    if let Some(chars) = styled.get("character_sheets").and_then(Value::as_array) {
        if !chars.is_empty() {
            summary_lines.push(format!("\n一、人物基础定妆（{} 位）", chars.len()));
            for (idx, item) in chars.iter().enumerate() {
                let id = item.get("asset_id").and_then(Value::as_str).unwrap_or("char-001");
                let name = item.get("name").and_then(Value::as_str).unwrap_or("角色");
                let prompt = item.get("primary_sheet_prompt").or_else(|| item.get("prompt")).and_then(Value::as_str).unwrap_or("");
                let ratio = item.get("aspect_ratio").and_then(Value::as_str).unwrap_or("4:5");
                let (col, row) = ((idx as i32) % COLS, (idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-char-{:03}", idx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 370, "y": cursor_y + row * 470 },
                    "data": {
                        "type": "ai-image", "displayId": disp_id, "label": format!("【角色定妆】{name}"),
                        "role": "generator", "status": "idle", "dramaAssetId": id, "dramaAssetKind": "character",
                        "aspectRatio": ratio, "imageSize": "2K", "prompt": prompt, "nodeWidth": 320, "nodeHeight": 400
                    }
                }));
                summary_lines.push(format!("- {name} ({id})：{prompt}"));
                disp_id += 1;
            }
            cursor_y += (chars.len().div_ceil(COLS as usize) as i32) * 470 + 80;
        }
    }

    // 2. 同人物多服装变体
    let mut outfit_idx = 0usize;
    if let Some(chars) = styled.get("character_sheets").and_then(Value::as_array) {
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
                let (col, row) = ((outfit_idx as i32) % COLS, (outfit_idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-outfit-{cid}-{:02}", vidx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 370, "y": cursor_y + row * 470 },
                    "data": {
                        "type": "ai-image", "displayId": disp_id, "label": format!("【同人换装】{name}·{label}"),
                        "role": "generator", "status": "idle", "dramaAssetId": cid, "dramaAssetKind": "character",
                        "aspectRatio": ratio, "imageSize": "2K",
                        "prompt": build_outfit_variant_prompt(styled, cid, name, &label, var, vprompt),
                        "nodeWidth": 320, "nodeHeight": 400
                    }
                }));
                outfit_idx += 1;
                disp_id += 1;
            }
        }
    }
    if outfit_idx > 0 {
        cursor_y += (outfit_idx.div_ceil(COLS as usize) as i32) * 470 + 80;
    }

    // 3. 场景基础四视图母版（右下角已含 180° 反打立面；独立 180° 反打空镜默认按需可选，仅显式勾选时生成节点）
    let scene_anchors = collect_scene_anchors(styled);
    let mut scene_node_idx = 0usize;
    if let Some(scenes) = styled.get("scene_sheets").and_then(Value::as_array) {
        if !scenes.is_empty() {
            summary_lines.push(format!("\n二、场景四视图母版（{} 处，含右下 180° 反打立面，按母→子拓扑排序）", scenes.len()));
            let mut ordered: Vec<(usize, &Value)> = scenes.iter().enumerate().collect();
            ordered.sort_by_key(|(idx, sc)| (scene_tree_depth(scenes, sc.get("asset_id").and_then(Value::as_str).unwrap_or("")), *idx));
            for (idx, sc) in ordered {
                let sid = sc.get("asset_id").and_then(Value::as_str).unwrap_or("scene-001");
                let sname = sc.get("name").and_then(Value::as_str).unwrap_or("场景");
                let ratio = sc.get("aspect_ratio").and_then(Value::as_str).unwrap_or("16:9");
                let raw_four_view = sc.get("four_view_prompt").or_else(|| sc.get("prompt")).and_then(Value::as_str).unwrap_or("").trim();
                let raw_reverse = sc.get("reverse_angle_prompt").and_then(Value::as_str).unwrap_or("").trim();
                let include_rev = sc.get("include_reverse_angle_sheet").and_then(Value::as_bool) == Some(true);
                let four_view = apply_scene_parent_and_anchors(styled, sc, raw_four_view, scene_anchors.get(sid));
                let reverse = if include_rev && !raw_reverse.is_empty() { apply_scene_parent_and_anchors(styled, sc, raw_reverse, scene_anchors.get(sid)) } else { String::new() };
                let (col, row) = ((scene_node_idx as i32) % COLS, (scene_node_idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-scene-{:03}", idx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 410, "y": cursor_y + row * 320 },
                    "data": { "type": "ai-image", "displayId": disp_id, "label": format!("【场景四视图】{sname}"), "role": "generator", "status": "idle", "dramaAssetId": sid, "dramaAssetKind": "scene", "aspectRatio": ratio, "imageSize": "2K", "prompt": four_view, "nodeWidth": 360, "nodeHeight": 240 }
                }));
                summary_lines.push(format!("- {sname} ({sid})：{four_view}"));
                scene_node_idx += 1;
                disp_id += 1;
                if !reverse.is_empty() {
                    let (rcol, rrow) = ((scene_node_idx as i32) % COLS, (scene_node_idx as i32) / COLS);
                    nodes.push(json!({
                        "id": format!("node-setup-scene-rev-{:03}", idx + 1), "type": "ai-image",
                        "position": { "x": 80 + rcol * 410, "y": cursor_y + rrow * 320 },
                        "data": { "type": "ai-image", "displayId": disp_id, "label": format!("【可选·场景180°反打】{sname}"), "role": "generator", "status": "idle", "dramaAssetId": sid, "dramaAssetKind": "scene", "aspectRatio": ratio, "imageSize": "2K", "prompt": format!("@drama{{{sid}:{sname}}} {reverse}"), "nodeWidth": 360, "nodeHeight": 240 }
                    }));
                    scene_node_idx += 1;
                    disp_id += 1;
                }
            }
            cursor_y += (scene_node_idx.div_ceil(COLS as usize) as i32) * 320 + 80;
        }
    }

    // 4. 同场景多状态变化
    let mut sc_var_idx = 0usize;
    if let Some(scenes) = styled.get("scene_sheets").and_then(Value::as_array) {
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
                let (col, row) = ((sc_var_idx as i32) % COLS, (sc_var_idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-scenevar-{sid}-{:02}", vidx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 410, "y": cursor_y + row * 320 },
                    "data": {
                        "type": "ai-image", "displayId": disp_id, "label": format!("【同景变化】{sname}·{label}"),
                        "role": "generator", "status": "idle", "dramaAssetId": sid, "dramaAssetKind": "scene",
                        "aspectRatio": ratio, "imageSize": "2K",
                        "prompt": build_scene_variant_prompt(styled, sid, sname, &tod_tag, &label, var, vprompt),
                        "nodeWidth": 360, "nodeHeight": 240
                    }
                }));
                sc_var_idx += 1;
                disp_id += 1;
            }
        }
    }
    if sc_var_idx > 0 {
        cursor_y += (sc_var_idx.div_ceil(COLS as usize) as i32) * 320 + 80;
    }

    // 5. 道具 / 武器基础定妆
    if let Some(props) = styled.get("prop_sheets").and_then(Value::as_array) {
        if !props.is_empty() {
            summary_lines.push(format!("\n三、道具与武器定妆（{} 件）", props.len()));
            for (idx, pr) in props.iter().enumerate() {
                let pid = pr.get("asset_id").and_then(Value::as_str).unwrap_or("prop-001");
                let pname = pr.get("name").and_then(Value::as_str).unwrap_or("道具");
                let prompt = pr.get("image_generation_prompt").or_else(|| pr.get("prompt")).and_then(Value::as_str).unwrap_or("");
                let ratio = pr.get("aspect_ratio").and_then(Value::as_str).unwrap_or("1:1");
                let tag = if pr.get("is_weapon").and_then(Value::as_bool) == Some(true) { "武器" } else { "道具" };
                let (col, row) = ((idx as i32) % COLS, (idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-prop-{:03}", idx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 340, "y": cursor_y + row * 350 },
                    "data": {
                        "type": "ai-image", "displayId": disp_id, "label": format!("【{tag}定妆】{pname}"),
                        "role": "generator", "status": "idle", "dramaAssetId": pid, "dramaAssetKind": "prop",
                        "aspectRatio": ratio, "imageSize": "2K", "prompt": prompt, "nodeWidth": 280, "nodeHeight": 280
                    }
                }));
                summary_lines.push(format!("- {pname} ({pid})：{prompt}"));
                disp_id += 1;
            }
            cursor_y += (props.len().div_ceil(COLS as usize) as i32) * 350 + 80;
        }
    }

    // 6. 同道具多状态变化（默认按需可选：仅显式勾选 `include_in_setup_canvas: true` 时生成独立画布节点，避免零碎动作态刷屏）
    let mut pr_var_idx = 0usize;
    if let Some(props) = styled.get("prop_sheets").and_then(Value::as_array) {
        for pr in props {
            let pid = pr.get("asset_id").and_then(Value::as_str).unwrap_or("prop-001");
            let pname = pr.get("name").and_then(Value::as_str).unwrap_or("道具");
            let ratio = pr.get("aspect_ratio").and_then(Value::as_str).unwrap_or("1:1");
            let Some(vars) = pr.get("state_variants").and_then(Value::as_array) else { continue };
            for (vidx, var) in vars.iter().take(6).enumerate() {
                if var.get("include_in_setup_canvas").and_then(Value::as_bool) != Some(true) { continue; }
                let vname = var.get("variant_name").and_then(Value::as_str).unwrap_or("").trim();
                let cond = var.get("condition").and_then(Value::as_str).unwrap_or("").trim();
                let vprompt = var.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim();
                if vname.is_empty() && vprompt.is_empty() { continue; }
                let label = if vname.is_empty() { format!("形态{}", vidx + 1) } else { vname.to_string() };
                let cond_tag = if cond.is_empty() { String::new() } else { format!("（{cond}）") };
                let (col, row) = ((pr_var_idx as i32) % COLS, (pr_var_idx as i32) / COLS);
                nodes.push(json!({
                    "id": format!("node-setup-propvar-{pid}-{:02}", vidx + 1), "type": "ai-image",
                    "position": { "x": 80 + col * 340, "y": cursor_y + row * 350 },
                    "data": {
                        "type": "ai-image", "displayId": disp_id, "label": format!("【同道具变化】{pname}·{label}"),
                        "role": "generator", "status": "idle", "dramaAssetId": pid, "dramaAssetKind": "prop",
                        "aspectRatio": ratio, "imageSize": "2K",
                        "prompt": format!("@drama{{{pid}:{pname}}} 保持道具主体造型与尺寸比例一致，#808080中性灰底，呈现状态变化{cond_tag}（{label}）：{vprompt}"),
                        "nodeWidth": 280, "nodeHeight": 280
                    }
                }));
                pr_var_idx += 1;
                disp_id += 1;
            }
        }
    }
    if pr_var_idx > 0 {
        cursor_y += (pr_var_idx.div_ceil(COLS as usize) as i32) * 350 + 80;
    }

    // 7. 角色已锁定音色音频卡 + 全剧音色选角总表
    let mut voice_col = 0i32;
    let mut voice_sheet_lines = vec!["【全剧角色音色与声纹总表（已锁定的参考音频可直接拖入视频节点或通过 @drama 引用）】".to_string()];
    if let Some(lib_chars) = clean_lib.get("characters").and_then(Value::as_array) {
        for ch in lib_chars {
            let cid = ch.get("id").and_then(Value::as_str).unwrap_or("");
            let cname = ch.get("name").and_then(Value::as_str).unwrap_or("角色");
            let vnotes = ch.get("voiceNotes").and_then(Value::as_str).unwrap_or("");
            let clip_rel = ch.pointer("/voiceClips/0/relativePath").and_then(Value::as_str).unwrap_or("");
            let status = if !clip_rel.is_empty() { "已锁定参考音" } else { "仅音色描述（未锁本地参考音）" };
            voice_sheet_lines.push(format!("• {cname} ({cid}) [{status}]：{vnotes}"));
            if !clip_rel.is_empty() {
                let fname = clip_rel.rsplit('/').next().unwrap_or("voice.wav");
                nodes.push(json!({
                    "id": format!("node-setup-voice-{cid}"), "type": "source-audio",
                    "position": { "x": 80 + (voice_col % COLS) * 380, "y": cursor_y + (voice_col / COLS) * 200 },
                    "data": {
                        "type": "source-audio", "displayId": disp_id,
                        "label": format!("【角色音色】{cname}·参考声纹"),
                        "role": "source", "status": "success",
                        "fileName": fname, "relativePath": clip_rel,
                        "nodeWidth": 340, "nodeHeight": 150
                    }
                }));
                voice_col += 1;
                disp_id += 1;
            }
        }
    }
    let notes_y = cursor_y + if voice_col > 0 { ((voice_col as usize).div_ceil(COLS as usize) as i32) * 200 + 40 } else { 0 };
    nodes.push(json!({
        "id": "node-setup-voice-roster", "type": "source-text",
        "position": { "x": 80, "y": notes_y },
        "data": {
            "type": "source-text", "displayId": disp_id,
            "label": "【音色总表】全剧角色音色设计词与声纹状态",
            "role": "source", "output": voice_sheet_lines.join("\n"),
            "status": "success", "nodeWidth": 620, "nodeHeight": 320
        }
    }));
    summary_lines.push("\n四、角色音色选角总表".into());
    summary_lines.extend(voice_sheet_lines.into_iter().skip(1));

    if !music_rel_files.is_empty() {
        let bgm_y = notes_y + 380;
        summary_lines.push(format!("\n五、已生成成品 BGM / 主题曲（{} 首）", music_rel_files.len()));
        for (idx, (fname, rel)) in music_rel_files.iter().enumerate() {
            let (col, row) = ((idx as i32) % COLS, (idx as i32) / COLS);
            nodes.push(json!({
                "id": format!("node-setup-bgm-{:02}", idx + 1), "type": "source-audio",
                "position": { "x": 80 + col * 380, "y": bgm_y + row * 200 },
                "data": {
                    "type": "source-audio", "displayId": disp_id + 1 + (idx as u32),
                    "label": format!("【成品配乐】{fname}"),
                    "role": "source", "status": "success",
                    "fileName": fname, "relativePath": rel,
                    "nodeWidth": 340, "nodeHeight": 150
                }
            }));
            summary_lines.push(format!("- {fname} ({rel})"));
        }
    }

    (nodes, edges, summary_lines.join("\n"))
}

/// 收集每个角色卡实际打包进归档的 `voiceClips[*].id` 白名单。
pub fn collect_valid_voice_clips(drama_lib: &Value) -> HashMap<String, HashSet<String>> {
    let mut map: HashMap<String, HashSet<String>> = HashMap::new();
    if let Some(chars) = drama_lib.get("characters").and_then(Value::as_array) {
        for ch in chars {
            let Some(cid) = ch.get("id").and_then(Value::as_str) else { continue };
            if let Some(clips) = ch.get("voiceClips").and_then(Value::as_array) {
                for clip in clips {
                    if let Some(clip_id) = clip.get("id").and_then(Value::as_str) {
                        map.entry(cid.to_string()).or_default().insert(clip_id.to_string());
                    }
                }
            }
        }
    }
    map
}

/// 修复不存在的 `@drama{...}` 资产/音色胶囊并转义游离 `@{`，保留合法的 `#voice/<clipId>` 引用。
pub fn sanitize_for_v4(
    val: &Value,
    valid_assets: &HashSet<String>,
    valid_voices: &HashMap<String, HashSet<String>>,
    drama_re: &Regex,
) -> Value {
    match val {
        Value::String(s) => {
            let fixed = drama_re.replace_all(s, |caps: &regex::Captures| {
                let raw_id = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let label = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                let (head, suffix) = match raw_id.split_once('#') {
                    Some((h, sfx)) => (h, Some(sfx)),
                    None => (raw_id, None),
                };
                let base_id = head.split('/').next().unwrap_or(head);
                if let Some(sfx) = suffix {
                    if let Some(clip_id) = sfx.strip_prefix("voice/") {
                        if valid_voices.get(base_id).is_some_and(|set| set.contains(clip_id)) {
                            return format!("@drama{{{base_id}#voice/{clip_id}:{label}}}");
                        }
                    }
                }
                if valid_assets.contains(base_id) {
                    format!("@drama{{{base_id}:{label}}}")
                } else if let Some(parent_id) = base_id.split_once("__").map(|(p, _)| p).filter(|p| valid_assets.contains(*p)) {
                    format!("@drama{{{parent_id}:{label}}}")
                } else {
                    label.to_string()
                }
            });
            Value::String(fixed.replace("@{", "＠{"))
        }
        Value::Array(arr) => {
            Value::Array(arr.iter().map(|it| sanitize_for_v4(it, valid_assets, valid_voices, drama_re)).collect())
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), sanitize_for_v4(v, valid_assets, valid_voices, drama_re));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}
