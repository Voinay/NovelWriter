//! 稳定分集 `assetRoster` 列表项 ID 与历史条目，防止 AI-Canvas 原地更新时误判列表丢失。
//!
//! `AI-Canvas` 的 `assertNoDroppedFields` 会递归比对发生变更的 `episode.content`：
//! 一旦 `assetRoster.characters / scenes / props` 中某个已落盘条目的 `id` 在新快照中消失，
//! 或该 `id` 曾拥有的字段缺失，合并会直接拒绝并提示「更新可能丢失本机列表数据，未修改项目」。

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

/// 收集可用于导出引用校验的角色、场景和道具。
pub(super) fn collect_valid_asset_ids(drama_lib: &Value) -> HashSet<String> {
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

fn roster_asset_key(item: &Value) -> String {
    item.get("boundDramaAssetId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string()
}

/// 基于历史全部修订稳定分集 `assetRoster`：
/// 1. 已绑定资产沿用最早落盘的稳定 `id`，避免插入新主角/道具时级联错位；
/// 2. 历史上出现过的条目 `id` 若本轮未命中，保留历史条目防止触发 AI-Canvas 列表丢失拦截；
/// 3. 同一 `id` 曾出现过的字段与 `createdAt` 补齐保留，防止触发字段丢失拦截。
pub(super) fn stabilize_episode_asset_roster(
    previous_exchange: Option<&Value>,
    episode_id: &str,
    roster: &mut Value,
) {
    let Some(revisions) = previous_exchange.and_then(|ex| ex["revisions"].as_array()) else {
        return;
    };
    let Some(roster_obj) = roster.as_object_mut() else { return };
    for coll in ["characters", "scenes", "props"] {
        let Some(new_items) = roster_obj.get(coll).and_then(Value::as_array).cloned() else {
            continue;
        };
        let mut hist_order = Vec::<String>::new();
        let mut hist_items = HashMap::<String, Value>::new();
        let mut hist_keys = HashMap::<String, HashMap<String, Value>>::new();
        let mut stable_by_asset = HashMap::<String, String>::new();
        let mut claimed_ids = HashSet::<String>::new();
        let mut used_ids = HashSet::<String>::new();

        for rev in revisions.iter().rev() {
            let Some(arr) = rev
                .pointer("/snapshot/entities")
                .and_then(Value::as_array)
                .and_then(|ents| ents.iter().find(|e| e["kind"] == "episode" && e["id"] == episode_id))
                .and_then(|ep| ep.pointer(&format!("/data/content/assetRoster/{coll}")).and_then(Value::as_array))
            else {
                continue;
            };
            for item in arr {
                let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from) else {
                    continue;
                };
                if used_ids.insert(id.clone()) {
                    hist_order.push(id.clone());
                    hist_items.insert(id.clone(), item.clone());
                }
                if let Some(obj) = item.as_object() {
                    let entry = hist_keys.entry(id.clone()).or_default();
                    for (k, v) in obj {
                        if !v.is_null() {
                            entry.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
                let akey = roster_asset_key(item);
                if !akey.is_empty() && !stable_by_asset.contains_key(&akey) && claimed_ids.insert(id.clone()) {
                    stable_by_asset.insert(akey, id);
                }
            }
        }
        if hist_order.is_empty() {
            continue;
        }

        let mut recyclable: Vec<String> = hist_order.iter().filter(|id| !claimed_ids.contains(*id)).cloned().collect();
        let prefix = hist_order[0]
            .rsplit_once('-')
            .map(|(p, _)| format!("{p}-"))
            .unwrap_or_else(|| format!("{episode_id}-{coll}-"));
        let mut next_seq: u32 = used_ids
            .iter()
            .filter_map(|id| id.rsplit('-').next()?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            + 1;

        let mut placed_by_id = HashMap::<String, Value>::new();
        let mut placed_assets = HashSet::<String>::new();
        let mut extra_order = Vec::<String>::new();

        for mut item in new_items {
            let akey = roster_asset_key(&item);
            if !akey.is_empty() && !placed_assets.insert(akey.clone()) {
                continue;
            }
            let assigned = if let Some(sid) = stable_by_asset.get(&akey).filter(|s| !placed_by_id.contains_key(*s)) {
                sid.clone()
            } else if let Some(rid) = recyclable
                .iter()
                .position(|id| !placed_by_id.contains_key(id))
                .map(|i| recyclable.remove(i))
            {
                rid
            } else {
                let mut cand = format!("{prefix}{next_seq:02}");
                while !used_ids.insert(cand.clone()) || placed_by_id.contains_key(&cand) {
                    next_seq += 1;
                    cand = format!("{prefix}{next_seq:02}");
                }
                next_seq += 1;
                cand
            };
            if let Some(obj) = item.as_object_mut() {
                obj.insert("id".into(), json!(assigned));
                if let Some(keys) = hist_keys.get(&assigned) {
                    if let Some(ct) = keys.get("createdAt") {
                        obj.insert("createdAt".into(), ct.clone());
                    }
                    for (k, v) in keys {
                        if !obj.contains_key(k) {
                            obj.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
            if !hist_items.contains_key(&assigned) {
                extra_order.push(assigned.clone());
            }
            placed_by_id.insert(assigned, item);
        }

        let mut merged = Vec::with_capacity(hist_order.len() + extra_order.len());
        for id in hist_order {
            if let Some(item) = placed_by_id.remove(&id) {
                merged.push(item);
            } else if let Some(mut old_item) = hist_items.remove(&id) {
                if let (Some(obj), Some(keys)) = (old_item.as_object_mut(), hist_keys.get(&id)) {
                    for (k, v) in keys {
                        if !obj.contains_key(k) {
                            obj.insert(k.clone(), v.clone());
                        }
                    }
                }
                merged.push(old_item);
            }
        }
        for id in extra_order {
            if let Some(item) = placed_by_id.remove(&id) {
                merged.push(item);
            }
        }
        roster_obj.insert(coll.into(), Value::Array(merged));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stabilize_episode_asset_roster_preserves_ids_and_prevents_list_drop() {
        let exchange = json!({
            "head": { "canonicalVersion": 2, "revisionId": "rev-1" },
            "revisions": [{
                "revisionId": "rev-1",
                "snapshot": { "entities": [{
                    "kind": "episode", "scopeId": "series-demo", "id": "ep-001",
                    "data": { "content": { "assetRoster": {
                        "characters": [{ "id": "ep01-char-01", "name": "布兰", "boundDramaAssetId": "char-004", "identity": "导师" }],
                        "scenes": [
                            { "id": "ep01-scene-01", "name": "启灵大厅", "boundDramaAssetId": "scene-001" },
                            { "id": "ep01-scene-02", "name": "候试区", "boundDramaAssetId": "scene-003" }
                        ],
                        "props": []
                    } } }
                }] }
            }]
        });
        let mut roster = json!({
            "characters": [
                { "id": "ep01-char-01", "name": "薇薇安·林", "boundDramaAssetId": "char-001" },
                { "id": "ep01-char-02", "name": "布兰", "boundDramaAssetId": "char-004" }
            ],
            "scenes": [{ "id": "ep01-scene-01", "name": "启灵大厅", "boundDramaAssetId": "scene-001" }],
            "props": []
        });
        stabilize_episode_asset_roster(Some(&exchange), "ep-001", &mut roster);
        let chars = roster["characters"].as_array().unwrap();
        assert_eq!(chars[0]["id"], "ep01-char-01");
        assert_eq!(chars[0]["name"], "布兰");
        assert_eq!(chars[0]["identity"], "导师");
        assert_eq!(chars[1]["id"], "ep01-char-02");
        assert_eq!(chars[1]["name"], "薇薇安·林");
        let scenes = roster["scenes"].as_array().unwrap();
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[1]["id"], "ep01-scene-02");
    }

    #[test]
    fn test_stabilize_recovers_after_shifted_intermediate_revision_without_duplicates() {
        let exchange = json!({
            "head": { "canonicalVersion": 2, "revisionId": "rev-shifted" },
            "revisions": [
                {
                    "revisionId": "rev-shifted",
                    "snapshot": { "entities": [{
                        "kind": "episode", "scopeId": "s", "id": "ep-001",
                        "data": { "content": { "assetRoster": {
                            "characters": [
                                { "id": "ep01-char-01", "name": "薇薇安·林", "boundDramaAssetId": "char-001" },
                                { "id": "ep01-char-02", "name": "布兰", "boundDramaAssetId": "char-004" },
                                { "id": "ep01-char-03", "name": "记录员", "boundDramaAssetId": "char-008" },
                                { "id": "ep01-char-04", "name": "维克托", "boundDramaAssetId": "char-009" }
                            ],
                            "scenes": [{ "id": "ep01-scene-01", "name": "启灵大厅", "boundDramaAssetId": "scene-001" }],
                            "props": []
                        } } }
                    }] }
                },
                {
                    "revisionId": "rev-orig",
                    "snapshot": { "entities": [{
                        "kind": "episode", "scopeId": "s", "id": "ep-001",
                        "data": { "content": { "assetRoster": {
                            "characters": [
                                { "id": "ep01-char-01", "name": "布兰", "boundDramaAssetId": "char-004" },
                                { "id": "ep01-char-02", "name": "记录员", "boundDramaAssetId": "char-008" },
                                { "id": "ep01-char-03", "name": "维克托", "boundDramaAssetId": "char-009" }
                            ],
                            "scenes": [
                                { "id": "ep01-scene-01", "name": "启灵大厅", "boundDramaAssetId": "scene-001" },
                                { "id": "ep01-scene-02", "name": "候试区", "boundDramaAssetId": "scene-003" }
                            ],
                            "props": []
                        } } }
                    }] }
                }
            ]
        });
        let mut roster = json!({
            "characters": [
                { "id": "ep01-char-01", "name": "薇薇安·林", "boundDramaAssetId": "char-001" },
                { "id": "ep01-char-02", "name": "布兰", "boundDramaAssetId": "char-004" },
                { "id": "ep01-char-03", "name": "记录员", "boundDramaAssetId": "char-008" },
                { "id": "ep01-char-04", "name": "维克托", "boundDramaAssetId": "char-009" }
            ],
            "scenes": [{ "id": "ep01-scene-01", "name": "启灵大厅", "boundDramaAssetId": "scene-001" }],
            "props": []
        });
        stabilize_episode_asset_roster(Some(&exchange), "ep-001", &mut roster);
        let chars = roster["characters"].as_array().unwrap();
        assert_eq!(chars.len(), 4);
        assert_eq!(chars[0]["id"], "ep01-char-01");
        assert_eq!(chars[0]["name"], "布兰");
        assert_eq!(chars[1]["id"], "ep01-char-02");
        assert_eq!(chars[1]["name"], "记录员");
        assert_eq!(chars[2]["id"], "ep01-char-03");
        assert_eq!(chars[2]["name"], "维克托");
        assert_eq!(chars[3]["id"], "ep01-char-04");
        assert_eq!(chars[3]["name"], "薇薇安·林");
        let scenes = roster["scenes"].as_array().unwrap();
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[1]["id"], "ep01-scene-02");
    }
}
