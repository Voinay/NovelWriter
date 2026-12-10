//! 维护 v4 导出中可跨版本复用的对象身份和生成时间。

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

/// 项目级导出身份与上一次已发布的交换记录。
pub(in crate::files) struct V4ExportContext<'a> {
    pub project_id: &'a str,
    pub lineage_id: &'a str,
    pub content_time: u64,
    pub previous_exchange: Option<&'a Value>,
}

impl V4ExportContext<'_> {
    fn previous_entities(&self) -> &[Value] {
        let Some(exchange) = self.previous_exchange else { return &[] };
        let head = &exchange["head"]["revisionId"];
        exchange["revisions"].as_array().and_then(|revisions| {
            revisions.iter().find(|revision| revision["revisionId"] == *head)
        }).and_then(|revision| revision["snapshot"]["entities"].as_array())
            .map(Vec::as_slice).unwrap_or_default()
    }

    /// 继续使用历史逻辑文件 ID，使前面文件的插入或移除不会改变现有引用。
    pub(super) fn previous_file_ids(&self) -> HashMap<&str, &str> {
        self.previous_entities().iter()
            .filter(|entity| entity["kind"] == "file" && entity["data"]["rootRef"] == "shared")
            .filter_map(|entity| Some((entity["data"]["relativePath"].as_str()?, entity["id"].as_str()?)))
            .collect()
    }

    /// 兼容早期已发布版本：若历史快照中 `canvas-ep-001` 曾包含旧版定妆/换装节点
    /// (`node-ep1-cast-setup-*` / `node-ep1-outfit-*`)，按原始顺序完整还原，
    /// 避免已导入 AI-Canvas 的旧项目在三方合并时因用户在旧节点上已生图而触发 `incomplete_members` 冲突或丢失图片。
    pub(super) fn preserved_legacy_ep1_nodes(&self) -> Vec<Value> {
        let Some(revisions) = self.previous_exchange.and_then(|ex| ex["revisions"].as_array()) else {
            return Vec::new();
        };
        for revision in revisions {
            let Some(entities) = revision.pointer("/snapshot/entities").and_then(Value::as_array) else {
                continue;
            };
            let legacy_ids: Vec<&str> = entities
                .iter()
                .find(|e| e["kind"] == "canvas" && e["id"] == "canvas-ep-001")
                .and_then(|c| c.pointer("/data/nodesIds").and_then(Value::as_array))
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter(|id| id.starts_with("node-ep1-cast-setup-") || id.starts_with("node-ep1-outfit-"))
                        .collect()
                })
                .unwrap_or_default();
            if legacy_ids.is_empty() {
                continue;
            }
            let by_id: HashMap<&str, &Value> = entities
                .iter()
                .filter(|e| e["kind"] == "node" && e["scopeId"] == "canvas-ep-001")
                .filter_map(|e| Some((e["id"].as_str()?, e)))
                .collect();
            let mut restored = Vec::with_capacity(legacy_ids.len());
            for id in legacy_ids {
                if let Some(mut obj) = by_id.get(id).and_then(|e| e["data"].as_object()).cloned() {
                    obj.insert("id".into(), Value::String(id.to_string()));
                    restored.push(Value::Object(obj));
                }
            }
            if !restored.is_empty() {
                return restored;
            }
        }
        Vec::new()
    }

    /// 稳定 `canvas-setup-000` 已有节点的 `position` 与 `displayId`：
    /// 按历史最早出现版本锁定已有节点的坐标和编号，防止中途新增变体/道具/BGM 节点时
    /// 级联偏移后续已落盘的音频/图片节点（避免触发 AI-Canvas 本机字段保护拦截）。
    /// 新增节点统一追加排布在画布底部安全区，并分配不冲突的新 `displayId`。
    pub(super) fn stabilize_setup_canvas_layout(&self, setup_nodes: &mut [Value]) {
        let Some(revisions) = self.previous_exchange.and_then(|ex| ex["revisions"].as_array()) else {
            return;
        };
        let mut locked_pos: HashMap<String, Value> = HashMap::new();
        let mut locked_disp: HashMap<String, u64> = HashMap::new();
        let mut used_disp: HashSet<u64> = HashSet::new();
        let mut max_y: i64 = 80;
        let mut max_disp: u64 = 10;

        // 从最旧快照向最新快照扫描：每个节点首次落盘时的坐标与编号作为稳定锚点
        for revision in revisions.iter().rev() {
            let Some(entities) = revision.pointer("/snapshot/entities").and_then(Value::as_array) else {
                continue;
            };
            for entity in entities {
                if entity["kind"] != "node" || entity["scopeId"] != "canvas-setup-000" {
                    continue;
                }
                let Some(id) = entity["id"].as_str() else { continue };
                if locked_pos.contains_key(id) {
                    continue;
                }
                let Some(pos) = entity.pointer("/data/position") else { continue };
                let Some(disp) = entity.pointer("/data/data/displayId").and_then(Value::as_u64) else {
                    continue;
                };
                if used_disp.contains(&disp) {
                    continue;
                }
                let y = pos.get("y").and_then(Value::as_i64).unwrap_or(0);
                let h = entity.pointer("/data/data/nodeHeight").and_then(Value::as_i64).unwrap_or(320);
                max_y = max_y.max(y + h);
                max_disp = max_disp.max(disp);
                used_disp.insert(disp);
                locked_disp.insert(id.to_string(), disp);
                locked_pos.insert(id.to_string(), pos.clone());
            }
        }
        if locked_pos.is_empty() {
            return;
        }

        let mut extra_idx: i64 = 0;
        let overflow_y = max_y + 120;
        for node in setup_nodes.iter_mut() {
            let Some(id) = node.get("id").and_then(Value::as_str).map(String::from) else { continue };
            if let (Some(pos), Some(&disp)) = (locked_pos.get(&id), locked_disp.get(&id)) {
                node["position"] = pos.clone();
                if let Some(data) = node.get_mut("data").and_then(Value::as_object_mut) {
                    data.insert("displayId".into(), json!(disp));
                }
            } else {
                max_disp += 1;
                let col = extra_idx % 8;
                let row = extra_idx / 8;
                node["position"] = json!({ "x": 80 + col * 410, "y": overflow_y + row * 340 });
                if let Some(data) = node.get_mut("data").and_then(Value::as_object_mut) {
                    data.insert("displayId".into(), json!(max_disp));
                }
                extra_idx += 1;
            }
        }
    }

    /// 导出时间只写入清单。资产的合成时间在导出之间保持稳定。
    pub(super) fn stabilize_asset_times(&self, library: &mut Value) {
        let prior: HashMap<_, _> = self.previous_entities().iter().filter_map(|entity| {
            Some(((entity["kind"].as_str()?, entity["id"].as_str()?), &entity["data"]))
        }).collect();
        if let Some(last_extract) = library.get_mut("lastExtract").and_then(Value::as_object_mut) {
            let at = prior.get(&("project", self.project_id))
                .and_then(|data| data.pointer("/content/dramaAssets/lastExtract/at"))
                .and_then(Value::as_u64).unwrap_or(self.content_time);
            last_extract.insert("at".into(), json!(at));
        }
        for (collection, kind) in [("characters", "character"), ("scenes", "scene"), ("props", "prop")] {
            let Some(assets) = library.get_mut(collection).and_then(Value::as_array_mut) else { continue };
            for asset in assets {
                stabilize_object_times(asset, kind, &prior, self.content_time);
                for (field, child_kind) in [("actions", "action"), ("voiceClips", "voiceClip"), ("referenceImages", "referenceImage")] {
                    if let Some(children) = asset.get_mut(field).and_then(Value::as_array_mut) {
                        for child in children {
                            stabilize_object_times(child, child_kind, &prior, self.content_time);
                        }
                    }
                }
            }
        }
    }

    /// 稳定分集 `assetRoster` 列表项 ID 与历史条目，避免触发 AI-Canvas 本机列表丢失拦截。
    pub(super) fn stabilize_episode_asset_roster(&self, episode_id: &str, roster: &mut Value) {
        super::roster::stabilize_episode_asset_roster(self.previous_exchange, episode_id, roster);
    }
}

fn stabilize_object_times(
    asset: &mut Value,
    kind: &str,
    prior: &HashMap<(&str, &str), &Value>,
    content_time: u64,
) {
    let Some(object) = asset.as_object_mut() else { return };
    let previous = object.get("id").and_then(Value::as_str).and_then(|id| prior.get(&(kind, id)).copied());
    for name in ["createdAt", "updatedAt"] {
        if let Some(value) = object.get_mut(name) {
            *value = json!(previous.and_then(|entity| entity[name].as_u64()).unwrap_or(content_time));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preserved_legacy_ep1_nodes_recovers_from_older_revision_in_order() {
        let exchange = json!({
            "head": { "canonicalVersion": 2, "revisionId": "rev-new" },
            "revisions": [
                {
                    "revisionId": "rev-new",
                    "snapshot": {
                        "entities": [
                            { "kind": "canvas", "id": "canvas-ep-001", "data": { "nodesIds": ["node-ep-001-script-src"] } }
                        ]
                    }
                },
                {
                    "revisionId": "rev-old",
                    "snapshot": {
                        "entities": [
                            {
                                "kind": "canvas",
                                "id": "canvas-ep-001",
                                "data": { "nodesIds": ["node-ep1-cast-setup-02", "node-ep1-outfit-char-001-01", "node-ep-001-script-src"] }
                            },
                            { "kind": "node", "scopeId": "canvas-ep-001", "id": "node-ep1-outfit-char-001-01", "data": { "type": "ai-image", "data": { "label": "换装" } } },
                            { "kind": "node", "scopeId": "canvas-ep-001", "id": "node-ep1-cast-setup-02", "data": { "type": "ai-image", "data": { "label": "定妆2" } } }
                        ]
                    }
                }
            ]
        });
        let ctx = V4ExportContext {
            project_id: "series-demo",
            lineage_id: "lineage-demo",
            content_time: 1000,
            previous_exchange: Some(&exchange),
        };
        let nodes = ctx.preserved_legacy_ep1_nodes();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0]["id"], "node-ep1-cast-setup-02");
        assert_eq!(nodes[1]["id"], "node-ep1-outfit-char-001-01");
        assert_eq!(nodes[0]["data"]["label"], "定妆2");
    }

    #[test]
    fn test_stabilize_setup_canvas_layout_locks_existing_and_appends_new_below() {
        let exchange = json!({
            "head": { "canonicalVersion": 2, "revisionId": "rev-shifted" },
            "revisions": [
                {
                    "revisionId": "rev-shifted",
                    "snapshot": {
                        "entities": [
                            { "kind": "node", "scopeId": "canvas-setup-000", "id": "node-setup-scenevar-01", "data": { "position": { "x": 80, "y": 500 }, "data": { "displayId": 20, "nodeHeight": 240 } } },
                            { "kind": "node", "scopeId": "canvas-setup-000", "id": "node-setup-bgm-01", "data": { "position": { "x": 80, "y": 900 }, "data": { "displayId": 21, "nodeHeight": 150 } } }
                        ]
                    }
                },
                {
                    "revisionId": "rev-original",
                    "snapshot": {
                        "entities": [
                            { "kind": "node", "scopeId": "canvas-setup-000", "id": "node-setup-bgm-01", "data": { "position": { "x": 80, "y": 600 }, "data": { "displayId": 20, "nodeHeight": 150 } } }
                        ]
                    }
                }
            ]
        });
        let ctx = V4ExportContext {
            project_id: "series-demo",
            lineage_id: "lineage-demo",
            content_time: 1000,
            previous_exchange: Some(&exchange),
        };
        let mut nodes = vec![
            json!({ "id": "node-setup-scenevar-01", "position": { "x": 80, "y": 500 }, "data": { "displayId": 20, "nodeHeight": 240 } }),
            json!({ "id": "node-setup-bgm-01", "position": { "x": 80, "y": 900 }, "data": { "displayId": 21, "nodeHeight": 150 } }),
        ];
        ctx.stabilize_setup_canvas_layout(&mut nodes);
        // Existing bgm node snaps back to its original position (600) and displayId (20)
        assert_eq!(nodes[1]["position"]["y"], 600);
        assert_eq!(nodes[1]["data"]["displayId"], 20);
        // New scenevar node is placed cleanly below max_y (600 + 150 + 120 = 870) with displayId 21
        assert_eq!(nodes[0]["position"]["y"], 870);
        assert_eq!(nodes[0]["data"]["displayId"], 21);
    }
}
