//! AI-Canvas `Canonical v2` 实体依赖闭包计算器（1:1 复刻 `exchangeReferencesV2`）。
//!
//! 负责为 `project`、`episode`、`canvas`、`node`、`edge`、`shot`、创作资产与文件计算确定性引用列表。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

use crate::files::archive_v4_canonical::{cmp_utf16, entity_key};

fn walk_refs(
    val: &Value,
    key: &str,
    walk_scope: &str,
    root: &str,
    all_nodes_in_scope: &BTreeSet<String>,
    root_assets: &HashMap<String, String>,
    drama_re: &Regex,
    out: &mut BTreeSet<(String, String, String)>,
) {
    match val {
        Value::String(s) => {
            if let Some(fid) = s.strip_prefix("exchange-file:") {
                out.insert(("file".into(), root.into(), fid.into()));
            }
            if matches!(key, "sourceNodeId" | "imageNodeId" | "nodeId" | "targetNodeId")
                && all_nodes_in_scope.contains(s)
            {
                out.insert(("node".into(), walk_scope.into(), s.clone()));
            }
            for caps in drama_re.captures_iter(s) {
                let raw_id = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let before_hash = raw_id.split('#').next().unwrap_or(raw_id);
                let asset_id = before_hash.split('/').next().unwrap_or(before_hash);
                if let Some(akind) = root_assets.get(asset_id) {
                    out.insert((akind.clone(), root.into(), asset_id.to_string()));
                }
            }
        }
        Value::Array(arr) => {
            for it in arr {
                walk_refs(it, key, walk_scope, root, all_nodes_in_scope, root_assets, drama_re, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                walk_refs(v, k, walk_scope, root, all_nodes_in_scope, root_assets, drama_re, out);
            }
        }
        _ => {}
    }
}

/// 为快照内全部实体原地填充规范化排序后的 `references` 数组。
pub fn populate_snapshot_references_v2(entities: &mut [Value], root: &str) {
    let ep_set: BTreeSet<String> = entities
        .iter()
        .filter(|e| e["kind"] == "episode")
        .filter_map(|e| e["id"].as_str().map(String::from))
        .collect();
    let cv_set: BTreeSet<String> = entities
        .iter()
        .filter(|e| e["kind"] == "canvas")
        .filter_map(|e| e["id"].as_str().map(String::from))
        .collect();

    let mut root_assets = HashMap::new();
    let mut nodes_by_scope: HashMap<String, BTreeSet<String>> = HashMap::new();
    for e in entities.iter() {
        let k = e["kind"].as_str().unwrap_or("");
        let id = e["id"].as_str().unwrap_or("");
        let sc = e["scopeId"].as_str().unwrap_or("");
        if matches!(k, "character" | "scene" | "prop") && sc == root {
            root_assets.insert(id.to_string(), k.to_string());
        }
        if k == "node" {
            nodes_by_scope.entry(sc.to_string()).or_default().insert(id.to_string());
        }
    }

    let drama_re = Regex::new(r"@drama\{([^:{}]+):([^}]*)\}").unwrap();
    let empty_nodes = BTreeSet::new();

    for entity in entities.iter_mut() {
        let kind = entity["kind"].as_str().unwrap_or("").to_string();
        if kind == "file" {
            continue;
        }
        let scope_id = entity["scopeId"].as_str().unwrap_or("").to_string();
        let id = entity["id"].as_str().unwrap_or("").to_string();
        let data = entity["data"].clone();

        let mut refs: BTreeSet<(String, String, String)> = BTreeSet::new();
        let mut walk_scope = scope_id.clone();
        let mut walk_data = data.clone();

        if kind == "project" {
            for ep_id in &ep_set {
                refs.insert(("episode".into(), root.to_string(), ep_id.clone()));
            }
            for cv_id in &cv_set {
                refs.insert(("canvas".into(), root.to_string(), cv_id.clone()));
            }
            if let Some(sg) = data.pointer("/content/storyGraph") {
                for arr_key in ["nodes", "edges"] {
                    if let Some(arr) = sg.get(arr_key).and_then(Value::as_array) {
                        for item in arr {
                            if let Some(eids) = item.get("episodeIds").and_then(Value::as_array) {
                                for eid in eids.iter().filter_map(Value::as_str) {
                                    if ep_set.contains(eid) {
                                        refs.insert(("episode".into(), root.to_string(), eid.into()));
                                    }
                                }
                            }
                            if let Some(evs) = item.get("evidence").and_then(Value::as_array) {
                                for ev in evs {
                                    if let Some(eid) = ev.get("episodeId").and_then(Value::as_str) {
                                        if ep_set.contains(eid) {
                                            refs.insert(("episode".into(), root.to_string(), eid.into()));
                                        }
                                    }
                                }
                            }
                            if arr_key == "nodes" {
                                if let (Some(ak), Some(aid)) = (
                                    item.pointer("/asset/kind").and_then(Value::as_str),
                                    item.pointer("/asset/id").and_then(Value::as_str),
                                ) {
                                    if root_assets.get(aid).is_some_and(|k| k == ak) {
                                        refs.insert((ak.into(), root.to_string(), aid.into()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(mut c_no_sg) = data.get("content").cloned() {
                if let Some(cm) = c_no_sg.as_object_mut() {
                    cm.remove("storyGraph");
                }
                walk_refs(&c_no_sg, "", root, root, nodes_by_scope.get(root).unwrap_or(&empty_nodes), &root_assets, &drama_re, &mut refs);
            }
            if let Some(wm) = walk_data.as_object_mut() {
                wm.remove("content");
            }
        } else if kind == "episode" {
            let cid = data.get("canvasId").and_then(Value::as_str).unwrap_or("").to_string();
            refs.insert(("project".into(), root.to_string(), root.to_string()));
            refs.insert(("canvas".into(), root.to_string(), cid.clone()));
            walk_scope = cid;
        } else if kind == "canvas" {
            walk_scope = id.clone();
            refs.insert(("project".into(), root.to_string(), root.to_string()));
            if let Some(eid) = data.get("episodeId").and_then(Value::as_str) {
                refs.insert(("episode".into(), root.to_string(), eid.into()));
            }
        } else if matches!(kind.as_str(), "node" | "edge" | "group" | "shot") {
            refs.insert(("canvas".into(), root.to_string(), scope_id.clone()));
        }

        let scope_nodes = nodes_by_scope.get(&walk_scope).unwrap_or(&empty_nodes);
        walk_refs(&walk_data, "", &walk_scope, root, scope_nodes, &root_assets, &drama_re, &mut refs);

        if kind == "node" {
            if let Some(pid) = data.get("parentId").and_then(Value::as_str) {
                refs.insert(("node".into(), walk_scope.clone(), pid.into()));
            }
        }
        if kind == "edge" {
            for f in ["source", "target"] {
                if let Some(nid) = data.get(f).and_then(Value::as_str) {
                    refs.insert(("node".into(), walk_scope.clone(), nid.into()));
                }
            }
        }
        if kind == "group" {
            if let Some(arr) = data.get("nodeIds").and_then(Value::as_array) {
                for nid in arr.iter().filter_map(Value::as_str) {
                    refs.insert(("node".into(), walk_scope.clone(), nid.into()));
                }
            }
        }
        for (f, ck) in [
            ("referenceImagesIds", "referenceImage"), ("voiceClipsIds", "voiceClip"), ("actionsIds", "action"),
            ("mediaIds", "actionMedia"), ("shotlistRowsIds", "shot"), ("nodesIds", "node"),
            ("edgesIds", "edge"), ("groupsIds", "group"), ("charactersIds", "character"),
            ("scenesIds", "scene"), ("propsIds", "prop"),
        ] {
            if let Some(arr) = data.get(f).and_then(Value::as_array) {
                for cid in arr.iter().filter_map(Value::as_str) {
                    refs.insert((ck.into(), walk_scope.clone(), cid.into()));
                }
            }
        }

        let mut ref_vals: Vec<Value> = refs
            .into_iter()
            .map(|(k, s, rid)| json!({"kind": k, "scopeId": s, "id": rid}))
            .collect();
        ref_vals.sort_by(|a, b| {
            cmp_utf16(
                &entity_key(a["kind"].as_str().unwrap(), a["scopeId"].as_str().unwrap(), a["id"].as_str().unwrap()),
                &entity_key(b["kind"].as_str().unwrap(), b["scopeId"].as_str().unwrap(), b["id"].as_str().unwrap()),
            )
        });
        entity["references"] = Value::Array(ref_vals);
    }
}
