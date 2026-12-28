//! 来源定位与终审分流。原文旁证、创作冲突、制作缺口、一般建议分开保存。
use crate::response::{AppError, AppResult};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::OnceLock;

fn fold(c: char) -> char {
    match c {
        '“' | '”' => '"',
        '‘' | '’' => '\'',
        _ => c,
    }
}

// 仅折叠句末换段。非空字符、词内空格、原文范围均保留。
fn across_paragraphs<'a>(src: &'a str, q: &str) -> Option<&'a str> {
    let mut key = String::new();
    let mut offsets = vec![];
    let mut after_stop = false;
    for (i, c) in src.char_indices() {
        if after_stop && matches!(c, '\r' | '\n') {
            continue;
        }
        if matches!(c, '。' | '！' | '？' | '!' | '?') {
            after_stop = true;
        } else if !matches!(c, '”' | '’' | '"' | '\'' | '」' | '』') {
            after_stop = false;
        }
        offsets.push(i);
        key.push(fold(c));
    }
    let needle: String = q.chars().map(fold).collect();
    let at = unique(&key, &needle)?;
    let start = key[..at].chars().count();
    let end = offsets[start + needle.chars().count() - 1];
    Some(&src[offsets[start]..end + src[end..].chars().next()?.len_utf8()])
}

fn unique(source: &str, q: &str) -> Option<usize> {
    let start = source.find(q)?;
    (source.rfind(q) == Some(start)).then_some(start)
}

// 只恢复同一段已加引号的直接引语中的完整句。正文和句界均须能逐字核对。
fn quoted_sentence<'a>(src: &'a str, q: &str) -> Option<&'a str> {
    let inner = q
        .strip_prefix('“')
        .and_then(|s| s.strip_suffix('”'))
        .or_else(|| q.strip_prefix('"')?.strip_suffix('"'))?;
    let stops = ['。', '！', '？', '!', '?'];
    if !inner.ends_with(stops) || inner.contains(['“', '”', '"', '\n', '\r']) {
        return None;
    }
    let offset = unique(src, inner)?;
    let (left, tail) = src.split_at(offset);
    let right = &tail[inner.len()..];
    let line = left.rsplit(['\n', '\r']).next()?;
    let (_, prefix) = line.rsplit_once(['“', '”', '"'])?;
    let front = line.strip_suffix(prefix)?;
    let closing = if front.ends_with('“') {
        '”'
    } else if front.ends_with('"') && front.matches('"').count() % 2 == 1 {
        '"'
    } else {
        return None;
    };
    if !prefix.ends_with(stops) || !right.starts_with(closing) {
        return None;
    }
    Some(&tail[..inner.len()])
}

/// 返回原句本身及原文 UTF-16 半开区间。精确重复沿用无区间行为；引号回退必须唯一。
pub(super) fn locate<'a>(src: &'a str, q: &str) -> Option<(&'a str, Value)> {
    if q.is_empty() {
        return None;
    }
    let actual = if let Some(i) = src.find(q) {
        &src[i..i + q.len()]
    } else {
        let normalized: String = src.chars().map(fold).collect();
        let key: String = q.chars().map(fold).collect();
        let Some(n) = unique(&normalized, &key) else {
            let actual = quoted_sentence(src, q)
                .or_else(|| across_paragraphs(src, q))
                .or_else(|| super::split_guard::locate_unquoted_unique(src, q))?;
            return locate(src, actual);
        };
        let start = normalized[..n].chars().count();
        let mut chars = src.char_indices().skip(start);
        let a = chars.next()?.0;
        let b = chars
            .nth(key.chars().count() - 1)
            .map_or(src.len(), |x| x.0);
        &src[a..b]
    };
    let range = unique(src, actual)
        .map(|a| {
            let start = src[..a].encode_utf16().count();
            json!([start, start + actual.encode_utf16().count()])
        })
        .unwrap_or(Value::Null);
    Some((actual, range))
}

fn rows<'a>(result: &'a Value, key: &str) -> AppResult<&'a [Value]> {
    match result.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(AppError::llm(format!("终审 {key} 须为数组"))),
    }
}

// 只有非阻断建议允许全片归属。不要从文字中的数字、镜号或台词猜任务号。
fn notes(res: &Value, tasks: usize) -> AppResult<Vec<Value>> {
    let Some(raw) = res.get("advisories") else {
        return Ok(vec![]);
    };
    let entries = raw
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(raw));
    entries
        .iter()
        .map(|note| {
            if let Some(text) = note.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Ok(json!({"reason":text}));
            }
            super::required(note, "reason").map_err(|_| AppError::llm("终审 advisories 缺理由"))?;
            if let Some(id) = note.get("block_index") {
                if !id.as_u64().is_some_and(|i| i > 0 && i <= tasks as u64) {
                    return Err(AppError::llm("终审 advisories 任务号无效"));
                }
            }
            Ok(note.clone())
        })
        .collect()
}

/// 创作意见进审读台。全片建议不复制给各镜，制作缺口仍逐项保留任务定位。
pub(in crate::drama) fn warnings(ep: &Value, gaps: &[Value]) -> Vec<String> {
    let mut out: Vec<_> = gaps
        .iter()
        .map(|r| {
            format!(
                "制作缺口 S{} {}",
                r["block_index"],
                r["reason"].as_str().unwrap_or("")
            )
        })
        .collect();
    for row in ep["screenplay_review"]["advisories"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(text) = row["reason"].as_str().or_else(|| row.as_str()) else {
            continue;
        };
        out.push(match row["block_index"].as_u64() {
            Some(id) => format!("创作建议 S{id} {text}"),
            None => format!("创作建议（全片） {text}"),
        });
    }
    out
}

/// 新分级均为可选字段。无明确任务的制作阻断不允许静默丢弃。
pub(in crate::drama) fn record(ep: &mut Value, res: &Value, chapter: &str) -> AppResult<()> {
    if !super::is_supported_version(&ep["director_version"]) {
        return Ok(());
    }
    let tasks = ep["video_15s_blocks"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let gaps = rows(res, "production_gaps")?;
    for r in gaps {
        if !r["block_index"]
            .as_u64()
            .is_some_and(|i| i > 0 && i <= tasks.len() as u64)
            || super::required(r, "reason").is_err()
        {
            return Err(AppError::llm("终审 production_gaps 缺任务定位或理由"));
        }
    }
    let advisories = notes(res, tasks.len())?;
    let mut conflicts = Vec::new();
    for item in rows(res, "director_conflicts")? {
        if let Some(text) = item.as_str().filter(|s| !s.trim().is_empty()) {
            conflicts.push(text.to_owned());
        } else if let (Some(id), Ok(reason)) = (
            item["block_index"]
                .as_u64()
                .filter(|n| *n > 0 && *n <= tasks.len() as u64),
            super::required(item, "reason"),
        ) {
            conflicts.push(format!("T{id:02} {reason}"));
        } else {
            return Err(AppError::llm("终审导演冲突缺少有效定位或原因"));
        }
    }
    let mut accepted = vec![];
    let decisions = rows(res, "source_decisions")?;
    for d in decisions {
        let Some(n) = d["beat_id"].as_u64().filter(|n| *n > 0) else {
            continue;
        };
        let b = &ep["screenplay"]["beats"][n as usize - 1];
        let Some(q) = b["source"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Ok(evidence) = super::required(b, "evidence") else {
            continue;
        };
        if !clocks(evidence).is_subset(&clocks(q))
            || !clocks(b["action"].as_str().unwrap_or("")).is_subset(&clocks(q))
            || b["beat_id"] != n
            || !b["source_conflict"].is_string()
            || separate_citation(b)
            || d["source"] != q
            || unique(chapter, q).is_none()
            || d["evidence"] != evidence
            || super::required(d, "reason").is_err()
            || d["basis"] != "explicit_source"
            || decisions
                .iter()
                .filter(|other| other["beat_id"] == n)
                .count()
                != 1
            || super::direction::verify_beat(b, n as usize).is_err()
            || res["source_conflicts"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
            || !rows(res, "director_conflicts")?.is_empty()
        {
            continue;
        }
        let involved: Vec<_> = tasks
            .iter()
            .filter(|t| {
                t["beat_ids"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(n)))
            })
            .collect();
        if involved.iter().any(|t| t["narrative_time"] == "flashback")
            || !involved.iter().any(|t| {
                t["camera_shots"].as_array().into_iter().flatten().any(|s| {
                    s["shows"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(&json!(n)))
                })
            })
        {
            continue;
        }
        accepted.push(json!({"beat_id":n,"source":q,"evidence":evidence,"reason":d["reason"],"conflict":b["source_conflict"]}));
    }
    let checks = super::evidence::checked(ep, rows(res, "evidence_checks")?);
    ep["screenplay_review"] = json!({"evidence_checks":checks,"source_decisions":accepted,"production_gaps":gaps,
        "advisories":advisories,"director_conflicts":conflicts});
    Ok(())
}

// 独立旁证与主句不同，单句裁决无法消除两者之间的歧义。
fn separate_citation(b: &Value) -> bool {
    b.get("conflict_source").is_some_and(|q| q != &b["source"])
}

/// 只认终审对当前拍原文与证据的逐项裁决。旧字符串、失效裁决仍待审。
pub(super) fn resolved(ep: &Value, b: &Value) -> bool {
    if separate_citation(b) {
        return false;
    }
    ep["screenplay_review"]["source_decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|d| {
            d["beat_id"] == b["beat_id"]
                && d["conflict"] == b["source_conflict"]
                && d["source"] == b["source"]
                && d["evidence"] == b["evidence"]
                && d["source"].is_string()
                && d["evidence"].is_string()
                && super::required(d, "reason").is_ok()
        })
}

fn clocks(text: &str) -> BTreeSet<String> {
    static TIME: OnceLock<Regex> = OnceLock::new();
    TIME.get_or_init(|| Regex::new(r"(?:[01]?[0-9]|2[0-3])[:：][0-5][0-9]").unwrap())
        .find_iter(text)
        .filter_map(|m| {
            let prev = text[..m.start()].chars().next_back();
            let rest = &text[m.end()..];
            if prev.is_some_and(|c| c.is_ascii_digit() || c == ':')
                || rest.starts_with([':', '：'])
                || rest.starts_with(|c: char| c.is_ascii_digit())
                || rest
                    .strip_prefix('.')
                    .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
            {
                return None;
            }
            let raw = m.as_str().replace('：', ":");
            Some(if raw.len() == 4 {
                format!("0{raw}")
            } else {
                raw
            })
        })
        .collect()
}

/// 只审正文中的道具读数，不把摄影时间码、画幅或声音说明当作剧情事实。
pub(in crate::drama) fn check_clocks(ep: &mut Value, chapter: &str) {
    if !super::is_supported_version(&ep["director_version"]) {
        return;
    }
    let known = clocks(chapter);
    let mut issues = vec![];
    for (i, t) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let body = t["prompt"]
            .as_str()
            .unwrap_or("")
            .split_once("detailed_description:")
            .map(|(_, s)| s.split("overall_soundscape:").next().unwrap_or(""))
            .unwrap_or("");
        static PRINT: OnceLock<Regex> = OnceLock::new();
        for m in PRINT.get_or_init(||Regex::new(r#"(?i)[『「“"][^』」”"\n]{0,65}[』」”"]|(?:clock|timestamp|watch reads|钟点|时间显示)[^\n.!?。]{0,36}"#).unwrap()).find_iter(body){
            for clock in clocks(m.as_str()).difference(&known){
                issues.push(format!("S{:02} 正文出现原章无依据的钟点 {clock}，核对证物或前文来源",i+1));
            }
        }
    }
    issues.sort();
    issues.dedup();
    ep["clock_review"] = json!(issues);
}
