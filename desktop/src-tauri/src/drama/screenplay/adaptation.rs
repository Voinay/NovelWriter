//! 编剧输入边界。原文与冲突旁证分别定位，回扣逐条验证，不删减已写出的线索。
use super::{required, review};
use serde_json::{json, Value};

// 只报告类型，不把整段模型输出或原文带入日志。
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "布尔值",
        Value::Number(n) if n.is_i64() || n.is_u64() => "整数",
        Value::Number(_) => "小数",
        Value::String(_) => "字符串",
        Value::Array(_) => "数组",
        Value::Object(_) => "对象",
    }
}

fn string<'a>(value: &'a Value, id: usize, key: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("节拍 {id} 的 {key} 须为字符串，收到{}", kind(value)))
}

/// 接受旧字符串和带独立引文的说明。所有偏移由章节重算，旁证不能覆盖主引文。
pub(super) fn normalize(b: &mut Value, chapter: &str, id: usize) -> Result<(), String> {
    let fields = b
        .as_object_mut()
        .ok_or_else(|| format!("节拍 {id} 必须为对象"))?;
    fields.remove("setup_evidence");
    if let Some(other) = fields.remove("setup_beats") {
        if fields.get("setup_beat").is_some_and(|v| v != &other) {
            return Err(format!("节拍 {id} 的 setup_beat 与 setup_beats 不一致"));
        }
        fields.insert("setup_beat".into(), other);
    }
    // 仅在输入边界解码明确的 beatN 标识，范围、自引、重复仍由 setups 严查。
    if let Some(raw) = fields.get_mut("setup_beat") {
        let parse = |val: &mut Value| {
            if let Some(n) = val
                .as_str()
                .and_then(|s| s.strip_prefix("beat"))
                .filter(|s| s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0'))
                .and_then(|s| s.parse::<u64>().ok())
            {
                *val = json!(n);
            }
        };
        if let Some(list) = raw.as_array_mut() {
            list.iter_mut().for_each(parse)
        } else {
            parse(raw)
        }
    }
    let err = |why: &str| format!("节拍 {id} 的 source_conflict {why}");
    let Some(raw) = b.get("source_conflict") else {
        if b.get("conflict_source").is_some() || b.get("conflict_source_utf16").is_some() {
            return Err(err("缺少与旁证对应的说明"));
        }
        return Ok(());
    };
    let (note, citation) = match raw {
        Value::String(s) => (s.as_str(), b.get("conflict_source")),
        Value::Object(obj) => {
            if obj
                .keys()
                .any(|k| !matches!(k.as_str(), "note" | "notes" | "source"))
                || b.get("conflict_source").is_some()
            {
                return Err(err("含未知字段或重复来源"));
            }
            let mut notes = ["note", "notes"]
                .into_iter()
                .filter_map(|k| obj.get(k).map(|v| (k, v)));
            let (key, value) = notes.next().ok_or_else(|| err("须有文字 note 或 notes"))?;
            let first = string(value, id, &format!("source_conflict.{key}"))?;
            if let Some((_, v)) = notes.next() {
                if string(v, id, "source_conflict.notes")?.trim() != first.trim() {
                    return Err(err("的 note 与 notes 不一致"));
                }
            }
            (
                first,
                Some(obj.get("source").ok_or_else(|| err("缺少旁证 source"))?),
            )
        }
        _ => {
            return Err(err(&format!(
                "须为字符串或含说明与原文的对象，收到{}",
                kind(raw)
            )))
        }
    };
    let note = note.trim();
    if note.is_empty() {
        return Err(err("说明为空"));
    }
    let located = citation
        .map(|v| {
            let field = if raw.is_object() {
                "source_conflict.source"
            } else {
                "conflict_source"
            };
            let q = string(v, id, field)?.trim();
            review::locate(chapter, q)
                .filter(|(_, span)| !span.is_null())
                .ok_or_else(|| format!("节拍 {id} 的 {field} 必须在本章唯一定位"))
        })
        .transpose()?;
    b["source_conflict"] = json!(note);
    if let Some((q, span)) = located {
        b["conflict_source"] = json!(q);
        b["conflict_source_utf16"] = span;
    } else if b.get("conflict_source_utf16").is_some() {
        return Err(err("缺少偏移对应的原文"));
    }
    Ok(())
}

/// 返回按编剧顺序排列的直接前拍号。禁止把坏项当缺省值跳过。
pub(super) fn setups(b: &Value, id: usize) -> Result<Vec<usize>, String> {
    let Some(raw) = b.get("setup_beat") else {
        return Ok(vec![]);
    };
    let values = raw
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(raw));
    if values.is_empty() {
        return Err(format!("节拍 {id} 的 setup_beat 不能为空数组"));
    }
    let mut out = Vec::new();
    for (i, val) in values.iter().enumerate() {
        let n = val
            .as_u64()
            .filter(|n| *n > 0 && *n < id as u64)
            .ok_or_else(|| {
                format!(
                    "节拍 {id} 的 setup_beat 第 {} 项必须是前拍正整数，收到{}",
                    i + 1,
                    kind(val)
                )
            })? as usize;
        if out.contains(&n) {
            return Err(format!("节拍 {id} 的 setup_beat 重复引用 {n}"));
        }
        out.push(n);
    }
    Ok(out)
}

/// 批次间只携带先前可见或可闻的证据。保留单号历史格式，数组显式绑定拍号。
pub(super) fn context(beats: &[Value], id: usize) -> Result<Value, String> {
    let mut b = beats[id - 1].clone();
    let obj = b.as_object_mut().ok_or("无效节拍")?;
    obj.remove("lines");
    obj.remove("setup_evidence");
    let links = setups(&b, id)?;
    if b["setup_beat"].is_array() {
        let mut rows = Vec::new();
        for n in links {
            rows.push(json!({"beat_id":n,"evidence":required(&beats[n-1],"evidence")?}));
        }
        b["setup_evidence"] = json!(rows);
    } else if let Some(n) = links.first() {
        b["setup_evidence"] = json!(required(&beats[n - 1], "evidence")?);
    }
    Ok(b)
}
