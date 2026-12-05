//! 维护 v4 导出中可跨版本复用的对象身份和生成时间。

use std::collections::HashMap;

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
                for (field, child_kind) in [("actions", "action"), ("voiceClips", "voiceClip")] {
                    if let Some(children) = asset.get_mut(field).and_then(Value::as_array_mut) {
                        for child in children {
                            stabilize_object_times(child, child_kind, &prior, self.content_time);
                        }
                    }
                }
            }
        }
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
