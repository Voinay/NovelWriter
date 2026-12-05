//! Archive-only shot editing for AI Canvas v4 projects without media or optional sidecars.
//! The AI Canvas reader remains responsible for validating the full format.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::{bufread::GzDecoder, write::GzEncoder, Compression};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tar::{Archive, Builder};

use super::archive_assets::append_tar_bytes;
use super::archive_v4_canonical::{build_exchange_bundle_v2, hash_exchange_value, serialize_exchange_value};
use crate::response::{AppError, AppResult};

const ENTRIES: [&str; 6] = ["manifest.json", "project.json", "episodes.json", "canvases.json", "contents.json", "exchange.json"];
const MAX_COMPRESSED: usize = 8 * 1024 * 1024;
const MAX_DECODED: usize = 16 * 1024 * 1024;
const MAX_REVISIONS: usize = 256;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotDurationReceipt {
    pub package_id: String,
    pub base_revision_id: String,
    pub revision_id: String,
    pub canvas_id: String,
    pub shotlist_id: String,
    pub shot_id: String,
    pub seconds: f64,
}

fn read_archive(path: &Path) -> AppResult<(Vec<u8>, BTreeMap<&'static str, Vec<u8>>)> {
    let file = File::open(path).map_err(|err| AppError::io(err.to_string()))?;
    if !file.metadata().map_err(|err| AppError::io(err.to_string()))?.is_file() {
        return Err(AppError::invalid("输入须为普通归档文件"));
    }
    let mut compressed = Vec::new();
    file.take((MAX_COMPRESSED + 1) as u64).read_to_end(&mut compressed)
        .map_err(|err| AppError::io(err.to_string()))?;
    if compressed.len() > MAX_COMPRESSED {
        return Err(AppError::archive("压缩归档超过 8 MiB"));
    }
    let mut decoded = Vec::new();
    let mut decoder = GzDecoder::new(Cursor::new(compressed.as_slice()));
    (&mut decoder).take((MAX_DECODED + 1) as u64).read_to_end(&mut decoded)
        .map_err(|_| AppError::archive("gzip 数据损坏"))?;
    if decoded.len() > MAX_DECODED || decoder.into_inner().position() != compressed.len() as u64 {
        return Err(AppError::archive("解压超过 16 MiB 或 gzip 包含附加数据"));
    }
    let mut entries = BTreeMap::new();
    let mut archive = Archive::new(Cursor::new(decoded.as_slice()));
    for item in archive.entries().map_err(|_| AppError::archive("tar 数据损坏"))?.raw(true) {
        let mut item = item.map_err(|_| AppError::archive("tar 条目损坏"))?;
        let name = ENTRIES.iter().copied().find(|name| item.path_bytes().as_ref() == name.as_bytes())
            .ok_or_else(|| AppError::archive("只接受无媒体且恰有六个必需 JSON 条目的归档"))?;
        if !item.header().entry_type().is_file() || entries.contains_key(name) {
            return Err(AppError::archive("归档条目重复或不是普通文件"));
        }
        let mut bytes = Vec::new();
        item.read_to_end(&mut bytes).map_err(|_| AppError::archive("tar 正文不完整"))?;
        entries.insert(name, bytes);
    }
    if entries.len() != ENTRIES.len() || decoded[archive.into_inner().position() as usize..].iter().any(|&byte| byte != 0) {
        return Err(AppError::archive("归档条目缺失或包含附加数据"));
    }
    Ok((compressed, entries))
}

fn parse(entries: &BTreeMap<&str, Vec<u8>>, name: &str) -> AppResult<Value> {
    serde_json::from_slice(&entries[name]).map_err(|_| AppError::archive(format!("{name} 不是有效的 JSON 正文")))
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_id(id: &str) -> bool {
    id.len() <= 128 && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn valid_digest(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn field<'a>(object: &'a Value, name: &str) -> AppResult<&'a str> {
    object[name].as_str().filter(|value| valid_id(value)).ok_or_else(|| AppError::archive(format!("{name} 无效")))
}

fn list<'a>(object: &'a Value, name: &str) -> AppResult<&'a [Value]> {
    object[name].as_array().map(Vec::as_slice).ok_or_else(|| AppError::archive(format!("{name} 无效")))
}

fn has_only_keys(object: &Value, allowed: &[&str]) -> bool {
    object.as_object().is_some_and(|fields| fields.keys().all(|name| allowed.contains(&name.as_str())))
}

fn verify_manifest(manifest: &Value, entries: &BTreeMap<&str, Vec<u8>>) -> AppResult<()> {
    let mut seen = BTreeSet::new();
    let rows = list(manifest, "entries")?;
    if !has_only_keys(manifest, &["formatVersion", "packageId", "exportedAt", "appVersion", "projectId",
        "projectName", "projectKind", "episodeCount", "canvasCount", "entries"])
        || manifest["formatVersion"] != 4 || manifest["exportedAt"].as_u64().is_none() || rows.len() != ENTRIES.len() - 1 {
        return Err(AppError::archive("清单不是受支持的 v4 格式"));
    }
    for row in rows {
        let path = row["path"].as_str().filter(|name| *name != "manifest.json")
            .ok_or_else(|| AppError::archive("清单条目路径无效"))?;
        let bytes = entries.get(path).ok_or_else(|| AppError::archive("清单条目缺失"))?;
        if !has_only_keys(row, &["path", "bytes", "sha256"]) || !seen.insert(path)
            || row["bytes"].as_u64() != Some(bytes.len() as u64) || row["sha256"] != sha256(bytes) {
            return Err(AppError::archive("正文大小或摘要不符，或清单条目重复"));
        }
    }
    Ok(())
}

fn revision_ref(reference: &Value) -> AppResult<&str> {
    let id = field(reference, "revisionId")?;
    if reference["canonicalVersion"] != 2 || !valid_digest(id) || reference.as_object().map_or(0, |obj| obj.len()) != 2 {
        return Err(AppError::archive("修订引用无效，或不是规范 v2"));
    }
    Ok(id)
}

fn visit<'a>(
    id: &'a str, graph: &BTreeMap<&'a str, Vec<&'a str>>, visited: &mut BTreeSet<&'a str>, active: &mut BTreeSet<&'a str>,
) -> AppResult<()> {
    if visited.contains(id) {
        return Ok(());
    }
    let parents = graph.get(id).ok_or_else(|| AppError::archive("共同历史缺少父修订"))?;
    if !active.insert(id) {
        return Err(AppError::archive("修订历史包含循环"));
    }
    for parent in parents {
        visit(parent, graph, visited, active)?;
    }
    active.remove(id);
    visited.insert(id);
    Ok(())
}

fn verify_exchange(exchange: &Value, expected_head: &str, root: &str) -> AppResult<usize> {
    let lineage = field(exchange, "lineageId")?;
    let revisions = list(exchange, "revisions")?;
    let ancestors = list(exchange, "ancestors")?;
    if !has_only_keys(exchange, &["format", "version", "packageId", "lineageId", "head", "revisions", "ancestors", "historyBoundary", "files"])
        || exchange["format"] != "ai-canvas-project-exchange" || exchange["version"] != 2
        || !list(exchange, "files")?.is_empty()
        || exchange.get("historyBoundary").is_some_and(|boundary| !boundary.as_array().is_some_and(Vec::is_empty))
        || revisions.is_empty() || revisions.len() + ancestors.len() >= MAX_REVISIONS {
        return Err(AppError::archive("只接受无媒体、未裁剪且可追加修订的 Exchange v2 历史"));
    }
    if revision_ref(&exchange["head"])? != expected_head {
        return Err(AppError::invalid("当前 head 与预期修订不符"));
    }
    let mut graph = BTreeMap::new();
    for (entry, full) in revisions.iter().map(|item| (item, true)).chain(ancestors.iter().map(|item| (item, false))) {
        let id = field(entry, "revisionId")?;
        let digest = field(entry, "contentDigest")?;
        let parents = list(entry, "parents")?.iter().map(revision_ref).collect::<AppResult<Vec<_>>>()?;
        if !has_only_keys(entry, &["canonicalVersion", "lineageId", "revisionId", "contentDigest", "parents", "adapterVersion", "snapshot"])
            || entry["canonicalVersion"] != 2 || entry["lineageId"] != lineage || entry["adapterVersion"] != "project-model-1"
            || !valid_digest(digest) || !valid_digest(id) || parents.len() > 2
            || parents.windows(2).any(|pair| pair[0] >= pair[1]) || graph.insert(id, parents).is_some() {
            return Err(AppError::archive("修订元数据、父版本顺序或身份无效"));
        }
        let header = json!({"canonicalVersion": 2, "lineageId": lineage, "contentDigest": digest,
            "parents": entry["parents"], "adapterVersion": "project-model-1"});
        if hash_exchange_value(&header) != id || full != entry.get("snapshot").is_some() {
            return Err(AppError::archive("修订头摘要或正文类型无效"));
        }
        if full {
            let snapshot = &entry["snapshot"];
            if !has_only_keys(snapshot, &["format", "canonicalVersion", "lineageId", "rootProjectId", "complete", "entities", "media", "historicalTargets"])
                || snapshot["format"] != "ai-canvas-project-snapshot" || snapshot["canonicalVersion"] != 2
                || snapshot["lineageId"] != lineage || snapshot["rootProjectId"] != root || snapshot["complete"] != true
                || list(snapshot, "entities")?.is_empty()
                || !list(snapshot, "media")?.is_empty() || !list(snapshot, "historicalTargets")?.is_empty()
                || hash_exchange_value(snapshot) != digest {
                return Err(AppError::archive("修订快照与摘要不符，或超出无媒体范围"));
            }
        }
    }
    let index = revisions.iter().position(|item| item["revisionId"] == expected_head)
        .ok_or_else(|| AppError::archive("缺少 head 正文"))?;
    let mut visited = BTreeSet::new();
    visit(expected_head, &graph, &mut visited, &mut BTreeSet::new())?;
    if visited.len() != graph.len() {
        return Err(AppError::archive("存在无法从 head 到达的修订"));
    }
    Ok(index)
}

fn entity_key(item: &Value) -> AppResult<(&str, &str, &str)> {
    Ok((field(item, "kind")?, field(item, "scopeId")?, field(item, "id")?))
}

fn one_index(entries: &[Value], mut matches: impl FnMut(&Value) -> bool) -> AppResult<usize> {
    let mut indices = entries.iter().enumerate().filter(|(_, item)| matches(item)).map(|(index, _)| index);
    let first = indices.next().ok_or_else(|| AppError::archive("缺少指定的画布、分镜表或镜头"))?;
    if indices.next().is_some() {
        return Err(AppError::archive("指定的画布、分镜表或镜头身份不唯一"));
    }
    Ok(first)
}

fn encode(entries: &BTreeMap<&str, Vec<u8>>) -> AppResult<Vec<u8>> {
    let size: usize = entries.values().map(|bytes| bytes.len().div_ceil(512) * 512 + 512).sum::<usize>() + 1024;
    if size > MAX_DECODED {
        return Err(AppError::archive("输出归档超过 16 MiB"));
    }
    let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for name in ENTRIES {
        append_tar_bytes(&mut archive, name, &entries[name])?;
    }
    let bytes = archive.into_inner().and_then(GzEncoder::finish).map_err(|err| AppError::archive(err.to_string()))?;
    if bytes.len() > MAX_COMPRESSED {
        return Err(AppError::archive("输出压缩归档超过 8 MiB"));
    }
    Ok(bytes)
}

fn write_new(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let stamped = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|err| AppError::io(err.to_string()))?.as_nanos();
    let temp = path.with_file_name(format!(".aicanvas-roundtrip-{}-{stamped}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|err| AppError::io(err.to_string()))?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let linked = written.and_then(|()| fs::hard_link(&temp, path));
    let _ = fs::remove_file(&temp);
    linked.map_err(|err| if err.kind() == std::io::ErrorKind::AlreadyExists {
        AppError::exists("输出路径已存在，请选择新文件名")
    } else {
        AppError::io(err.to_string())
    })
}

/// Edit one native shot row and write a new archive. The original local project is never opened.
pub fn set_shot_duration(
    input: &Path, output: &Path, expected_head: &str, canvas_id: &str, shotlist_id: &str, shot_id: &str, duration: f64,
) -> AppResult<ShotDurationReceipt> {
    if !valid_digest(expected_head) || ![canvas_id, shotlist_id, shot_id].into_iter().all(valid_id)
        || !duration.is_finite() || !(0.01..=3600.0).contains(&duration) {
        return Err(AppError::invalid("修订、画布、分镜表、镜头 ID 或时长无效；时长须为 0.01 至 3600 秒"));
    }
    let (compressed, mut entries) = read_archive(input)?;
    let mut manifest = parse(&entries, "manifest.json")?;
    verify_manifest(&manifest, &entries)?;
    let project = parse(&entries, "project.json")?;
    let episodes = parse(&entries, "episodes.json")?;
    let mut canvases = parse(&entries, "canvases.json")?;
    let contents = parse(&entries, "contents.json")?;
    let mut exchange = parse(&entries, "exchange.json")?;
    let root = field(&project, "id")?;
    let package_id = field(&exchange, "packageId")?.to_owned();
    let lineage = field(&exchange, "lineageId")?.to_owned();
    let episode_rows = episodes.as_array().ok_or_else(|| AppError::archive("分集条目无效"))?;
    let canvas_rows = canvases.as_array().ok_or_else(|| AppError::archive("画布条目无效"))?;
    if manifest["packageId"] != package_id || manifest["projectId"] != root || manifest["projectName"] != project["name"]
        || !project["name"].as_str().is_some_and(|name| !name.is_empty())
        || manifest["projectKind"] != project["kind"] || !matches!(project["kind"].as_str(), Some("series" | "standalone"))
        || manifest["episodeCount"] != episode_rows.len() || manifest["canvasCount"] != canvas_rows.len() {
        return Err(AppError::archive("清单与业务正文不一致"));
    }
    let bindings = episode_rows.iter().map(|item| Ok((field(item, "id")?, field(item, "canvasId")?)))
        .collect::<AppResult<BTreeMap<_, _>>>()?;
    let content_rows = list(&contents, "episodes")?;
    let content_ids = content_rows.iter().map(|item| field(item, "episodeId")).collect::<AppResult<BTreeSet<_>>>()?;
    let canvas_owners_match = if project["kind"] == "series" {
        project.get("standaloneCanvasId").is_none() && canvas_rows.len() == bindings.len()
            && canvas_rows.iter().all(|item| item["episodeId"].as_str().and_then(|id| bindings.get(id))
                .is_some_and(|id| item["id"] == *id))
    } else {
        bindings.is_empty() && matches!(canvas_rows.as_slice(), [canvas]
            if canvas.get("episodeId") == Some(&Value::Null) && canvas["id"] == project["standaloneCanvasId"])
    };
    if contents["project"]["projectId"] != root || !contents["project"]["data"].is_object() || !canvas_owners_match
        || bindings.len() != episode_rows.len() || content_ids.len() != content_rows.len()
        || !content_ids.iter().copied().eq(bindings.keys().copied()) || content_rows.iter().any(|item| !item["data"].is_object())
        || episode_rows.iter().chain(canvas_rows).any(|item| item["projectId"] != root) {
        return Err(AppError::archive("项目正文、分集正文或画布归属不一致"));
    }
    let head = verify_exchange(&exchange, expected_head, root)?;
    let snapshot = &exchange["revisions"][head]["snapshot"];
    let projected = build_exchange_bundle_v2(&package_id, &lineage, &project, episode_rows, canvas_rows, &contents, vec![], &[]);
    if serialize_exchange_value(&projected["revisions"][0]["snapshot"]) != serialize_exchange_value(snapshot) {
        return Err(AppError::archive("业务正文与 head 快照不一致，或归档超出现有投影范围"));
    }
    let entities = list(snapshot, "entities")?;
    let keys = entities.iter().map(entity_key).collect::<AppResult<BTreeSet<_>>>()?;
    if keys.len() != entities.len() || keys.iter().any(|(kind, _, _)| *kind == "file") {
        return Err(AppError::archive("快照身份重复或含文件引用"));
    }
    for item in entities {
        for reference in list(item, "references")? {
            if !keys.contains(&entity_key(reference)?) {
                return Err(AppError::archive("快照存在缺失引用"));
            }
        }
    }
    let canvas = one_index(canvas_rows, |item| item["id"] == canvas_id && item["projectId"] == root)?;
    let nodes = list(&canvas_rows[canvas], "nodes")?;
    let sheet = one_index(nodes, |item| item["id"] == shotlist_id && item["type"] == "ai-shotlist" && item["data"]["type"] == "ai-shotlist")?;
    let rows = list(&nodes[sheet]["data"], "shotlistRows")?;
    let row = one_index(rows, |item| item["id"] == shot_id)?;
    let sheet_entity = one_index(entities, |item| item["kind"] == "node" && item["scopeId"] == canvas_id && item["id"] == shotlist_id)?;
    let shot_entity = one_index(entities, |item| item["kind"] == "shot" && item["scopeId"] == canvas_id && item["id"] == shot_id)?;
    if list(&entities[sheet_entity]["data"], "shotlistRowsIds")?.get(row).and_then(Value::as_str) != Some(shot_id)
        || !list(&entities[sheet_entity], "references")?.iter().any(|item| entity_key(item).ok() == Some(("shot", canvas_id, shot_id)))
        || rows[row]["shotNo"].as_str().is_none() || rows[row]["duration"] != entities[shot_entity]["data"]["duration"] {
        return Err(AppError::archive("镜头所属分镜表、镜号或时长投影不一致"));
    }
    let (package_id, revision_id, bytes) = if rows[row]["duration"].as_f64() == Some(duration) {
        (package_id, expected_head.to_owned(), compressed)
    } else {
        let mut next_snapshot = snapshot.clone();
        next_snapshot["entities"][shot_entity]["data"]["duration"] = json!(duration);
        canvases[canvas]["nodes"][sheet]["data"]["shotlistRows"][row]["duration"] = json!(duration);
        let mut revision = json!({"canonicalVersion": 2, "lineageId": lineage, "contentDigest": hash_exchange_value(&next_snapshot),
            "parents": [exchange["head"]], "adapterVersion": "project-model-1"});
        let revision_id = hash_exchange_value(&revision);
        revision["revisionId"] = json!(revision_id);
        revision["snapshot"] = next_snapshot;
        exchange["head"]["revisionId"] = json!(revision_id);
        exchange["revisions"].as_array_mut().expect("validated revisions").push(revision);
        let package_id = format!("pkg-{revision_id}");
        exchange["packageId"] = json!(package_id);
        manifest["packageId"] = json!(package_id);
        for (name, value) in [("canvases.json", &canvases), ("exchange.json", &exchange)] {
            let bytes = serde_json::to_vec(value).map_err(|err| AppError::archive(err.to_string()))?;
            let row = manifest["entries"].as_array_mut().expect("validated manifest entries")
                .iter_mut().find(|row| row["path"] == name).expect("validated manifest entry");
            row["sha256"] = json!(sha256(&bytes));
            row["bytes"] = json!(bytes.len());
            entries.insert(name, bytes);
        }
        entries.insert("manifest.json", serde_json::to_vec(&manifest).map_err(|err| AppError::archive(err.to_string()))?);
        (package_id, revision_id, encode(&entries)?)
    };
    write_new(output, &bytes)?;
    Ok(ShotDurationReceipt { package_id, base_revision_id: expected_head.into(), revision_id, canvas_id: canvas_id.into(),
        shotlist_id: shotlist_id.into(), shot_id: shot_id.into(), seconds: duration })
}
