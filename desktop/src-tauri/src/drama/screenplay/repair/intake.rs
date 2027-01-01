//! 编剧和导演复用正式校验。只定位有证据的字段，不替角色决定台词、节奏和表演。
use super::{scope::ordinal, *};

fn forbidden(l: &Value) -> bool {
    contract::narrator(l["speaker"].as_str().unwrap_or(""))
}

/// 复用编剧落盘和导演接收剧本时的限制。一次标出全部冲突声源。
pub(in crate::drama::screenplay) fn writer(
    doc: &Value,
    chapter: &str,
    max: usize,
    cfg: &ScriptCompileConfig,
) -> Option<Fault> {
    let mut parsed = doc.clone();
    let error = script(&mut parsed, chapter, max)
        .and_then(|_| cfg.check_silence(&parsed).map_err(|e| e.message))
        .and_then(|_| viewing::brief(&parsed))
        .err()?;
    let mut issue = Fault::new(error.clone());
    let silent = cfg.check_silence(doc).is_err();
    issue.silent = silent;
    let mut bad = vec![];
    let mut line_no = 0;
    for (i, b) in doc["beats"].as_array()?.iter().enumerate() {
        let path = format!("/beats/{i}");
        for key in ["scene", "source", "action", "audience"] {
            if required(b, key).is_err() {
                issue.missing(doc, &path, key);
            }
        }
        if b["source"]
            .as_str()
            .is_some_and(|q| review::locate(chapter, q).is_none())
        {
            issue.fields(doc, &path, &["source"]);
        }
        let mut conflict = false;
        for (j, line) in b["lines"].as_array().into_iter().flatten().enumerate() {
            let lpath = format!("{path}/lines/{j}");
            if silent || forbidden(line) {
                conflict = true;
            } else if ["speaker", "receiver", "line", "voice_source_type"]
                .iter()
                .any(|key| required(line, key).is_err())
            {
                for key in ["speaker", "receiver", "line", "voice_source_type"] {
                    if required(line, key).is_err() {
                        issue.missing(doc, &lpath, key);
                    }
                }
            } else if ordinal(&error, "台词") == Some(line_no) {
                issue.fields(
                    doc,
                    &lpath,
                    if error.contains("声源") {
                        &["voice_source_type"]
                    } else {
                        &["line"]
                    },
                );
            } else if error.contains(&format!("节拍 {} 对白 {} ", i + 1, line_no + 1)) {
                issue.fields(doc, &lpath, &["subtitle_only", "vocal_bracket"]);
            }
            line_no += 1;
        }
        if conflict {
            bad.push(i + 1);
            issue.fields(
                doc,
                &path,
                &[
                    "lines",
                    "action",
                    "evidence_source",
                    "evidence_from",
                    "evidence",
                ],
            );
        } else if ordinal(&error, "节拍") == Some(i)
            && !error.contains("引文")
            && !error.contains("对白")
        {
            let fields = if error.contains("动作依赖字幕") {
                &["action"][..]
            } else if error.contains("setup") {
                &["setup_beat", "setup_beats"][..]
            } else {
                &[
                    "action",
                    "evidence",
                    "evidence_from",
                    "evidence_source",
                    "setup_beat",
                    "conflict_source",
                ][..]
            };
            issue.fields(doc, &path, fields);
        }
    }
    if !bad.is_empty() {
        let instruction = if silent {
            "无对白，所有发声信息改为可见表演，lines 置空。"
        } else {
            "无旁白。只改违规旁白，其他角色原声逐字原序保留。可转为画面，或有原文依据的角色本人在场内说出。不得仅把旁白换名。"
        };
        issue.reason.push_str(&format!(
            "\n节拍 {bad:?}。{instruction}保留信息与动机，同步调整对应证据。"
        ));
    }
    Some(issue)
}

/// 只允许重排违规声源。合法对白及顺序不可用整表替换抹去。
pub(super) fn preserve_lines(old: &Value, new: &Value, fault: &Fault) -> Result<(), &'static str> {
    for (i, b) in old["beats"].as_array().into_iter().flatten().enumerate() {
        if !fault.allowed.contains(&format!("/beats/{i}/lines")) {
            continue;
        }
        let after = &new["beats"][i];
        if b["lines"] == after["lines"] {
            continue;
        }
        let before = b["lines"].as_array().ok_or("缺原声表")?;
        let revised = after["lines"].as_array().ok_or("缺修订声表")?;
        if !fault.silent {
            let mut rows = revised.iter();
            for original in before.iter().filter(|l| !forbidden(l)) {
                if !rows.any(|l| l == original) {
                    return Err("已有角色原声被改写或丢失");
                }
            }
        }

        if revised.len() < before.len()
            && b["action"] == after["action"]
            && b["evidence_source"] == after["evidence_source"]
            && b["evidence_from"] == after["evidence_from"]
        {
            return Err("去掉发声前请将原有信息落实到画面");
        }
    }
    Ok(())
}

/// 任务号和机位定位由编译器提供。没有完整定位时只开放明确冲突的字段。
pub(super) fn direction(fault: &mut Fault, plan: &Value, err: &str) {
    let task = ordinal(err, "任务");
    let global = ordinal(err, "摄影镜头").or_else(|| ordinal(err, "镜 "));
    let local = err
        .split_once("摄影镜头")
        .and_then(|(_, s)| ordinal(s, ""))
        .or_else(|| err.split_once(" 镜 ").and_then(|(_, s)| ordinal(s, "")));
    let beat = ordinal(err, "关键节拍").map(|i| i + 1);
    if err.starts_with("配乐") {
        for (i, _) in plan
            .pointer("/bgm_cue_sheet/cues")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            fault.missing(plan, &format!("/bgm_cue_sheet/cues/{i}"), "block_id");
        }
        return;
    }
    let mut current = 0;
    for (i, t) in plan["tasks"].as_array().into_iter().flatten().enumerate() {
        let path = format!("/tasks/{i}");
        if task == Some(i) && err.contains("总时长") && err.contains("拆分") {
            let key = if t.get("split_boundaries").is_some()
                && t.get("allowed_split_after_shot").is_none()
            {
                "split_boundaries"
            } else {
                "allowed_split_after_shot"
            };
            fault.array_field(plan, &path, key);
        }
        if task == Some(i) && err.contains("接力") {
            fault.fields(
                plan,
                &format!("/tasks/{i}"),
                &[
                    "opening_frame_mode",
                    "continuity_mode",
                    "relay_from_block_index",
                    "relay_reason",
                ],
            );
        }
        for (j, s) in t["camera_shots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let p = format!("/tasks/{i}/camera_shots/{j}");
            let loc = format!("T{:02}.C{}", i + 1, j + 1);
            let located = err
                .match_indices(&loc)
                .any(|(n, _)| !err[n + loc.len()..].starts_with(|c: char| c.is_ascii_digit()));
            let selected = if let Some(n) = task {
                n == i && local.is_none_or(|m| m == j)
            } else {
                global == Some(current)
            };
            current += 1;
            if err == "剧本末尾节拍或对白未覆盖"
                && i + 1 == plan["tasks"].as_array().map_or(0, Vec::len)
            {
                fault.fields(plan, &p, &["beat_ids", "frame"]);
                fault.array_field(plan, &p, "shows");
            } else if err == "非法摄影镜头时长"
                && !s["duration_ms"]
                    .as_u64()
                    .is_some_and(|n| (1..=15000).contains(&n))
            {
                fault.missing(plan, &p, "duration_ms");
            } else if err == "缺少 frame" || err == "缺少 purpose" {
                let k = err.trim_start_matches("缺少 ");
                if required(s, k).is_err() {
                    fault.missing(plan, &p, k);
                }
            } else if err == "缺少 beat_ids"
                && !s["beat_ids"].as_array().is_some_and(|a| !a.is_empty())
            {
                fault.array_field(plan, &p, "beat_ids");
            } else if selected && err.contains("缺 visible") {
                fault.array_field(plan, &p, "visible");
            } else if selected
                && (err.contains(" shows ")
                    || err.contains("证据不属于")
                    || err.contains("没有承载"))
            {
                fault.array_field(plan, &p, "shows");
            } else if err.contains(&format!("T{:02} 图片 ", i + 1)) {
                fault.fields(plan, &p, &["visible", "frame"]);
                if j == 0 {
                    fault
                        .reason
                        .push_str(" 仅校正不应计入当前机位的对象，真实可见主体不得为过检而删除。");
                }
            } else if beat.is_some_and(|id| {
                s["beat_ids"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(id)))
            }) {
                fault.array_field(plan, &p, "shows");
            } else if located && err.contains("漏挂对白") {
                fault.array_field(plan, &p, "voices");
            } else if located {
                fault.fields(plan, &p, &["frame"]);
            } else if err.starts_with("拍前对时") || (selected && err.contains("时长")) {
                fault.fields(plan, &p, &["duration_ms"]);
            } else if selected && (err.contains("事件") || err.contains("切点")) {
                fault.fields(plan, &p, &["duration_ms"]);
                for owner in [&path, &p] {
                    let base = format!("{owner}/physical_events");
                    for (n, event) in plan
                        .pointer(&base)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        if event["event_id"]
                            .as_str()
                            .is_some_and(|id| !id.is_empty() && err.contains(id))
                        {
                            fault.fields(
                                plan,
                                &format!("{base}/{n}"),
                                &["start_ms", "end_ms", "start_sec", "end_sec"],
                            );
                        }
                    }
                }
            } else if selected && !err.contains("接力") {
                if err.contains("节拍") {
                    fault.fields(plan, &p, &["beat_ids", "shows"]);
                } else if err.contains("对白") || err.contains("voice") || err.contains("口型")
                {
                    fault.array_field(plan, &p, "voices");
                    fault.fields(plan, &p, &["frame", "visible"]);
                } else {
                    fault.fields(
                        plan,
                        &p,
                        &["frame", "duration_ms", "visible", "shows", "voices"],
                    );
                }
            }
        }
    }
}
