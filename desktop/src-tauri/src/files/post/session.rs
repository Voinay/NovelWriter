//! 一次交付只认同一空工程和同一批已完成节点。任何写入失败都不自动重放。
use super::{bridge::Host, timeline::Probes, *};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Session {
    editor: String,
    context: Value,
    version: Value,
    seen: HashMap<String, Value>,
    job: Option<String>,
}

fn conflict() -> AppError {
    AppError::invalid("剪辑工程、画布或已选成片发生变化，已停止自动处理。")
}
fn scope(c: &Value) -> bool {
    c["kind"] == "canvas"
        && ["projectId", "canvasId", "episodeId", "runtimeEpoch"]
            .iter()
            .all(|k| c[k].as_str().is_some_and(|s| !s.is_empty()))
}
fn same(a: &Value, b: &Value) -> bool {
    scope(a)
        && scope(b)
        && [
            "projectId",
            "canvasId",
            "episodeId",
            "runtimeEpoch",
            "projectEpoch",
            "canvasEpoch",
            "modelGeneration",
        ]
        .iter()
        .all(|k| a[k] == b[k])
}

// 浏览器往返会把 5.0 变成 5。只放宽数字表示，禁止增删、隐藏或移动已有轨道。
fn same_seed(a: &Value, b: &Value) -> bool {
    matches(a, b) && matches(b, a)
}

fn matches(plan: &Value, actual: &Value) -> bool {
    match plan {
        Value::Number(n) => actual
            .as_f64()
            .zip(n.as_f64())
            .is_some_and(|(a, b)| (a - b).abs() < 1e-8),
        Value::Object(m) => m.iter().all(|(k, v)| matches(v, &actual[k])),
        Value::Array(a) => actual
            .as_array()
            .is_some_and(|b| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| matches(x, y))),
        _ => plan == actual,
    }
}

impl Session {
    fn read(&self, h: &mut impl Host, name: &str, args: Value) -> AppResult<(Value, Value)> {
        let (v, c) = h.call(name, args, None)?;
        if !same(&self.context, &c) {
            return Err(conflict());
        }
        Ok((v, c))
    }
    fn current(&self, h: &mut impl Host) -> AppResult<Value> {
        let (ed, _) = self.read(h, "video_editor_get", json!({"editorId":self.editor}))?;
        if ed["editorId"] != self.editor || ed["version"] != self.version {
            return Err(conflict());
        }
        Ok(ed)
    }
    fn ready(&mut self, h: &mut impl Host, plan: &Plan) -> AppResult<(usize, Value)> {
        let mut count = 0;
        let mut context = Value::Null;
        let ids = plan.ids();
        for batch in ids.chunks(10) {
            let (d, c) = self.read(
                h,
                "canvas_query",
                json!({"nodeIds":batch,"detail":true,"limit":batch.len()}),
            )?;
            if context.is_object() && context != c {
                return Err(conflict());
            }
            context = c;
            let nodes = d["nodes"].as_array().ok_or_else(conflict)?;
            for id in batch {
                let n = nodes.iter().find(|n| n["id"] == *id).ok_or_else(conflict)?;
                let audio = !plan.shots.iter().any(|s| s.id == *id);
                if n["type"] != if audio { "source-audio" } else { "ai-video" } {
                    return Err(conflict());
                }
                let valid =
                    n["status"] == "success" && n["outputKind"] == if audio { "audio" } else { "video" };
                if let Some(known) = self.seen.get(id) {
                    if !valid || n["nodeHash"] != *known {
                        return Err(conflict());
                    }
                }
                if valid {
                    if n["nodeHash"].as_str().is_none_or(str::is_empty) {
                        return Err(conflict());
                    }
                    self.seen.insert(id.clone(), n["nodeHash"].clone());
                    if !audio {
                        count += 1
                    }
                } else if audio {
                    return Err(AppError::invalid("声音素材未就绪，请检查导入结果"));
                }
            }
        }
        Ok((count, context))
    }

    pub(super) fn step(
        &mut self,
        h: &mut impl Host,
        p: &Plan,
        stopped: impl Fn() -> bool,
    ) -> AppResult<(bool, String)> {
        if let Some(id) = &self.job {
            let (r, _) = self.read(h, "video_editor_export_status", json!({"jobId":id}))?;
            if r["jobId"] != *id || r["editorId"] != self.editor || r["version"] != self.version {
                return Err(conflict());
            }
            return match r["status"].as_str() {
                Some("succeeded") => {
                    self.current(h)?;
                    let (probe, _) = self.read(h, "video_media_probe", json!({"nodeId":r["nodeId"]}))?;
                    if probe["decodable"] != true
                        || probe["duration"]
                            .as_f64()
                            .is_none_or(|t| (t - p.summary.seconds).abs() > 0.1)
                        || ((!p.cues.is_empty() || p.music.is_some() || p.shots.iter().any(|s| s.dialogue))
                            && probe["audioCodec"].as_str().is_none())
                    {
                        return Err(AppError::io("已导出，成片时长或音轨复核失败"));
                    }
                    Ok((
                        true,
                        format!("已保存到画布 · {:.2} 秒 · 请审看切点与混音", p.summary.seconds),
                    ))
                }
                Some("running" | "saving" | "queued" | "pending") => Ok((
                    false,
                    format!(
                        "本地合成 {:.0}% · 请勿切换画布",
                        r["progress"].as_f64().unwrap_or(0.) * 100.
                    ),
                )),
                _ => Err(AppError::io("合成未完成，请在 AI Canvas 查看已保存的剪辑工程")),
            };
        }
        let (windows, c) = h.call("window_list", json!({}), None)?;
        if !self.editor.is_empty() && !same(&self.context, &c) {
            return Err(conflict());
        }
        if !scope(&c) {
            return Ok((false, format!("等待打开导入项目的第 {} 集", p.episode)));
        }
        if windows["windows"]
            .as_array()
            .is_none_or(|w| w.iter().any(|x| x["label"] == "video-editor"))
        {
            return Ok((false, "等待保存并关闭 AI Canvas 剪辑窗口".into()));
        }
        if self.editor.is_empty() {
            let (list, ctx) = h.call("video_editor_list", json!({}), None)?;
            if !same(&ctx, &c) {
                return Err(conflict());
            }
            let id = format!("{}::{}", c["canvasId"].as_str().unwrap(), p.shots[0].id);
            let Some(seed) = list["editors"]
                .as_array()
                .and_then(|a| a.iter().find(|e| e["editorId"] == id && e["name"] == p.name()))
            else {
                return Ok((false, format!("等待导入本次新项目并打开第 {} 集", p.episode)));
            };
            self.context = c;
            self.editor = id;
            self.version = seed["version"].clone();
        }
        let ed = self.current(h)?;
        if !self.version.is_string()
            || ed["anchorNodeId"] != p.shots[0].id
            || !same_seed(&ed["tracks"], &p.empty())
            || ed["output"] != p.output()
            || ed["name"] != p.name()
        {
            return Err(conflict());
        }
        let (n, ctx) = self.ready(h, p)?;
        if n < p.shots.len() {
            return Ok((
                false,
                format!("等待成片 {n}/{} · 仅接收，不触发生成", p.shots.len()),
            ));
        }
        let mut probes = Probes::new();
        for id in p.ids() {
            if stopped() {
                return Err(conflict());
            }
            let (probe, _) = self.read(h, "video_media_probe", json!({"nodeId":id}))?;
            if probe["nodeId"] != id {
                return Err(conflict());
            }
            probes.insert(id, probe);
        }
        let mut adjusted = p.clone();
        let mut budget = 60;
        for (i, shot) in p.shots.iter().enumerate() {
            let available = probes[&shot.id]["duration"].as_f64().unwrap_or(shot.length);
            let shift = timing::source_in(shot, available, timeline::frames(shot) as f64 / 24.);
            let samples: Vec<_> = timing::samples(p, shot).into_iter().map(|t| t + shift).collect();
            if samples.is_empty() || samples.len().div_ceil(6) > budget {
                continue;
            }
            let mut prior: Option<(f64, Vec<u8>)> = None;
            let mut peaks = vec![];
            for times in samples.chunks(6) {
                if stopped() {
                    return Err(conflict());
                }
                budget -= 1;
                let (data, scope) = self.read(
                    h,
                    "video_media_extract_frames",
                    json!({"nodeId":shot.id,"timestamps":times}),
                )?;
                if scope != ctx || data["nodeId"] != shot.id {
                    return Err(conflict());
                }
                let frames: Vec<Vec<u8>> =
                    serde_json::from_value(data["gray"].clone()).map_err(|_| conflict())?;
                if frames.len() != times.len() {
                    return Err(conflict());
                }
                for (j, frame) in frames.into_iter().enumerate() {
                    let at = data["samples"][j]["actualTime"].as_f64().unwrap_or(times[j]);
                    if let Some((prev, old)) = &prior {
                        if (0.05..0.25).contains(&(at - prev)) {
                            peaks.push(((prev + at) * 0.5 - shift, timing::delta(old, &frame)));
                        }
                    }
                    prior = Some((at, frame));
                }
            }
            timing::align(&mut adjusted, i, &peaks);
        }
        let edit = adjusted.assemble(&probes)?;
        self.current(h)?;
        let (_, latest) = self.ready(h, p)?;
        if ctx != latest || stopped() {
            return Err(conflict());
        }
        let (saved, _) = h.call(
            "video_editor_update",
            json!({"editorId":self.editor,"expectedVersion":self.version,
            "tracks":edit["tracks"],"output":edit["output"]}),
            Some(&latest),
        )?;
        if saved["editorId"] != self.editor
            || !saved["version"].is_string()
            || saved["version"] == self.version
        {
            return Err(conflict());
        }
        self.version = saved["version"].clone();
        let verify = self.current(h)?;
        if !matches(&edit, &verify)
            || verify["duration"]
                .as_f64()
                .is_none_or(|d| (d - p.summary.seconds).abs() > 0.05)
        {
            return Err(AppError::io("时间线已写入，回读校验失败，已暂停导出"));
        }
        if p.film.is_some() {
            return Ok((
                true,
                "已写入并回读剪辑时间线。请在 AI-Canvas 审看字幕、裁点和原声后自行导出。".into(),
            ));
        }
        let (_, after) = self.ready(h, p)?;
        if stopped() || latest != after {
            return Err(conflict());
        }
        let (task, _) = h.call(
            "video_editor_export",
            json!({"editorId":self.editor,"expectedVersion":self.version,
            "requestKey":format!("nw-{}",p.signature)}),
            Some(&after),
        )?;
        if task["editorId"] != self.editor || task["version"] != self.version {
            return Err(conflict());
        }
        self.job = Some(task["jobId"].as_str().ok_or_else(conflict)?.to_owned());
        Ok((false, "时间线已核对，正在本地合成".into()))
    }
}
