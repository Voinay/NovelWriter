//! 角色 / 场景 / 道具本地参考定妆图绑定与总览画布节点回填。
//!
//! 扫描 `projects/<slug>/drama/reference_images/<asset_id>.{png,jpg,jpeg,webp}`，
//! 同时写入：
//! 1. `DramaAssetLibrary` 的 `referenceImages` 与 `primaryReferenceImageId`（全剧任意分集 `@角色` 直接带图引用）；
//! 2. `00 · 全剧资产定妆与音色总览` 画布对应基础定妆节点（免重复生图、保证全剧一致）。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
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
        let is_base_setup = nid.starts_with("node-setup-char-")
            || (nid.starts_with("node-setup-scene-") && !nid.starts_with("node-setup-scene-rev-"))
            || nid.starts_with("node-setup-prop-");
        if !is_base_setup {
            continue;
        }
        let Some(aid) = node.pointer("/data/dramaAssetId").and_then(Value::as_str) else { continue };
        let Some(&rel) = img_by_asset.get(aid) else { continue };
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
