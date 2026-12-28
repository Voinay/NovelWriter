//! V4 逻辑身份 → 本机身份。只修改协议定义的引用，正文与提示词保持不变。
use super::{array, error, field, AppResult, BuiltV4Package};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::Path};
use uuid::Uuid;

pub(super) struct Bindings {
    ids: HashMap<(String, String), String>,
    identities: Vec<Value>,
    files: Vec<Value>,
    paths: HashMap<String, String>,
}

fn valid_part(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !part.is_empty()
        && !part.ends_with([' ', '.'])
        && !part.starts_with('.')
        && !part.chars().any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}

impl Bindings {
    fn assign(&mut self, kind: &str, source: &str, prefix: &str) -> AppResult<()> {
        let id = format!("{prefix}-{}", Uuid::new_v4());
        if self.ids.insert((kind.into(), source.into()), id.clone()).is_some() {
            return Err(error("逻辑 ID 重复"));
        }
        self.identities
            .push(json!({"kind":kind,"sourceId":source,"localId":id}));
        Ok(())
    }

    pub(super) fn lookup(&self, kind: &str, source: &str) -> AppResult<&str> {
        self.ids
            .get(&(kind.into(), source.into()))
            .map(String::as_str)
            .ok_or_else(|| error(format!("未登记的 {kind} 引用")))
    }

    pub(super) fn build(
        dir: &Path,
        pkg: &BuiltV4Package,
        project: &Value,
        episodes: &[Value],
        canvases: &[Value],
    ) -> AppResult<Self> {
        let mut b = Self {
            ids: HashMap::new(),
            identities: vec![],
            files: vec![],
            paths: HashMap::new(),
        };
        b.assign("project", field(project, "id")?, "p2")?;
        b.assign("storage-root", "shared", "r2")?;
        for e in episodes {
            b.assign("episode", field(e, "id")?, "e2")?;
        }
        for c in canvases {
            b.assign("canvas", field(c, "id")?, "c2")?;
        }
        let bundle = &pkg.exchange;
        let head = array(bundle, "revisions")?
            .iter()
            .find(|r| r["revisionId"] == bundle["head"]["revisionId"])
            .ok_or_else(|| error("缺少当前版本"))?;
        let snapshot = &head["snapshot"];
        if snapshot["rootProjectId"] != project["id"] {
            return Err(error("项目与交换历史不符"));
        }
        let blobs: HashMap<_, _> = pkg.asset_files.iter().map(|(s, p)| (s.as_str(), p)).collect();
        let mut media = HashMap::new();
        for row in array(bundle, "files")? {
            let payload = blobs
                .get(field(row, "archivePath")?)
                .ok_or_else(|| error("缺少归档媒体"))?;
            media.insert(field(row, "mediaId")?, *payload);
        }
        for m in array(snapshot, "media")? {
            let payload = media.get(field(m, "id")?).ok_or_else(|| error("媒体摘要缺少实体"))?;
            if payload.sha256() != m["sha256"] || Some(payload.len()) != m["bytes"].as_u64() {
                return Err(error("媒体摘要不符"));
            }
        }
        let prefix = format!("archive-assets/{}-root-0", Uuid::new_v4());
        for row in array(snapshot, "entities")?.iter().filter(|e| e["kind"] == "file") {
            let d = &row["data"];
            let rel = field(d, "relativePath")?;
            if d["rootRef"] != "shared" || !rel.split('/').all(valid_part) {
                return Err(error("不支持的文件路径或存储根"));
            }
            let path = format!("{prefix}/{rel}");
            if b.paths.insert(rel.into(), path.clone()).is_some() {
                return Err(error("重复的文件路径"));
            }
            let file = dir.join(&path);
            fs::create_dir_all(file.parent().unwrap()).map_err(error)?;
            let source = media
                .get(field(d, "mediaId")?)
                .ok_or_else(|| error("文件缺少可用素材"))?;
            source.write_native(fs::File::create_new(file).map_err(error)?)?;
            b.files.push(
                json!({"id":field(row,"id")?,"rootRef":"shared","relativePath":rel,"localRelativePath":path}),
            );
        }
        Ok(b)
    }

    pub(super) fn exchange(&self, pid: &str, bundle: &Value) -> Value {
        json!({"projectId":pid,"exchange":{"lineageId":bundle["lineageId"],"localHead":bundle["head"],
            "stateVersion":1,"bundle":bundle,"identities":self.identities,"fileBindings":self.files,"published":[]}})
    }

    fn refs(&self, value: &mut Value, key: &str) -> AppResult<()> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.refs(item, key)?;
                }
            }
            Value::Object(m) => {
                for (ref_key, mirrors) in [
                    (
                        "relativePath",
                        &[
                            "imageUrl",
                            "videoUrl",
                            "audioUrl",
                            "thumbnailUrl",
                            "sourceUrl",
                            "url",
                            "output",
                        ][..],
                    ),
                    ("imageRelativePath", &["imageUrl"][..]),
                    ("mattingMaskRelativePath", &["mattingMaskUrl"][..]),
                    ("annotationRelativePath", &["annotationUrl"][..]),
                ] {
                    let Some(path) = m.get(ref_key).and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let mapped = self
                        .paths
                        .get(path)
                        .ok_or_else(|| error(format!("未打包的媒体引用 {path}")))?;
                    let path = path.to_owned();
                    for &name in mirrors {
                        if m.get(name).and_then(Value::as_str) == Some(path.as_str()) {
                            m.insert(name.into(), json!(mapped));
                        }
                    }
                }
                for (k, v) in m.iter_mut() {
                    self.refs(v, k)?;
                }
            }
            Value::String(s) if !s.is_empty() => match key {
                "storageRootRef" | "mattingMaskStorageRootRef" | "annotationStorageRootRef" => {
                    *s = self.lookup("storage-root", s)?.into()
                }
                "relativePath"
                | "imageRelativePath"
                | "mattingMaskRelativePath"
                | "annotationRelativePath"
                | "directorCaptureRelativePaths" => {
                    *s = self.paths.get(s).ok_or_else(|| error("文件未绑定"))?.clone()
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    pub(super) fn remap(
        &self,
        project: &mut Value,
        eps: &mut [Value],
        canvases: &mut [Value],
        contents: &mut Value,
    ) -> AppResult<()> {
        let pid = self.lookup("project", field(project, "id")?)?;
        project["id"] = json!(pid);
        project["storageRootRef"] = json!(self.lookup("storage-root", "shared")?);
        self.refs(&mut project["defaultSettings"], "")?;
        for e in eps {
            e["id"] = json!(self.lookup("episode", field(e, "id")?)?);
            e["projectId"] = json!(pid);
            e["canvasId"] = json!(self.lookup("canvas", field(e, "canvasId")?)?);
            self.refs(e, "")?;
        }
        for c in canvases {
            c["id"] = json!(self.lookup("canvas", field(c, "id")?)?);
            c["projectId"] = json!(pid);
            c["episodeId"] = json!(self.lookup("episode", field(c, "episodeId")?)?);
            self.refs(c, "")?;
        }
        contents["project"]["projectId"] = json!(pid);
        for content in contents["episodes"]
            .as_array_mut()
            .ok_or_else(|| error("缺少分集正文列表"))?
        {
            content["episodeId"] = json!(self.lookup("episode", field(content, "episodeId")?)?);
        }
        self.refs(contents, "")?;
        let graph = &mut contents["project"]["data"]["storyGraph"];
        if graph.is_object() {
            graph["revision"] = json!(0);
            for collection in ["nodes", "edges"] {
                for item in graph[collection].as_array_mut().into_iter().flatten() {
                    for id in item
                        .get_mut("episodeIds")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(s) = id.as_str() {
                            *id = json!(self.lookup("episode", s)?);
                        }
                    }
                    for k in ["fromEpisodeId", "toEpisodeId"] {
                        if let Some(s) = item[k].as_str() {
                            item[k] = json!(self.lookup("episode", s)?);
                        }
                    }
                    for evidence in item
                        .get_mut("evidence")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(s) = evidence["episodeId"].as_str() {
                            evidence["episodeId"] = json!(self.lookup("episode", s)?);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn editor_clips(&self, row: &mut Value) -> AppResult<()> {
        for track in row["tracks"].as_array_mut().ok_or_else(|| error("缺少剪辑轨道"))? {
            for clip in track["clips"].as_array_mut().ok_or_else(|| error("缺少剪辑片段"))? {
                if let Some(rel) = clip["relativePath"].as_str() {
                    let file_id = rel
                        .strip_prefix("exchange-file:")
                        .ok_or_else(|| error("剪辑含无效路径"))?;
                    let binding = self
                        .files
                        .iter()
                        .find(|b| b["id"] == file_id)
                        .ok_or_else(|| error("剪辑缺少素材"))?;
                    clip["relativePath"] = binding["localRelativePath"].clone();
                    if let Some(s) = clip["storageRootRef"].as_str() {
                        clip["storageRootRef"] = json!(self.lookup("storage-root", s)?);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_media_paths_and_bound_mirrors_only() {
        for unsafe_name in [
            "/absolute",
            "../x",
            "a/./c",
            "music\\x",
            "D:/a",
            "nul.mp3",
            "aux",
            "x/.aicanvas/z",
            "a//b",
            "a/.",
        ] {
            assert!(!unsafe_name.split('/').all(valid_part));
        }
        let ids = Bindings {
            ids: HashMap::new(),
            identities: vec![],
            files: vec![],
            paths: HashMap::from([("m/a.wav".into(), "x/m/a.wav".into())]),
        };
        let mut node =
            json!({"relativePath":"m/a.wav","audioUrl":"m/a.wav","output":"独立输出","prompt":"m/a.wav"});
        ids.refs(&mut node, "").unwrap();
        assert_eq!(node["audioUrl"], "x/m/a.wav");
        assert_eq!(node["output"], "独立输出");
        assert_eq!(node["prompt"], "m/a.wav");
        assert!(ids.refs(&mut json!({"relativePath":"missing.png"}), "").is_err());
    }
}
