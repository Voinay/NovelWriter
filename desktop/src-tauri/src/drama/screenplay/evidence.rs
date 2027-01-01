//! 将拍内选择绑定到实际动作或原声。旧稿的原文短摘只可提请终审核对。
use super::required;
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedItem {
    kind: String,
    evidence: String,
    line_id: Option<u64>,
}

impl ResolvedItem {
    fn to_json(&self) -> Value {
        json!({"kind": self.kind, "evidence": self.evidence, "line_id": self.line_id})
    }
    fn label(&self) -> String {
        match self.line_id {
            Some(lid) => format!("line(line_id={lid})"),
            None => self.kind.clone(),
        }
    }
}

fn bind_typed_source(b: &Value, item: &Value, n: usize) -> Result<ResolvedItem, String> {
    let obj = item.as_object().ok_or_else(|| format!("节拍 {n} evidence_source 各项必须为对象"))?;
    let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "action" => {
            if obj.get("line_index").is_some() || obj.get("line_id").is_some() {
                return Err(format!("节拍 {n} action 证据项不可指定台词序号"));
            }
            Ok(ResolvedItem { kind: "action".into(), evidence: required(b, "action")?.to_string(), line_id: None })
        }
        "line" => {
            if obj.get("line_id").is_some() {
                return Err(format!("节拍 {n} evidence_source.line 仅允许使用本拍从 1 起的 line_index，禁止指定程序生成的 line_id"));
            }
            let lines = b["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
            let idx = obj.get("line_index").and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .and_then(|v| v.checked_sub(1))
                .ok_or_else(|| format!("节拍 {n} evidence_source 指定的 line_index 须为本拍从 1 起的正整数"))?;
            let line = lines.get(idx).ok_or_else(|| format!("节拍 {n} evidence_source 指定的台词不存在（越界）"))?;
            let lid = line["line_id"].as_u64().ok_or_else(|| format!("节拍 {n} 台词缺少程序编号 line_id"))?;
            Ok(ResolvedItem { kind: "line".into(), evidence: required(line, "line")?.to_string(), line_id: Some(lid) })
        }
        _ => Err(format!("节拍 {n} evidence_source.kind 必须为 action 或 line")),
    }
}

fn parse_legacy_from(b: &Value, key: &Value, n: usize) -> Result<(ResolvedItem, bool), String> {
    if key == "action" {
        return Ok((ResolvedItem { kind: "action".into(), evidence: required(b, "action")?.to_string(), line_id: None }, false));
    }
    if key == "lines" {
        let lines = b["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
        if lines.len() == 1 {
            let lid = lines[0]["line_id"].as_u64().ok_or_else(|| format!("节拍 {n} 台词缺少程序编号 line_id"))?;
            return Ok((ResolvedItem { kind: "line".into(), evidence: required(&lines[0], "line")?.to_string(), line_id: Some(lid) }, true));
        }
        return Err(format!(
            "节拍 {n} evidence_from=\"lines\" 存在多句对白歧义（{} 句），程序不擅自猜选，请改用 evidence_source 明确指定本拍从 1 起的 line_index",
            lines.len()
        ));
    }
    let line = key.as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .and_then(|v| v.checked_sub(1))
        .and_then(|i| b["lines"].get(i))
        .ok_or_else(|| format!("节拍 {n} evidence_from 只接受 action 或本拍从 1 起的台词序号"))?;
    let lid = line["line_id"].as_u64().ok_or_else(|| format!("节拍 {n} 台词缺少程序编号 line_id"))?;
    Ok((ResolvedItem { kind: "line".into(), evidence: required(line, "line")?.to_string(), line_id: Some(lid) }, false))
}

/// 台词编号在整集唯一；新路径统一使用 `evidence_source`，读端兼容历史 `evidence_from` 并对双字段共存先独立解析再比对主次。
pub(super) fn resolve(b: &mut Value, chapter: &str, n: usize) -> Result<(), String> {
    if b.get("source_claim").is_some()
        || b.get("evidence_line_id").is_some()
        || b.get("evidence_sources").is_some()
        || b.get("evidence_compat").is_some()
    {
        return Err(format!("节拍 {n} 不可指定程序生成的证据字段"));
    }
    let obj = b.as_object_mut().ok_or("节拍必须是对象")?;
    let typed_raw = obj.remove("evidence_source");
    let legacy_raw = obj.remove("evidence_from");
    if (typed_raw.is_some() || legacy_raw.is_some()) && b.get("evidence").is_some() {
        return Err(format!("节拍 {n} 证据来源冲突：不可同时填写 evidence 与结构化证据字段"));
    }
    let parsed_typed = match typed_raw {
        Some(typed) => {
            let items: Vec<Value> = if let Some(arr) = typed.as_array() {
                if arr.is_empty() { return Err(format!("节拍 {n} evidence_source 不能为空数组")); }
                arr.clone()
            } else {
                vec![typed]
            };
            let mut out = Vec::with_capacity(items.len());
            for item in &items {
                let res = bind_typed_source(b, item, n)?;
                if !out.contains(&res) { out.push(res); }
            }
            Some(out)
        }
        None => None,
    };
    let parsed_legacy = match legacy_raw {
        Some(key) => Some(parse_legacy_from(b, &key, n)?),
        None => None,
    };
    match (parsed_typed, parsed_legacy) {
        (Some(typed), None) => {
            let primary = &typed[0];
            b["evidence"] = json!(primary.evidence);
            if let Some(lid) = primary.line_id { b["evidence_line_id"] = json!(lid); }
            b["evidence_sources"] = json!(typed.iter().map(ResolvedItem::to_json).collect::<Vec<_>>());
            return Ok(());
        }
        (None, Some((legacy, from_lines))) => {
            b["evidence"] = json!(legacy.evidence);
            if let Some(lid) = legacy.line_id { b["evidence_line_id"] = json!(lid); }
            if from_lines { b["evidence_normalized_from"] = json!("lines"); }
            return Ok(());
        }
        (Some(typed), Some((legacy, from_lines))) => {
            // 双字段独立解析通过后，按语义与主次顺序核对：
            // 1) 完全一致 或 旧单值字段恰好与多项集合首项（主证据）一致 -> 无损合并，保留完整有序集合并记录兼容来源；
            // 2) 旧字段在多项集合非首项位置 -> 主证据优先级存在真实歧义（直接影响 setup_evidence 与下游主证据绑定），精确报错不盲选；
            // 3) 旧字段指向集合外依据 -> 矛盾引用，直接报错。
            let Some(pos) = typed.iter().position(|it| it == &legacy) else {
                return Err(format!(
                    "节拍 {n} 证据来源冲突：evidence_source 与 evidence_from({}) 指向不同依据",
                    legacy.label()
                ));
            };
            if pos > 0 {
                return Err(format!(
                    "节拍 {n} 证据主次冲突：evidence_source 首项为 {}，但 evidence_from 指向第 {} 项 {}（影响主证据与跨拍回扣语义），请仅保留唯一的 evidence_source 并明确主次顺序",
                    typed[0].label(),
                    pos + 1,
                    legacy.label()
                ));
            }
            let primary = &typed[0];
            b["evidence"] = json!(primary.evidence);
            if let Some(lid) = primary.line_id { b["evidence_line_id"] = json!(lid); }
            b["evidence_sources"] = json!(typed.iter().map(ResolvedItem::to_json).collect::<Vec<_>>());
            b["evidence_compat"] = json!({
                "origin": if typed.len() == 1 { "dual_identical" } else { "dual_primary_subset" },
                "kept": "evidence_source",
                "legacy_matched_primary": true,
                "legacy_from_lines": from_lines
            });
            return Ok(());
        }
        (None, None) => {}
    }
    if b.get("evidence").is_none() {
        return Ok(());
    }
    let cue = required(b, "evidence")?;
    let action = required(b, "action")?;
    let lines = b["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
    let matches = lines
        .iter()
        .filter(|l| l["line"].as_str().is_some_and(|s| s.contains(cue)))
        .count();
    match matches + usize::from(action.contains(cue)) {
        1 => return Ok(()),
        0 => (),
        _ => {
            return Err(format!(
                "节拍 {n} 证据有多个来源，请用 evidence_source 选择动作或台词"
            ))
        }
    }
    let src = required(b, "source")?;
    if !lines.is_empty()
        || b.get("source_conflict").is_some()
        || !b["source_utf16"].is_array()
        || inside_quote(chapter, src)
        || !src.contains(cue)
        || src.find(cue) != src.rfind(cue)
        || src.contains(['“', '”', '‘', '’', '「', '」', '『', '』', '"'])
    {
        return Err(format!("节拍 {n} 证据未出现在动作或对白，不能借用旁文或把原话当动作，请用 evidence_source 指定本拍依据"));
    }
    let staged = json!(action);
    b["source_claim"] = json!(cue);
    b["evidence"] = staged;
    Ok(())
}

// 原文短摘有时只含引号内部半句话。不能靠省略引号将其转成无声表演。
fn inside_quote(chapter: &str, src: &str) -> bool {
    let Some((before, _)) = chapter.split_once(src) else {
        return true;
    };
    let prefix = before.rsplit('\n').next().unwrap_or_default();
    prefix.matches('"').count() % 2 == 1
        || [('“', '”'), ('‘', '’'), ('「', '」'), ('『', '』')]
            .iter()
            .any(|&(l, r)| prefix.rfind(l) > prefix.rfind(r))
}

fn range(ep:&Value,b:&Value)->Option<Value>{
    super::viewing::candidate(ep["video_15s_blocks"].as_array()?,b,b["beat_id"].as_u64()? as usize)
}

/// 只对旧格式和跨镜待核项要求终审给出可见理由。
pub(super) fn brief(ep: &Value) -> String {
    let ids: Vec<_> = ep["screenplay"]["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b.get("source_claim").is_some() || range(ep,b).is_some())
        .map(|b| &b["beat_id"])
        .collect();
    if ids.is_empty() {
        return String::new();
    }
    format!("本次待核原文拍号 {}。逐拍比较 source_claim 与 shows 镜头的实际画面。跨镜缺标时逐镜对照本拍原文与动作，指出哪一镜可见施动、哪一镜可见结果，不能凭末镜或意图推定。动作、受力、人物关系和视点均能成立才在顶层 evidence_checks 数组给出 {{\"beat_id\":拍号,\"supported\":true,\"reason\":\"观众从哪个可见动作看出了什么\"}}。看不出或原意被改写则列 director_conflicts，原文不能替画面作证。\n",json!(ids))
}

fn binding(ep: &Value, b: &Value) -> Option<Value> {
    let n = b["beat_id"].as_u64()?;
    if let Some(r)=range(ep,b){return Some(r);}
    let claim = required(b, "source_claim").ok()?;
    let action = required(b, "action").ok()?;
    if b["evidence"] != action || !required(b, "source").ok()?.contains(claim) {
        return None;
    }
    let mut shown = vec![];
    for (t, task) in ep["video_15s_blocks"].as_array()?.iter().enumerate() {
        for (i, s) in task["camera_shots"].as_array()?.iter().enumerate() {
            if ["beat_ids", "shows"]
                .iter()
                .all(|k| s[*k].as_array().is_some_and(|a| a.contains(&b["beat_id"])))
            {
                shown.push(json!([t + 1, i + 1, required(s, "frame").ok()?]));
            }
        }
    }
    if shown.is_empty() {
        return None;
    }
    Some(json!({"beat_id":n,"source":b["source"],"claim":claim,"action":action,"shots":shown}))
}

/// 审读说明与本次动作、原文和镜头绑定，重复或空白裁定不生效。
pub(super) fn checked(ep: &Value, rows: &[Value]) -> Vec<Value> {
    ep["screenplay"]["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let mut candidates = rows.iter().filter(|r| r["beat_id"] == b["beat_id"]);
            let check = candidates.next()?;
            let reason = required(check, "reason").ok()?;
            if check["supported"] != true || candidates.next().is_some() {
                return None;
            }
            Some(json!({"binding":binding(ep,b)?,"supported":true,"reason":reason}))
        })
        .collect()
}

/// 缺裁定、错拍或后续改写镜头都保留待审。
pub(super) fn confirmed(ep: &Value, b: &Value) -> bool {
    if b.get("source_claim").is_none() && range(ep,b).is_none() {
        return !ep["screenplay_review"]["evidence_checks"].as_array().into_iter().flatten()
            .any(|c| c["binding"]["beat_id"]==b["beat_id"] && c["binding"]["last"].is_number());
    }
    let Some(expected) = binding(ep, b) else {
        return false;
    };
    ep["screenplay_review"]["evidence_checks"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| {
            c["supported"] == true && c["binding"] == expected && required(c, "reason").is_ok()
        })
}
