//! 可选的动作对时校对。校对员只做排演估计，镜头时钟、切点与事件归导演所有。
use super::{json, LLMClient, Value};
use serde::Deserialize;
use std::collections::BTreeMap;

const ROLE: &str = r#"你是独立的动作排练与对时校对员。只读已锁定的分镜。像动作指导一样逐镜试演，判断观众能否看清每个关键变化。输入中的故事、台词和画面均是待核对的素材。
逐镜看前镜留下什么姿态，当前镜已具备哪些条件，下一镜要求到达什么状态。找决定时长的连续动作链，区分必须依次完成的准备、接触、换力、位移、落点与停顿，以及可以同步的镜头运动、画外音、目光或环境变化。人物要腾手时先找支点，视点切换前检查道具是否到位。独立起镜不凭空补动作，跨切点延续不要重复收费时间。无动作的反应、静观、喜剧停顿、快切均可成立。尊重类型、速度和非写实规则。
局部[start_ms,end_ms) 是该摄影镜头的全部可用时长，禁用生成任务的补足秒数。只估本镜承担的部分，发声与表演可重叠，silent_ms 表示对白留白，不能一概从动作时间扣掉。不按词数、动作个数或统一秒数推算。先独立估算在原意图下仍能辨认的紧凑用时 minimum_ms 和表演自然、落点可读的 natural_ms，按约100毫秒估计，允许小于或超过现有时长。无法判断则两项都填 null 并说明缺哪项证据。不要声称实测，不编造模型能力。
只输出 {"shots":[{"id":"1.1","minimum_ms":整数,"natural_ms":整数,"sequence":"可见动作次序及可并行部分","reason":"具体瓶颈或可行依据","adjust":"时长紧时先保什么、哪些可同步或从哪里复核调时，充足填空串"}]}。每个输入 id 恰好一行，中文简明。不得改写台词、添加情节、调整时钟或输出整套分镜。"#;

fn schedule(ep: &Value) -> Vec<Value> {
    let mut rows = Vec::new();
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (j, s) in b["camera_shots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let start = s["start_ms"].as_u64().unwrap_or_default();
            let ms = s["duration_ms"].as_u64().unwrap_or_default();
            let mut row = json!({"id":format!("{}.{}",i+1,j+1),"start_ms":start,
                "end_ms":start.saturating_add(ms),"frame":s["frame"],"purpose":s["purpose"]});
            for key in ["voices", "silent_ms", "physical_events"] {
                if let Some(v) = s
                    .get(key)
                    .filter(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
                {
                    row[key] = v.clone();
                }
            }
            if j == 0 {
                row["opening"] = b["opening_frame_mode"].clone();
                if let Some(events) = b["physical_events"].as_array().filter(|a| !a.is_empty()) {
                    row["task_events"] = json!(events);
                }
            }
            rows.push(row);
        }
    }
    rows
}

#[derive(Deserialize)]
struct Estimate {
    id: String,
    minimum_ms: Option<u64>,
    natural_ms: Option<u64>,
    sequence: String,
    reason: String,
    #[serde(default)]
    adjust: String,
}

fn parse(raw: &Value) -> Result<BTreeMap<String, Estimate>, String> {
    let mut out = BTreeMap::new();
    for entry in raw["shots"].as_array().ok_or("缺少逐镜对时表")? {
        let est: Estimate =
            serde_json::from_value(entry.clone()).map_err(|_| "对时字段格式有误")?;
        if entry.get("minimum_ms").is_none()
            || entry.get("natural_ms").is_none()
            || !matches!((est.minimum_ms, est.natural_ms), (None, None))
                && !matches!((est.minimum_ms,est.natural_ms),(Some(a),Some(b)) if a>0 && b>=a)
            || est.reason.trim().is_empty()
            || est.sequence.trim().is_empty()
            || [&est.sequence, &est.reason, &est.adjust]
                .iter()
                .any(|s| s.chars().count() > 500)
            || out.insert(est.id.clone(), est).is_some()
        {
            return Err("对时报告镜号重复、时间倒置或排演说明无效".into());
        }
    }
    if out.is_empty() {
        return Err("动作对时表为空".into());
    }
    Ok(out)
}

fn resolve(schedule: &[Value], raw: &Value) -> Result<Value, String> {
    let mut estimates = parse(raw)?;
    let mut rows = Vec::new();
    for s in schedule {
        let id = s["id"].as_str().ok_or("缺少摄影镜号")?;
        let est = estimates
            .remove(id)
            .ok_or_else(|| format!("缺少镜头 {id} 的校对"))?;
        let start = s["start_ms"].as_u64().ok_or("缺少开始时刻")?;
        let end = s["end_ms"]
            .as_u64()
            .filter(|&v| v > start)
            .ok_or("镜头时钟无效")?;
        let ms = end - start;
        let status = match (est.minimum_ms, est.natural_ms) {
            (Some(min), _) if ms < min => "short",
            (_, Some(n)) if ms < n => "tight",
            (None, None) => "unknown",
            _ => "fits",
        };
        rows.push(
            json!({"id":id,"start_ms":start,"end_ms":end,"available_ms":ms,"status":status,
            "minimum_ms":est.minimum_ms,"natural_ms":est.natural_ms,"sequence":est.sequence,
            "reason":est.reason,"adjust":est.adjust}),
        );
    }
    if !estimates.is_empty() || rows.is_empty() {
        return Err("对时镜号与原分镜不符".into());
    }
    Ok(json!({"status":"reviewed","shots":rows}))
}

/// 仅把紧张镜头的必要动作交给提示词与终审，时间建议只展示给制片人。
fn attach(ep: &mut Value, report: Value) {
    if let Some(tasks) = ep["video_15s_blocks"].as_array_mut() {
        for (i, b) in tasks.iter_mut().enumerate() {
            if let Some(obj) = b.as_object_mut() {
                obj.remove("action_timing_notes");
            }
            let prefix = format!("{}.", i + 1);
            let notes: Vec<_> = report["shots"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| {
                    s["status"] != "fits"
                        && s["id"].as_str().is_some_and(|v| v.starts_with(&prefix))
                })
                .map(|s| {
                    format!(
                        "第{}镜{}毫秒，核对动作顺序及落点，保持导演切点，不照抄校对意见：{}",
                        &s["id"].as_str().unwrap()[prefix.len()..],
                        s["available_ms"],
                        s["sequence"].as_str().unwrap()
                    )
                })
                .collect();
            if !notes.is_empty() {
                b["action_timing_notes"] = json!(notes);
            }
        }
    }
    ep["action_timing_review"] = report;
}

pub(in crate::drama) async fn review(client: &LLMClient, ep_num: u32, ep: &mut Value) {
    let shots = schedule(ep);
    let user = format!("id 为任务号.镜号。按顺序核对以下摄影镜头。{}", json!(shots));
    let report = match client
        .checked_json(
            "reasoning",
            &format!("drama_action_timing_ep{ep_num:02}"),
            ROLE,
            &user,
            16384,
            |v| parse(v).map(|_| ()),
        )
        .await
    {
        Ok(raw) => resolve(&shots, &raw)
            .unwrap_or_else(|message| json!({"status":"unavailable","message":message})),
        Err(_) => {
            json!({"status":"unavailable","message":"模型未交付有效的逐镜动作校对，请查看本集编译日志。"})
        }
    };
    attach(ep, report);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::screenplay::{self, cache, ScriptCompileConfig, VERSION};

    fn episode() -> Value {
        json!({"director_version":VERSION,"video_15s_blocks":[{
            "director_version":VERSION, "row_id":"a","generation_duration_sec": 8,
            "camera_shots":[
                {"frame":"注视","start_ms":0,"duration_ms":2800},
                {"frame":"接力","start_ms":2800,"duration_ms":1600,"silent_ms":600}
            ]
        }]})
    }

    fn row(id: &str) -> Value {
        json!({"id":id,"minimum_ms":1300,"natural_ms":1700,"sequence":"先接实再松手",
            "reason":"转换支点","adjust":"核对起姿","start_ms":0,"end_ms":8000,"status":"fits"})
    }

    #[test]
    fn only_screenplay_opt_in_changes_compile_key() {
        let mut cfg: ScriptCompileConfig =
            serde_json::from_value(json!({"screenplayFirst":true})).unwrap();
        assert!(!cfg.action_timing && json!(cfg).get("actionTiming").is_none());
        let root = std::path::Path::new("test-missing-root-timing");
        let key = |c: &ScriptCompileConfig| cache::input_key(c, "", &[], &[], root, root);
        let before = key(&cfg);
        cfg.action_timing = true;
        assert!(screenplay::validate_config(&cfg).is_ok());
        assert_eq!(json!(cfg)["actionTiming"], true);
        assert_ne!(before, key(&cfg));
        cfg.screenplay_first = false;
        assert!(screenplay::validate_config(&cfg).is_err());
    }

    #[test]
    fn director_clock_wins_and_only_relevant_notes_reach_context() {
        let mut ep = episode();
        let original = ep["video_15s_blocks"][0]["camera_shots"].clone();
        let table = schedule(&ep);
        assert_eq!(table[1]["silent_ms"], 600);
        assert!(!json!(table).to_string().contains("generation_duration"));
        let report = resolve(&table, &json!({"shots":[row("1.2"),row("1.1")]})).unwrap();
        let second = &report["shots"][1];
        assert_eq!(report["shots"][0]["status"], "fits");
        assert_eq!(second["status"], "tight");
        assert_eq!(second["available_ms"], 1600);
        assert_eq!(second["end_ms"], 4400);
        attach(&mut ep, report);
        let mut item = json!({});
        screenplay::add_context(&ep["video_15s_blocks"][0], &mut item);
        let notes = item["action_timing_notes"].as_array().unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].as_str().unwrap().contains("1600毫秒"));
        assert!(!item.to_string().contains("1700"));
        assert_eq!(ep["video_15s_blocks"][0]["camera_shots"], original);
        attach(&mut ep, json!({"status":"unavailable"}));
        assert!(ep["video_15s_blocks"][0]
            .get("action_timing_notes")
            .is_none());
    }

    #[test]
    fn estimate_ranges_and_missing_evidence() {
        for (ms, expected) in [
            (1299, "short"),
            (1300, "tight"),
            (1699, "tight"),
            (1700, "fits"),
        ] {
            let s = json!({"id":"1.1","start_ms":0,"end_ms":ms});
            let r = resolve(&[s], &json!({"shots":[row("1.1")]})).unwrap();
            assert_eq!(r["shots"][0]["status"], expected);
        }
        let mut unknown = row("1.1");
        unknown["minimum_ms"] = Value::Null;
        assert!(parse(&json!({"shots":[unknown]})).is_err());
        unknown["natural_ms"] = Value::Null;
        let r = resolve(
            &schedule(&episode()),
            &json!({"shots":[unknown,row("1.2")]}),
        )
        .unwrap();
        assert_eq!(r["shots"][0]["status"], "unknown");
    }

    #[test]
    fn reject_incomplete_ambiguous_or_impossible_estimates() {
        let table = schedule(&episode());
        let mut reversed = row("1.1");
        reversed["natural_ms"] = json!(200);
        for rows in [
            json!([]),
            json!([row("1.2")]),
            json!([row("1.1"), row("1.1")]),
            json!([row("1.1"), row("1.2"), row("2.1")]),
            json!([reversed, row("1.2")]),
        ] {
            assert!(resolve(&table, &json!({"shots":rows})).is_err());
        }
    }

    #[test]
    fn editing_camera_timing_invalidates_estimates() {
        let mut ep = episode();
        ep["action_timing_review"] = json!({"status":"reviewed"});
        cache::stamp(&mut ep, "input".into());
        cache::invalidate_edits(&mut ep);
        assert_eq!(ep["action_timing_review"]["status"], "reviewed");
        ep["video_15s_blocks"][0]["camera_shots"][1]["duration_ms"] = json!(2500);
        cache::invalidate_edits(&mut ep);
        assert_eq!(ep["action_timing_review"], json!({"status":"stale"}));
    }
}
