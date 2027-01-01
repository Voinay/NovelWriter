//! 在终审试写的副本上执行交付检查。模型可定位漏引和复算旧时钟，不能覆盖锁定时序、删除真实异议。
use super::*;
use crate::drama::{h3_subject_guard, video_prompt_adapter::VideoModelSpec};

/// 非整字段替换的操作由程序构造，模型仅可返回相应的参数。
pub(super) enum Operation {
    Array,
    Text,
    Duration,
    Bind {
        id: usize,
        prompt: String,
        tags: Vec<String>,
    },
    Clock {
        old: Value,
        ms: u64,
        times: Vec<u64>,
    },
}

impl Fault {
    fn register(&mut self, key: String, op: Operation) {
        self.allowed.insert(key.clone());
        self.ops.insert(key, op);
    }

    /// 仅在已定位的记录上补缺，不能用新记录替换原始行。
    pub(super) fn missing(&mut self, doc: &Value, path: &str, k: &str) {
        if doc.pointer(path).is_some_and(Value::is_object) {
            let op = if k == "duration_ms" {
                Operation::Duration
            } else {
                Operation::Text
            };
            self.register(format!("{path}/{k}"), op);
        }
    }

    /// 缺失的可选镜头列表只允许在现有摄影镜头上增加，不开放任意指针写入。
    pub(super) fn array_field(&mut self, doc: &Value, p: &str, k: &str) {
        if doc.pointer(p).is_some_and(Value::is_object) {
            self.register(format!("{p}/{k}"), Operation::Array);
        }
    }
}

// 模型指出原画面里主体对应的原词，程序只在唯一位置插标记，不改原句和声音。
fn insert_refs(prompt: &str, tags: &[String], value: &Value) -> Result<String, &'static str> {
    let items = value
        .as_object()
        .filter(|m| m.len() == tags.len())
        .ok_or("每个缺失标签只给一个定位原词")?;
    let (head, rest) = prompt.split_once("detailed_description:").ok_or("无镜头")?;
    let (body, end) = rest.split_once("overall_soundscape:").ok_or("无声音段")?;
    let mut spans = Vec::new();
    let controls = regex::Regex::new(r"(?s)<d>.*?</d>|<[^>]*>|\[Shot [^\]]+\]|\(S\d+\)").unwrap();
    for tag in tags {
        let word = items
            .get(tag)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.chars().any(char::is_alphabetic))
            .ok_or("缺原词")?;
        let a = body
            .find(word)
            .filter(|&i| body.rfind(word) == Some(i))
            .ok_or("原词须在画面中唯一")?;
        let b = a + word.len();
        if (word.starts_with(|c: char| c.is_ascii_alphanumeric())
            && body[..a].ends_with(|c: char| c.is_ascii_alphanumeric()))
            || (word.ends_with(|c: char| c.is_ascii_alphanumeric())
                && body[b..].starts_with(|c: char| c.is_ascii_alphanumeric()))
        {
            return Err("须定位完整原词");
        }
        if controls
            .find_iter(body)
            .any(|m| a < m.end() && b > m.start())
            || spans.iter().any(|&(x, y, _)| a < y && b > x)
        {
            return Err("定位不得触及对白、控制符或重叠");
        }
        spans.push((a, b, tag));
    }
    spans.sort_by_key(|r| r.0);
    let mut next = body.to_owned();
    for (a, _, tag) in spans.into_iter().rev() {
        next.insert_str(a, &format!("{tag} "));
    }
    Ok(format!(
        "{head}detailed_description:{next}overall_soundscape:{end}"
    ))
}

impl Operation {
    /// 全部变更只作用于本轮候选，后续仍须重新拼装、验证锁、绑定与审读结论。
    pub(super) fn apply(
        &self,
        doc: &mut Value,
        path: &str,
        value: &Value,
    ) -> Result<(), &'static str> {
        match self {
            Self::Array | Self::Text | Self::Duration => {
                let (p, k) = path.rsplit_once('/').ok_or("路径无效")?;
                match self {
                    Self::Array if !value.is_array() => return Err("要求数组"),
                    Self::Text if !value.as_str().is_some_and(|s| !s.trim().is_empty()) => {
                        return Err("要求非空文字")
                    }
                    Self::Duration if !value.as_u64().is_some_and(|n| n > 0) => {
                        return Err("要求正整数毫秒")
                    }
                    _ => (),
                }
                doc.pointer_mut(p)
                    .and_then(Value::as_object_mut)
                    .ok_or("缺原始记录")?
                    .insert(k.into(), value.clone());
            }
            Self::Bind { id, prompt, tags } => {
                let updated = insert_refs(prompt, tags, value)?;
                let rows = doc["blocks"].as_array_mut().ok_or("缺终审表")?;
                let i = rows
                    .iter()
                    .position(|r| r["block_index"] == *id)
                    .unwrap_or(rows.len());
                if i == rows.len() {
                    rows.push(json!({"block_index":id}));
                }
                let row = &mut rows[i];
                row.as_object_mut().ok_or("缺任务")?.remove("shot_edits");
                row["needs_rewrite"] = json!(true);
                row["prompt"] = json!(updated);
            }
            Self::Clock { old, ms, times } => {
                let reason = required(value, "reason").map_err(|_| "缺复核依据")?;
                if value["planned_ms"] != *ms
                    || value["task_ms"] != json!(times)
                    || value["only_calculation_error"] != true
                    || value.as_object().map(|m| m.len()) != Some(4)
                {
                    return Err("未按锁定入片时钟复算或仍有实质冲突");
                }
                let rows = doc["director_conflicts"]
                    .as_array_mut()
                    .ok_or("缺待复核条目")?;
                let i = rows.iter().position(|r| r == old).ok_or("冲突已变更")?;
                rows.remove(i);
                let mut notes = match doc.get("advisories") {
                    None => vec![],
                    Some(Value::Array(a)) => a.clone(),
                    Some(v) => vec![v.clone()],
                };
                notes.push(json!({"reason":reason,"previous_conflict":old,"clock_check":value}));
                doc["advisories"] = json!(notes);
            }
        }
        Ok(())
    }
}

fn clock(doc: &Value, ep: &Value, fault: &mut Fault) {
    let Some(before) = ep["timing_adjustment"]["before_ms"].as_u64() else {
        return;
    };
    let ms = boundaries::planned_ms(ep);
    if ms == 0
        || ms == before
        || !boundaries::meets_duration(ep)
        || (ep["duration_exact"] != true && ep["duration_ceiling"] != true)
    {
        return;
    }
    let times = ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(boundaries::task_ms)
        .collect::<Vec<_>>();
    let numbers = regex::Regex::new(r"(\d+(?:\.\d+)?)\s*(毫秒|ms|秒|s\b)").unwrap();
    for (i, item) in doc["director_conflicts"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(reason) = item["reason"].as_str() else {
            continue;
        };
        let wrong = numbers.captures_iter(reason).any(|c| {
            let scale = if matches!(&c[2], "秒" | "s") {
                1000.
            } else {
                1.
            };
            c[1].parse::<f64>()
                .is_ok_and(|n| (n * scale - before as f64).abs() < 0.01)
        });
        if !wrong
            || ![
                "上限",
                "总时长",
                "合计",
                "超时",
                "全片",
                "总长",
                "total",
                "limit",
            ]
            .iter()
            .any(|s| reason.contains(s))
        {
            continue;
        }
        let path = format!("/clock_check/{i}");
        fault.reason.push_str(&format!("\n{path} 对应原异议 {item}。原排演 {before}ms 已调整。按逐任务实际入片 {times:?} 毫秒和总长 {ms} 毫秒复核。仅在唯一问题为旧时钟误算时返回对象 {{\"task_ms\":[各镜毫秒],\"planned_ms\":总毫秒,\"only_calculation_error\":true,\"reason\":\"逐项说明复核依据\"}}。若有表演、对白、因果等实质冲突必须保留，勿提交该项。"));
        fault.register(
            path,
            Operation::Clock {
                old: item.clone(),
                ms,
                times: times.clone(),
            },
        );
    }
}

/// 仅追踪本轮仍未解决的缺陷，已由安全绑定或终审修好的任务不再消耗请求。
pub(super) fn inspect(doc: &Value, trial: &mut Value, spec: VideoModelSpec) -> Option<Fault> {
    let mut fault = Fault::default();
    clock(doc, trial, &mut fault);
    if !fault.allowed.is_empty() {
        return Some(fault);
    }
    let issues = h3_subject_guard::verify_and_safely_bind_h3_subjects(trial, spec);
    for (i, b) in trial["video_15s_blocks"].as_array()?.iter().enumerate() {
        let id = i + 1;
        if trial["screenplay_review"]["director_conflicts"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        {
            continue;
        }
        let tags = issues
            .iter()
            .filter(|v| v["block_index"] == id && v["kind"] == "h3_missing_subject_tag")
            .filter_map(|v| v["subject_tag"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        if tags.is_empty() {
            continue;
        }
        let prompt = b["prompt"].as_str()?;
        let path = format!("/bind/{id}");
        fault.reason.push_str(&format!("\n{path} 本任务画面漏引 {tags:?}。只返回对象，键为缺失的完整 <Subject N> 标签，值为当前画面正文中已经指代该主体且仅出现一次的连续原词，程序在原词前加标签。禁止选择对白或控制词，主体确实未入画时不改。当前稿为\n{prompt}"));
        fault.register(
            path,
            Operation::Bind {
                id,
                prompt: prompt.to_owned(),
                tags,
            },
        );
    }
    (!fault.allowed.is_empty()).then_some(fault)
}
