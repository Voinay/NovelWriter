//! 角色 / 场景 / 道具本地参考定妆图绑定与总览画布节点回填。
//!
//! 扫描 `projects/<slug>/drama/reference_images/<asset_id>.{png,jpg,jpeg,webp}`，
//! 同时写入：
//! 1. `DramaAssetLibrary` 的 `referenceImages` 与 `primaryReferenceImageId`（全剧任意分集 `@角色` 直接带图引用）；
//! 2. `00 · 全剧资产定妆与音色总览` 画布对应基础定妆节点（免重复生图、保证全剧一致）。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::files::archive_assets::PackedMediaBlob;

const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;

/// 根据扩展名判断归档媒体类型（`image` / `audio`）。
pub fn media_kind_for_path(rel_path: &str) -> &'static str {
    let ext = rel_path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        "image"
    } else {
        "audio"
    }
}

/// 扫描项目目录 `drama/reference_images/` 下按资产 ID 命名的参考定妆图。
pub fn load_project_reference_images(proj_dir: &Path) -> HashMap<String, (String, Vec<u8>)> {
    let mut out = HashMap::new();
    let dir = proj_dir.join("drama").join("reference_images");
    let Ok(entries) = fs::read_dir(&dir) else { return out; };
    let Ok(canon_dir) = dir.canonicalize() else { return out; };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(canon) = path.canonicalize() else { continue };
        if !canon.starts_with(&canon_dir) || !canon.is_file() {
            continue;
        }
        let Some(ext) = canon.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()) else {
            continue;
        };
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            continue;
        }
        let Some(stem) = canon.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let mut bytes = Vec::new();
        let Ok(file) = File::open(&canon) else { continue };
        if file.take(MAX_IMAGE_BYTES as u64 + 1).read_to_end(&mut bytes).is_err() {
            continue;
        }
        if !bytes.is_empty() && bytes.len() <= MAX_IMAGE_BYTES {
            out.entry(stem.to_string()).or_insert((ext, bytes));
        }
    }
    out
}

/// 将磁盘已锁定的场景状态变体图（`<sid>__state-XX.png`）与角色换装图（`<cid>__outfit-XX.png`）注册为正式资产卡，供 AI-Canvas `@drama` 直接引用。
pub fn append_locked_variant_cards(
    proj_dir: &Path,
    styled_assets: &Value,
    chars_out: &mut Vec<Value>,
    scenes_out: &mut Vec<Value>,
    ts: u64,
) {
    let ref_images = load_project_reference_images(proj_dir);
    if ref_images.is_empty() {
        return;
    }
    let mut existing_scenes: HashSet<String> = scenes_out.iter().filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from)).collect();
    for sc in styled_assets.get("scene_sheets").and_then(Value::as_array).into_iter().flatten() {
        let sid = sc.get("asset_id").and_then(Value::as_str).unwrap_or("");
        let sname = sc.get("name").and_then(Value::as_str).unwrap_or("场景");
        let ptype = sc.get("place_type").and_then(Value::as_str).unwrap_or("内景");
        for (vidx, var) in sc.get("state_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let vid = var.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{sid}__state-{:02}", vidx + 1));
            if sid.is_empty() || !ref_images.contains_key(&vid) || !existing_scenes.insert(vid.clone()) { continue; }
            let vname = var.get("variant_name").or_else(|| var.get("label")).and_then(Value::as_str).unwrap_or("状态变体");
            let tod = var.get("time_of_day").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or_else(|| sc.get("time_of_day").and_then(Value::as_str).unwrap_or("夜晚"));
            let sp = var.get("state_prompt").and_then(Value::as_str).unwrap_or("");
            let full_name = format!("{sname}·{vname}");
            scenes_out.push(json!({
                "id": vid, "kind": "scene", "name": full_name, "key": format!("scene_var_{:03}", scenes_out.len() + 1),
                "summary": format!("{full_name}（{ptype}·{tod}）"), "visualNotes": sp, "importance": "supporting",
                "confirmed": true, "createdAt": ts, "updatedAt": ts, "source": "ai",
                "placeType": ptype, "timeOfDay": tod, "atmosphere": "延续母场景建筑结构的状态变体",
                "spatialNotes": sp, "referenceImages": []
            }));
        }
    }
    let mut existing_chars: HashSet<String> = chars_out.iter().filter_map(|c| c.get("id").and_then(Value::as_str).map(String::from)).collect();
    for ch in styled_assets.get("character_sheets").and_then(Value::as_array).into_iter().flatten() {
        let cid = ch.get("asset_id").and_then(Value::as_str).unwrap_or("");
        let cname = ch.get("name").and_then(Value::as_str).unwrap_or("角色");
        let role = ch.get("role").and_then(Value::as_str).unwrap_or("角色造型变体");
        for (vidx, var) in ch.get("outfit_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let vid = var.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{cid}__outfit-{:02}", vidx + 1));
            if cid.is_empty() || !ref_images.contains_key(&vid) || !existing_chars.insert(vid.clone()) { continue; }
            let vname = var.get("variant_name").or_else(|| var.get("label")).and_then(Value::as_str).unwrap_or("换装造型");
            let desc = var.get("outfit_prompt").or_else(|| var.get("wardrobe_desc")).and_then(Value::as_str).unwrap_or("");
            let full_name = format!("{cname}·{vname}");
            chars_out.push(json!({
                "id": vid, "libraryOrder": chars_out.len(), "kind": "character", "name": full_name,
                "key": format!("char_var_{:03}", chars_out.len() + 1), "aliases": [],
                "summary": format!("{full_name}。{desc}"), "visualNotes": desc, "storyRole": role,
                "importance": "supporting", "confirmed": true, "createdAt": ts, "updatedAt": ts, "source": "ai",
                "identity": role, "ageBand": "青年", "gender": "男", "personality": desc,
                "wardrobeDefault": desc, "voiceNotes": "", "relationships": [],
                "referenceImages": [], "voiceClips": [], "refmods": [], "actions": []
            }));
        }
    }
}

/// 将本地定妆参考图绑定到 `characters` / `scenes` / `props` 资产卡，并登记归档媒体块。
pub fn bind_reference_images_to_assets(
    proj_dir: &Path,
    chars: &mut [Value],
    scenes: &mut [Value],
    props: &mut [Value],
    media_blobs: &mut Vec<PackedMediaBlob>,
    ts: u64,
) {
    let ref_images = load_project_reference_images(proj_dir);
    if ref_images.is_empty() {
        return;
    }
    for (is_character, list) in [(true, chars), (false, scenes), (false, props)] {
        for card in list.iter_mut() {
            let Some(aid) = card.get("id").and_then(Value::as_str).map(String::from) else { continue };
            let Some((ext, bytes)) = ref_images.get(&aid) else { continue };
            let mid = format!("media-img-{aid}");
            let rel_media_path = format!("media/{mid}.{ext}");
            let ref_id = format!("refimg-{aid}-primary");
            let name = card.get("name").and_then(Value::as_str).unwrap_or("资产").to_string();
            let prompt = card
                .get("summary")
                .or_else(|| card.get("visualNotes"))
                .and_then(Value::as_str)
                .unwrap_or(&name)
                .trim()
                .to_string();
            let ref_entry = if is_character {
                json!({
                    "id": ref_id, "kind": "primary",
                    "imageUrl": format!("aicasset-media:{mid}"),
                    "prompt": prompt, "createdAt": ts, "updatedAt": ts
                })
            } else {
                json!({
                    "id": ref_id, "label": format!("{name}·定妆参考图"),
                    "imageUrl": format!("aicasset-media:{mid}"),
                    "prompt": prompt, "createdAt": ts, "updatedAt": ts
                })
            };
            card["referenceImages"] = json!([ref_entry]);
            card["primaryReferenceImageId"] = json!(ref_id);
            if is_character {
                card["avatarReferenceImageId"] = json!(ref_id);
            }
            media_blobs.push(PackedMediaBlob {
                media_id: mid,
                rel_media_path: rel_media_path.clone(),
                archive_rel: format!("assets/{rel_media_path}"),
                sha256: format!("{:x}", Sha256::digest(bytes)),
                bytes: bytes.clone(),
            });
        }
    }
}

/// 将 `DramaAssetLibrary` 中的 `referenceImages[*].imageUrl` 转换为 v4 快照使用的 `relativePath`。
pub fn rewrite_ref_images_for_v4(clean_lib: &mut Value, media_blobs: &[PackedMediaBlob]) {
    for collection in ["characters", "scenes", "props"] {
        let Some(items) = clean_lib.get_mut(collection).and_then(Value::as_array_mut) else { continue };
        for item in items {
            let aid = item.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let media = media_blobs.iter().find(|blob| blob.media_id == format!("media-img-{aid}"));
            if let Some((media, img)) = media.zip(item.pointer_mut("/referenceImages/0").and_then(Value::as_object_mut)) {
                img.remove("imageUrl");
                img.insert("relativePath".into(), json!(media.rel_media_path));
            }
        }
    }
}

/// 用已绑定的参考定妆图回填「00 · 全剧资产定妆与音色总览」画布中对应的基础定妆节点。
pub fn hydrate_setup_nodes_with_images(setup_nodes: &mut [Value], clean_lib: &Value) {
    let mut img_by_asset: HashMap<&str, &str> = HashMap::new();
    for collection in ["characters", "scenes", "props"] {
        let Some(items) = clean_lib.get(collection).and_then(Value::as_array) else { continue };
        for item in items {
            let Some(aid) = item.get("id").and_then(Value::as_str) else { continue };
            if let Some(rel) = item.pointer("/referenceImages/0/relativePath").and_then(Value::as_str) {
                if !rel.is_empty() {
                    img_by_asset.insert(aid, rel);
                }
            }
        }
    }
    if img_by_asset.is_empty() {
        return;
    }
    for node in setup_nodes.iter_mut() {
        let nid = node.get("id").and_then(Value::as_str).unwrap_or("");
        let lookup_aid: Option<String> = if let Some(rest) = nid.strip_prefix("node-setup-scenevar-") {
            rest.rsplit_once('-').map(|(sid, idx)| format!("{sid}__state-{idx}"))
        } else if let Some(rest) = nid.strip_prefix("node-setup-outfit-") {
            rest.rsplit_once('-').map(|(cid, idx)| format!("{cid}__outfit-{idx}"))
        } else if nid.starts_with("node-setup-char-")
            || (nid.starts_with("node-setup-scene-") && !nid.starts_with("node-setup-scene-rev-"))
            || nid.starts_with("node-setup-prop-")
        {
            node.pointer("/data/dramaAssetId").and_then(Value::as_str).map(String::from)
        } else {
            None
        };
        let Some(aid) = lookup_aid else { continue };
        let Some(&rel) = img_by_asset.get(aid.as_str()) else { continue };
        if let Some(data) = node.get_mut("data").and_then(Value::as_object_mut) {
            data.insert("status".into(), json!("success"));
            data.insert("storageRootRef".into(), json!("shared"));
            data.insert("relativePath".into(), json!(rel));
            data.insert("imageUrl".into(), json!(rel));
            data.insert("output".into(), json!(rel));
            data.insert("sourceUrl".into(), json!(rel));
            data.insert("thumbnailUrl".into(), json!(rel));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::files::archive_setup_canvas::build_full_asset_setup_canvas;
    use serde_json::json;

    #[test]
    fn test_setup_canvas_skips_reverse_angle_by_default_and_respects_opt_in() {
        let styled = json!({
            "scene_sheets": [
                {
                    "asset_id": "scene-001", "name": "凶宅客厅",
                    "four_view_prompt": "四视图主设定", "reverse_angle_prompt": "180度反打空镜"
                },
                {
                    "asset_id": "scene-002", "name": "走廊尽头",
                    "four_view_prompt": "四视图主设定", "reverse_angle_prompt": "180度反打空镜",
                    "include_reverse_angle_sheet": true
                }
            ]
        });
        let (nodes, _, _) = build_full_asset_setup_canvas(&styled, &json!({}), &[]);
        let ids: Vec<&str> = nodes.iter().filter_map(|n| n.get("id").and_then(|v| v.as_str())).collect();
        assert!(ids.contains(&"node-setup-scene-001"));
        assert!(!ids.contains(&"node-setup-scene-rev-001"));
        assert!(ids.contains(&"node-setup-scene-002"));
        assert!(ids.contains(&"node-setup-scene-rev-002"));
    }

    #[test]
    fn test_parent_scene_dag_sanitization_order_and_relation_prompts() {
        use crate::drama::normalizer::sanitize_scene_parent_links;
        let mut scenes = vec![
            json!({"asset_id": "scene-006", "name": "反锁房间门口", "parent_scene_id": "scene-005", "parent_scene_relation": "sub_area", "four_view_prompt": "门口四视图"}),
            json!({"asset_id": "scene-005", "name": "凶宅走廊", "parent_scene_id": "scene-001", "parent_scene_relation": "adjacent", "four_view_prompt": "走廊四视图"}),
            json!({"asset_id": "scene-001", "name": "凶宅客厅", "four_view_prompt": "客厅四视图"}),
            json!({"asset_id": "scene-bad", "name": "坏环", "parent_scene_id": "scene-bad", "four_view_prompt": "自指"}),
        ];
        sanitize_scene_parent_links(&mut scenes);
        assert!(scenes[3].get("parent_scene_id").is_none());

        let styled = json!({ "scene_sheets": scenes });
        let (nodes, _, _) = build_full_asset_setup_canvas(&styled, &json!({}), &[]);
        let scene_nodes: Vec<&serde_json::Value> = nodes.iter().filter(|n| n["id"].as_str().is_some_and(|s| s.starts_with("node-setup-scene-"))).collect();
        // 拓扑排序：Depth 0 (scene-001, scene-bad) 必须排在 Depth 1 (scene-005) 之前，Depth 1 排在 Depth 2 (scene-006) 之前
        let pos = |aid: &str| scene_nodes.iter().position(|n| n["data"]["dramaAssetId"] == aid).unwrap();
        assert!(pos("scene-001") < pos("scene-005"));
        assert!(pos("scene-005") < pos("scene-006"));
        let p_corridor = scene_nodes[pos("scene-005")]["data"]["prompt"].as_str().unwrap();
        let p_door = scene_nodes[pos("scene-006")]["data"]["prompt"].as_str().unwrap();
        assert!(p_corridor.contains("【同屋风格材质参考】") && p_corridor.contains("@drama{scene-001:凶宅客厅}") && p_corridor.contains("绝不搬入母场景家具"));
        assert!(p_door.contains("【局部母场景延续参考】") && p_door.contains("@drama{scene-005:凶宅走廊}") && p_door.contains("仅聚焦本局部区域"));
    }
}
