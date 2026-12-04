//! AI-Canvas `formatVersion: 4` (`Canonical v2` / `Bundle v2`) 规范快照与确定性哈希引擎。
//!
//! 1:1 复刻 `AI-Canvas-tauri` 的 `serializeProjectExchangeValue`、`buildProjectExchangeSnapshotV2`
//! 与 `createProjectExchangeRevisionV2`，确保接收端 `projected === snapshot` 恒成立。

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

use crate::files::archive_v4_refs::populate_snapshot_references_v2;

/// 逻辑文件映射项（对应 `ProjectArchiveFileV4`）。
#[derive(Debug, Clone)]
pub struct V4FileEntry {
    pub id: String,
    pub root_ref: String,
    pub relative_path: String,
    pub media_id: String,
}

/// 按 UTF-16 code unit 字典序比较字符串（严格等价于 JavaScript `<` / `>`）。
pub fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// 构造实体唯一排序键 `JSON.stringify([kind, scopeId, id])`。
pub fn entity_key(kind: &str, scope_id: &str, id: &str) -> String {
    serialize_exchange_value(&json!([kind, scope_id, id]))
}

/// 严格等价于 V8 `serializeProjectExchangeValue`（键按 UTF-16 字典序排列、整数无 `.0` 小数尾缀）。
pub fn serialize_exchange_value(val: &Value) -> String {
    match val {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_991.0 {
                    (f as i64).to_string()
                } else {
                    serde_json::to_string(n).unwrap_or_else(|_| "0".into())
                }
            } else {
                "0".into()
            }
        }
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(serialize_exchange_value).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| cmp_utf16(a, b));
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    let ks = serde_json::to_string(k).unwrap_or_default();
                    format!("{ks}:{}", serialize_exchange_value(&map[k]))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

/// 计算 `serialize_exchange_value` UTF-8 字节的 64 位小写 SHA-256。
pub fn hash_exchange_value(val: &Value) -> String {
    let serialized = serialize_exchange_value(val);
    format!("{:x}", Sha256::digest(serialized.as_bytes()))
}

fn clean_value(
    val: &Value,
    root_ref: &str,
    field: &str,
    path_lookup: &HashMap<(String, String), String>,
) -> Value {
    match val {
        Value::String(s) => {
            if matches!(field, "relativePath" | "imageRelativePath" | "directorCaptureRelativePaths") {
                if s.is_empty() {
                    return Value::String(String::new());
                }
                if let Some(fid) = path_lookup.get(&(root_ref.to_string(), s.to_lowercase())) {
                    return Value::String(format!("exchange-file:{fid}"));
                }
            }
            Value::String(s.clone())
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|it| clean_value(it, root_ref, field, path_lookup)).collect()),
        Value::Object(map) => {
            let bound = map.get("storageRootRef").and_then(Value::as_str).unwrap_or(root_ref);
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), clean_value(v, bound, k, path_lookup));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn add_entity_recursive(
    entities: &mut Vec<Value>,
    kind: &str,
    scope_id: &str,
    source_obj: &Map<String, Value>,
    root_ref: &str,
    path_lookup: &HashMap<(String, String), String>,
) -> String {
    let id = source_obj.get("id").and_then(Value::as_str).unwrap_or("id").to_string();
    let mut data_val = clean_value(&Value::Object(source_obj.clone()), root_ref, "", path_lookup);
    let data = data_val.as_object_mut().expect("object");
    data.remove("id");

    let collections = [
        ("referenceImages", "referenceImage"),
        ("voiceClips", "voiceClip"),
        ("actions", "action"),
        ("media", "actionMedia"),
        ("shotlistRows", "shot"),
    ];
    for (field, child_kind) in collections {
        if let Some(Value::Array(raw_children)) = source_obj.get(field) {
            let mut ids = Vec::new();
            for child in raw_children {
                if let Some(c_obj) = child.as_object() {
                    ids.push(Value::String(add_entity_recursive(
                        entities, child_kind, scope_id, c_obj, root_ref, path_lookup,
                    )));
                }
            }
            data.insert(format!("{field}Ids"), Value::Array(ids));
            data.remove(field);
        }
    }

    if kind == "node" {
        if let Some(raw_rows) = source_obj.get("data").and_then(|d| d.get("shotlistRows")).and_then(Value::as_array) {
            let mut ids = Vec::new();
            for row in raw_rows {
                if let Some(r_obj) = row.as_object() {
                    ids.push(Value::String(add_entity_recursive(
                        entities, "shot", scope_id, r_obj, root_ref, path_lookup,
                    )));
                }
            }
            data.insert("shotlistRowsIds".into(), Value::Array(ids));
            if let Some(inner) = data.get_mut("data").and_then(Value::as_object_mut) {
                inner.remove("shotlistRows");
            }
        }
    }

    entities.push(json!({
        "kind": kind,
        "scopeId": scope_id,
        "id": id,
        "data": Value::Object(data.clone()),
        "references": []
    }));
    id
}

/// 组装 `ProjectExchangeSnapshotV2` 并生成签名后的 `ProjectExchangeBundleV2`。
#[allow(clippy::too_many_arguments)]
pub fn build_exchange_bundle_v2(
    package_id: &str,
    lineage_id: &str,
    project: &Value,
    episodes: &[Value],
    canvases: &[Value],
    contents: &Value,
    mut media: Vec<Value>,
    files: &[V4FileEntry],
) -> Value {
    let root = project.get("id").and_then(Value::as_str).unwrap_or("project").to_string();
    let default_root = "shared";
    let mut path_lookup = HashMap::new();
    for f in files {
        path_lookup.insert((f.root_ref.clone(), f.relative_path.to_lowercase()), f.id.clone());
    }

    let mut entities: Vec<Value> = Vec::new();
    let mut proj_data = clean_value(project, default_root, "", &path_lookup);
    let proj_map = proj_data.as_object_mut().expect("proj map");
    proj_map.remove("id");

    let raw_proj_content = contents.pointer("/project/data").cloned().unwrap_or_else(|| json!({}));
    let mut clean_proj_content = clean_value(&raw_proj_content, default_root, "", &path_lookup);
    if let Some(drama_obj) = raw_proj_content.get("dramaAssets").and_then(Value::as_object) {
        for (field, kind) in [("characters", "character"), ("scenes", "scene"), ("props", "prop")] {
            let mut ids = Vec::new();
            if let Some(arr) = drama_obj.get(field).and_then(Value::as_array) {
                for asset in arr {
                    if let Some(a_obj) = asset.as_object() {
                        ids.push(Value::String(add_entity_recursive(
                            &mut entities, kind, &root, a_obj, default_root, &path_lookup,
                        )));
                    }
                }
            }
            proj_map.insert(format!("{field}Ids"), Value::Array(ids));
            if let Some(cd) = clean_proj_content.get_mut("dramaAssets").and_then(Value::as_object_mut) {
                cd.remove(field);
            }
        }
    }
    proj_map.insert("content".into(), clean_proj_content);
    entities.push(json!({"kind": "project", "scopeId": root, "id": root, "data": proj_data, "references": []}));

    let ep_contents: HashMap<String, Value> = contents
        .get("episodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|it| Some((it.get("episodeId")?.as_str()?.to_string(), it.get("data")?.clone())))
                .collect()
        })
        .unwrap_or_default();

    for ep in episodes {
        let ep_id = ep.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let ep_c = ep_contents.get(&ep_id).cloned().unwrap_or_else(|| json!({}));
        let c_root = ep_c.get("storageRootRef").and_then(Value::as_str).unwrap_or(default_root);
        let mut d = clean_value(ep, c_root, "", &path_lookup);
        if let Some(dm) = d.as_object_mut() {
            dm.remove("id");
            dm.insert("content".into(), clean_value(&ep_c, c_root, "", &path_lookup));
        }
        entities.push(json!({"kind": "episode", "scopeId": root, "id": ep_id, "data": d, "references": []}));
    }

    for cv in canvases {
        let cv_id = cv.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let s_root = cv.get("storageRootRef").and_then(Value::as_str).unwrap_or(default_root);
        let mut cm = Map::new();
        cm.insert("projectId".into(), json!(root));
        cm.insert("episodeId".into(), cv.get("episodeId").cloned().unwrap_or(Value::Null));
        cm.insert("storageRootRef".into(), json!(s_root));
        cm.insert("revisionScope".into(), json!(cv.get("revisionScope").and_then(Value::as_str).unwrap_or("project")));
        for (field, kind) in [("nodes", "node"), ("edges", "edge"), ("groups", "group")] {
            let mut ids = Vec::new();
            if let Some(arr) = cv.get(field).and_then(Value::as_array) {
                for item in arr {
                    if let Some(i_obj) = item.as_object() {
                        ids.push(Value::String(add_entity_recursive(&mut entities, kind, &cv_id, i_obj, s_root, &path_lookup)));
                    }
                }
            }
            cm.insert(format!("{field}Ids"), Value::Array(ids));
        }
        entities.push(json!({"kind": "canvas", "scopeId": root, "id": cv_id, "data": Value::Object(cm), "references": []}));
    }

    for f in files {
        let fname = f.relative_path.rsplit('/').next().unwrap_or(&f.relative_path);
        entities.push(json!({
            "kind": "file", "scopeId": root, "id": f.id,
            "data": {"mediaId": f.media_id, "name": fname, "rootRef": f.root_ref, "relativePath": f.relative_path},
            "references": []
        }));
    }

    populate_snapshot_references_v2(&mut entities, &root);

    entities.sort_by(|a, b| {
        cmp_utf16(
            &entity_key(a["kind"].as_str().unwrap(), a["scopeId"].as_str().unwrap(), a["id"].as_str().unwrap()),
            &entity_key(b["kind"].as_str().unwrap(), b["scopeId"].as_str().unwrap(), b["id"].as_str().unwrap()),
        )
    });
    media.sort_by(|a, b| cmp_utf16(a["id"].as_str().unwrap_or(""), b["id"].as_str().unwrap_or("")));

    let snapshot = json!({
        "format": "ai-canvas-project-snapshot",
        "canonicalVersion": 2,
        "lineageId": lineage_id,
        "rootProjectId": root,
        "complete": true,
        "entities": entities,
        "media": media,
        "historicalTargets": []
    });
    let content_digest = hash_exchange_value(&snapshot);
    let header_body = json!({
        "canonicalVersion": 2,
        "lineageId": lineage_id,
        "contentDigest": content_digest,
        "parents": [],
        "adapterVersion": "project-model-1"
    });
    let revision_id = hash_exchange_value(&header_body);
    let revision = json!({
        "canonicalVersion": 2,
        "lineageId": lineage_id,
        "revisionId": revision_id,
        "contentDigest": content_digest,
        "parents": [],
        "adapterVersion": "project-model-1",
        "snapshot": snapshot
    });
    let mut physical_media = HashSet::new();
    let bundle_files: Vec<Value> = files
        .iter()
        .filter(|file| physical_media.insert(file.media_id.as_str()))
        .map(|f| json!({"mediaId": f.media_id, "archivePath": format!("assets/{}", f.relative_path)}))
        .collect();

    json!({
        "format": "ai-canvas-project-exchange",
        "version": 2,
        "packageId": package_id,
        "lineageId": lineage_id,
        "head": { "canonicalVersion": 2, "revisionId": revision_id },
        "revisions": [revision],
        "ancestors": [],
        "files": bundle_files
    })
}
