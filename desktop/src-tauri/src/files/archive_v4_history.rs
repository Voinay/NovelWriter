//! 校验并延续 AI Canvas v4 归档的 Exchange v2 历史，保留三方同步所需的共同版本正文。

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{self, Write};

use serde_json::{json, Value};

use super::super::archive_v4_canonical::hash_exchange_value;
use crate::response::{AppError, AppResult};

const MAX_REVISIONS: usize = 256;
const MAX_FULL_REVISIONS: usize = 8;
const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
const MAX_BUNDLE_BYTES: usize = 512 * 1024 * 1024;
const ADAPTER_VERSION: &str = "project-model-1";

fn invalid(reason: &str) -> AppError {
    AppError::archive(format!("AI Canvas 导出版本链无效：{reason}"))
}

fn has_shape(value: &Value, required: &[&str], optional: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        required.iter().all(|key| object.contains_key(*key))
            && object.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
    })
}

fn is_identity(value: &str) -> bool {
    value.len() <= 128 && value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn is_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn revision_reference(reference: &Value) -> AppResult<&str> {
    if has_shape(reference, &["canonicalVersion", "revisionId"], &[]) && reference["canonicalVersion"] == 2 {
        if let Some(id) = reference["revisionId"].as_str().filter(|id| is_digest(id)) {
            return Ok(id);
        }
    }
    Err(invalid("修订引用必须是有效的 v2 摘要"))
}

fn list<'a>(object: &'a Value, key: &str) -> AppResult<&'a [Value]> {
    object[key].as_array().map(Vec::as_slice).ok_or_else(|| invalid("缺少历史数组"))
}

fn header_body(revision: &Value) -> Value {
    json!({
        "canonicalVersion": revision["canonicalVersion"],
        "lineageId": revision["lineageId"],
        "contentDigest": revision["contentDigest"],
        "parents": revision["parents"],
        "adapterVersion": revision["adapterVersion"]
    })
}

fn header_only(revision: &Value) -> Value {
    let mut header = header_body(revision);
    header["revisionId"] = revision["revisionId"].clone();
    header
}

#[derive(Default)]
struct ByteCounter(usize);

impl Write for ByteCounter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.checked_add(bytes.len()).ok_or_else(|| io::Error::other("JSON byte count overflow"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn serialized_bytes(value: &Value) -> AppResult<usize> {
    let mut counter = ByteCounter::default();
    serde_json::to_writer(&mut counter, value).map_err(|_| invalid("无法计算正文大小"))?;
    Ok(counter.0)
}

fn validate_entry<'a>(entry: &'a Value, has_snapshot: bool, lineage: &str, root: &str) -> AppResult<&'a str> {
    const REQUIRED: &[&str] = &["canonicalVersion", "lineageId", "revisionId", "contentDigest", "parents", "adapterVersion"];
    let optional: &[&str] = if has_snapshot { &["snapshot"] } else { &[] };
    if !has_shape(entry, REQUIRED, optional) || entry["canonicalVersion"] != 2
        || entry["lineageId"] != lineage || entry["adapterVersion"] != ADAPTER_VERSION {
        return Err(invalid("修订元数据或来源不匹配"));
    }
    let id = entry["revisionId"].as_str().filter(|value| is_digest(value)).ok_or_else(|| invalid("修订编号无效"))?;
    let digest = entry["contentDigest"].as_str().filter(|value| is_digest(value)).ok_or_else(|| invalid("正文摘要无效"))?;
    let parents = list(entry, "parents")?;
    if parents.len() > 2 {
        return Err(invalid("一个修订最多包含两个父版本"));
    }
    let mut previous_parent = None;
    for reference in parents {
        let parent = revision_reference(reference)?;
        if parent == id || previous_parent.is_some_and(|previous| previous >= parent) {
            return Err(invalid("父版本重复、乱序或自引用"));
        }
        previous_parent = Some(parent);
    }
    if hash_exchange_value(&header_body(entry)) != id {
        return Err(invalid("修订头摘要不符"));
    }
    if has_snapshot {
        let snapshot = &entry["snapshot"];
        const FIELDS: &[&str] = &["format", "canonicalVersion", "lineageId", "rootProjectId", "complete",
            "entities", "media", "historicalTargets"];
        if !has_shape(snapshot, FIELDS, &[]) || snapshot["format"] != "ai-canvas-project-snapshot"
            || snapshot["canonicalVersion"] != 2 || snapshot["complete"] != true
            || snapshot["lineageId"] != lineage || snapshot["rootProjectId"] != root
            || !["entities", "media", "historicalTargets"].iter().all(|field| snapshot[*field].is_array())
            || serialized_bytes(snapshot)? > MAX_SNAPSHOT_BYTES || hash_exchange_value(snapshot) != digest {
            return Err(invalid("修订正文的作品、格式或摘要不匹配"));
        }
        let mut projects = list(snapshot, "entities")?.iter().filter(|entry| entry["kind"] == "project");
        if !projects.next().is_some_and(|entry| entry["id"] == root && entry["scopeId"] == root) || projects.next().is_some() {
            return Err(invalid("修订正文缺少唯一的根作品"));
        }
    }
    Ok(id)
}

fn visit<'a>(
    id: &'a str,
    graph: &HashMap<&'a str, &'a Value>,
    boundary: &HashSet<&'a str>,
    active: &mut HashSet<&'a str>,
    visited: &mut HashSet<&'a str>,
) -> AppResult<()> {
    if visited.contains(id) {
        return Ok(());
    }
    if !active.insert(id) {
        return Err(invalid("版本关系包含循环"));
    }
    match graph.get(id).copied() {
        Some(entry) => {
            for parent in list(entry, "parents")? {
                visit(revision_reference(parent)?, graph, boundary, active, visited)?;
            }
        }
        None if boundary.contains(id) => {}
        None => return Err(invalid("缺少未声明裁剪的父版本")),
    }
    active.remove(id);
    visited.insert(id);
    Ok(())
}

/// 校验本机保留的 Exchange v2 历史，返回可作为基线的完整 head。
pub(in crate::files) fn validate(exchange: &Value) -> AppResult<&Value> {
    const REQUIRED: &[&str] = &["format", "version", "packageId", "lineageId", "head", "revisions", "ancestors", "files"];
    if !has_shape(exchange, REQUIRED, &["historyBoundary"]) || exchange["format"] != "ai-canvas-project-exchange"
        || exchange["version"] != 2 || !exchange["files"].is_array() || serialized_bytes(exchange)? > MAX_BUNDLE_BYTES {
        return Err(invalid("需使用符合容量限制的 Exchange v2"));
    }
    let lineage = exchange["lineageId"].as_str().filter(|value| is_identity(value)).ok_or_else(|| invalid("来源编号无效"))?;
    if !exchange["packageId"].as_str().is_some_and(is_identity) {
        return Err(invalid("归档编号无效"));
    }
    let head_id = revision_reference(&exchange["head"])?;
    let revisions = list(exchange, "revisions")?;
    let ancestors = list(exchange, "ancestors")?;
    if revisions.len() + ancestors.len() > MAX_REVISIONS {
        return Err(invalid("历史修订超过容量限制"));
    }
    let head = revisions.iter().find(|entry| entry["revisionId"] == head_id)
        .ok_or_else(|| invalid("缺少最新版本正文"))?;
    let root = head["snapshot"]["rootProjectId"].as_str().filter(|value| is_identity(value))
        .ok_or_else(|| invalid("作品编号无效"))?;
    let mut graph = HashMap::new();
    for (entries, has_snapshot) in [(revisions, true), (ancestors, false)] {
        for entry in entries {
            let id = validate_entry(entry, has_snapshot, lineage, root)?;
            if graph.insert(id, entry).is_some() {
                return Err(invalid("修订编号重复"));
            }
        }
    }
    let mut boundary = HashSet::new();
    if exchange.get("historyBoundary").is_some() {
        let references = list(exchange, "historyBoundary")?;
        if references.len() > 2 * MAX_REVISIONS {
            return Err(invalid("历史裁剪边界超过容量限制"));
        }
        for reference in references {
            let id = revision_reference(reference)?;
            if graph.contains_key(id) || !boundary.insert(id) {
                return Err(invalid("历史裁剪边界重复或指向已保留版本"));
            }
        }
    }
    let mut visited = HashSet::new();
    visit(head_id, &graph, &boundary, &mut HashSet::new(), &mut visited)?;
    if visited.len() != graph.len() + boundary.len() {
        return Err(invalid("存在未连接到最新版本的修订或边界"));
    }
    Ok(head)
}

fn select_prior_revisions(previous: &Value) -> AppResult<Vec<&Value>> {
    let mut graph = HashMap::new();
    for entry in list(previous, "revisions")?.iter().chain(list(previous, "ancestors")?) {
        let id = entry["revisionId"].as_str().ok_or_else(|| invalid("缺少修订编号"))?;
        graph.insert(id, entry);
    }
    let mut pending = VecDeque::from([revision_reference(&previous["head"])?]);
    let mut selected = Vec::new();
    let mut used = HashSet::new();
    while let Some(id) = pending.pop_front() {
        if selected.len() == MAX_REVISIONS - 1 {
            break;
        }
        if let Some(entry) = graph.get(id).copied().filter(|_| used.insert(id)) {
            selected.push(entry);
            for parent in list(entry, "parents")? {
                pending.push_back(revision_reference(parent)?);
            }
        }
    }
    Ok(selected)
}

fn set_boundary(bundle: &mut Value, retained: &BTreeSet<&str>, selected: &[&Value]) -> AppResult<()> {
    let mut omitted = BTreeSet::new();
    for entry in selected {
        for parent in list(entry, "parents")? {
            let id = revision_reference(parent)?;
            if !retained.contains(id) {
                omitted.insert(id);
            }
        }
    }
    if !omitted.is_empty() {
        bundle["historyBoundary"] = Value::Array(omitted.into_iter().map(|id| {
            json!({ "canonicalVersion": 2, "revisionId": id })
        }).collect());
    }
    Ok(())
}

/// 以已发布版本为基线，对同内容复用修订，对改动版本生成真实的父子链。
pub(in crate::files) fn extend(mut current: Value, previous: Option<&Value>) -> AppResult<Value> {
    let current_head = validate(&current)?;
    if list(&current, "revisions")?.len() != 1 || !list(current_head, "parents")?.is_empty() {
        return Err(invalid("新快照已包含历史"));
    }
    let Some(previous) = previous else { return Ok(current); };
    let previous_head = validate(previous)?;
    if current["lineageId"] != previous["lineageId"]
        || current_head["snapshot"]["rootProjectId"] != previous_head["snapshot"]["rootProjectId"] {
        return Err(invalid("上次成功导出属于其他作品"));
    }
    if current_head["contentDigest"] == previous_head["contentDigest"] {
        for key in ["head", "revisions", "ancestors"] {
            current[key] = previous[key].clone();
        }
        if let Some(boundary) = previous.get("historyBoundary") {
            current["historyBoundary"] = boundary.clone();
        }
    } else {
        let mut next = current_head.clone();
        next["parents"] = json!([&previous["head"]]);
        next["revisionId"] = json!(hash_exchange_value(&header_body(&next)));
        current["head"] = json!({"canonicalVersion": 2, "revisionId": next["revisionId"]});
        let selected = select_prior_revisions(previous)?;
        let mut retained = BTreeSet::new();
        let mut revisions = vec![next];
        let mut ancestors = Vec::new();
        for &entry in &selected {
            let id = entry["revisionId"].as_str().ok_or_else(|| invalid("缺少修订编号"))?;
            retained.insert(id);
            if entry.get("snapshot").is_some() && revisions.len() < MAX_FULL_REVISIONS {
                revisions.push((*entry).clone());
            } else {
                ancestors.push(header_only(entry));
            }
        }
        set_boundary(&mut current, &retained, &selected)?;
        current["revisions"] = Value::Array(revisions);
        current["ancestors"] = Value::Array(ancestors);
    }
    while serialized_bytes(&current)? > MAX_BUNDLE_BYTES {
        let revisions = current["revisions"].as_array_mut().ok_or_else(|| invalid("缺少修订正文"))?;
        if revisions.len() <= 2 {
            return Err(invalid("当前和上一版正文无法同时保留在归档容量限制内"));
        }
        let oldest = revisions.pop().ok_or_else(|| invalid("缺少历史修订"))?;
        current["ancestors"].as_array_mut().ok_or_else(|| invalid("缺少历史头"))?.push(header_only(&oldest));
    }
    Ok(current)
}
