//! 以分段合同和媒体探测为准。只修剪生成余量，保留完整镜内动作及原声。
use super::*;
use std::collections::HashMap;
pub(super) type Probes = HashMap<String, Value>;

fn audio(id: &str, node: &str, start: f64, len: f64, gain: f64, fade: f64) -> Value {
    let ramp = fade.min(len * 0.25);
    json!({"id":id,"kind":"video","nodeId":node,"timelineStart":start,"sourceIn":0,
        "sourceOut":len,"volume":1,"volumePoints":[{"t":0,"gain":0},{"t":ramp,"gain":gain},
        {"t":len-ramp,"gain":gain},{"t":len-0.000001,"gain":0}]})
}

fn seconds(probes: &Probes, id: &str) -> AppResult<f64> {
    probes
        .get(id)
        .and_then(|p| p["duration"].as_f64())
        .filter(|v| v.is_finite() && *v > 0.01)
        .ok_or_else(|| AppError::invalid("素材时长无效，已停止自动剪辑"))
}

fn music(plan: &Plan, probes: &Probes, starts: &[f64], end: f64) -> AppResult<Vec<Value>> {
    let Some((id, _)) = &plan.music else { return Ok(vec![]) };
    let length = seconds(probes, id)?;
    if length < 1. {
        return Err(AppError::invalid("配乐不足一秒，需更换曲目"));
    }
    let mut ranges = vec![];
    for (i, s) in plan.shots.iter().enumerate() {
        let a = starts[i];
        let b = starts.get(i + 1).copied().unwrap_or(end);
        let gain = if s.quiet {
            0.
        } else if s.dialogue {
            0.085
        } else {
            0.21
        };
        ranges.push((a, b, gain));
    }
    let mut clips = vec![];
    let mut cursor = 0.;
    while end - cursor > 0.01 {
        let span = length.min(end - cursor);
        let mut clip = audio(&format!("music-{}", clips.len()), id, cursor, span, 0.21, 0.7);
        let mut points = vec![(0., 0.), (span - 0.000001, 0.)];
        for &(a, b, gain) in &ranges {
            let (a, b) = ((a - cursor).max(0.), (b - cursor).min(span));
            if b - a < 0.001 {
                continue;
            }
            let edge = (0.24f64).min((b - a) * 0.25);
            points.push((a + edge, gain));
            points.push((b - edge, gain));
            if gain == 0. {
                points.extend([(a, 0.), (b, 0.)]);
            }
        }
        // Duck under foreground events. Merge overlapping dips by taking the quietest gain.
        for c in plan.cues.iter().filter(|c| !c.ambience) {
            let center = c.at - cursor;
            for t in [center - 0.18, center, center + 0.34, center + 0.68] {
                if t > 0.001 && t < span - 0.001 {
                    let base = ranges
                        .iter()
                        .find(|(a, b, _)| *a <= t + cursor && t + cursor < *b)
                        .map(|p| p.2)
                        .unwrap_or(0.);
                    points.push((t, base));
                }
            }
        }
        for (t, g) in &mut points {
            let fade = (*t / 0.65).min((span - *t) / 1.2).clamp(0., 1.);
            *g *= fade;
            if plan.cues.iter().any(|c| !c.ambience && (-0.01..0.36).contains(&(*t + cursor - c.at))) {
                *g *= 0.32;
            }
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ordered: Vec<(f64, f64)> = vec![];
        for (t, g) in points {
            if let Some(prev) = ordered.last_mut().filter(|v| t - v.0 < 0.00001) {
                prev.1 = prev.1.min(g);
            } else {
                ordered.push((t, g))
            }
        }
        // Remove collinear points before enforcing the native 40-point cap.
        while ordered.len() > 40 {
            let removed = (1..ordered.len() - 1)
                .filter(|&i| ordered[i].1 > 0. || (ordered[i - 1].1 == 0. && ordered[i + 1].1 == 0.))
                .min_by(|&a, &b| {
                    let cost = |i: usize| {
                        ((ordered[i].1 - ordered[i - 1].1).abs() + (ordered[i].1 - ordered[i + 1].1).abs())
                            * (ordered[i + 1].0 - ordered[i - 1].0)
                    };
                    cost(a).total_cmp(&cost(b))
                })
                .ok_or_else(|| AppError::invalid("静默段过多，需拆分时间线"))?;
            ordered.remove(removed);
        }
        clip["volumePoints"] =
            Value::Array(ordered.into_iter().map(|(t, g)| json!({"t":t,"gain":g})).collect());
        clips.push(clip);
        if clips.len() > 120 {
            return Err(AppError::invalid("曲目过短，循环次数超过剪辑器限制"));
        }
        cursor += span;
    }
    Ok(clips)
}

impl Plan {
    pub(super) fn assemble(&self, probes: &Probes) -> AppResult<Value> {
        let mut main = vec![];
        let mut starts = vec![];
        let mut trims = vec![];
        let mut cursor = 0.0f64;
        let mut dimensions = None;
        // Preserve both ends of a middle hand-off. Pay for surplus frames only from
        // neighbouring silent handles within this continuous chain, never from dialogue.
        let mut lengths = self.shots.iter().map(|s| (s.length * 24.).round() as i64).collect::<Vec<_>>();
        let mut a = 0;
        while a < self.shots.len() {
            let mut b = a;
            while b + 1 < self.shots.len() && self.shots[b + 1].relay {
                b += 1
            }
            if b > a + 1 && !self.shots[a..=b].iter().any(|s| s.dialogue) {
                let mut handles = [a, b].map(|i| (lengths[i] / 10).min(10));
                for i in a + 1..b {
                    let extra = (seconds(probes, &self.shots[i].id)? * 24.).floor() as i64 - lengths[i];
                    if !(1..=18).contains(&extra) || extra > handles.iter().sum::<i64>() {
                        continue;
                    }
                    let first = (extra / 2).min(handles[0]).max(extra - handles[1]);
                    lengths[a] -= first;
                    lengths[b] -= extra - first;
                    lengths[i] += extra;
                    handles[0] -= first;
                    handles[1] -= extra - first;
                }
            }
            a = b + 1
        }
        for (i, s) in self.shots.iter().enumerate() {
            let available = seconds(probes, &s.id)?;
            let p = &probes[&s.id];
            let dims = (p["width"].as_u64().unwrap_or(0), p["height"].as_u64().unwrap_or(0));
            if p["decodable"] != true
                || dims.0 < 64
                || dims.1 < 64
                || dimensions.replace(dims).is_some_and(|d| d != dims)
            {
                return Err(AppError::invalid("画幅不一致或视频不可解码，请检查成片"));
            }
            if s.dialogue && p["audioCodec"].as_str().is_none() {
                return Err(AppError::invalid("对白镜头缺少音轨，需确认配音后再剪辑"));
            }
            let frames = lengths[i] as f64;
            let len = frames / 24.;
            let extra = available - len;
            if extra < -0.00001 || available - s.length > 0.75 {
                return Err(AppError::invalid(format!("第 {} 段时长与导演稿不符，保留原片等待审看", i + 1)));
            }
            let tail = self.shots.get(i + 1).is_some_and(|v| v.relay);
            // Keep the outgoing hand-off frame. Dialogue is never head-trimmed.
            let trim = if tail && !s.dialogue && !s.relay { (extra.max(0.) * 24.).floor() / 24. } else { 0. };
            starts.push(cursor);
            trims.push(trim);
            main.push(json!({"id":format!("shot-{i}"),"nodeId":s.id,"kind":"video","sourceIn":trim,
                "sourceOut":(trim+len).min(available),"timelineStart":cursor,
                "volume":if s.dialogue {0.88} else {0.48}}));
            cursor += len;
        }
        let (w, h) = dimensions.ok_or_else(|| AppError::invalid("没有成片"))?;
        if cursor > 300.000001 || (cursor - self.summary.seconds).abs() > 1. / 24. {
            return Err(AppError::invalid("时间线超出片长合同"));
        }
        let scale = (1920. / w.max(h) as f64).min(1.);
        let size = |v: u64| ((v as f64 * scale / 2.).round() as u64) * 2;
        let mut mapped = self.clone();
        for c in &mut mapped.cues {
            let i = self.shots.iter().rposition(|s| s.start <= c.at).unwrap_or(0);
            c.at = starts[i] + (c.at - self.shots[i].start - trims[i]).max(0.);
            c.length = c.length.min(starts.get(i + 1).copied().unwrap_or(cursor) - c.at);
        }
        for id in self.ids().iter().skip(self.shots.len()) {
            if probes.get(id).and_then(|v| v["audioCodec"].as_str()).is_none() {
                return Err(AppError::invalid("拟音或配乐缺少可识别的音轨"));
            }
        }
        let score = music(&mapped, probes, &starts, cursor)?;
        let mut fx = vec![];
        let mut ambience = vec![];
        for (i, c) in mapped.cues.iter().enumerate() {
            let span = (seconds(probes, &c.id)? - c.offset).min(c.length).min(cursor - c.at);
            if span < 0.03 {
                continue;
            }
            let (dest, gain, fade) =
                if c.ambience { (&mut ambience, 0.14, 0.32) } else { (&mut fx, 0.38, 0.012) };
            let mut clip = audio(&format!("fx-{i}"), &c.id, c.at, span, gain, fade);
            clip["sourceIn"] = json!(c.offset);
            clip["sourceOut"] = json!(c.offset + span);
            dest.push(clip);
        }
        if main.len() + score.len() + fx.len() + ambience.len() > 120 {
            return Err(AppError::invalid("超过剪辑器 120 片段上限，请拆集"));
        }
        let mut tracks = vec![json!({"id":"main","kind":"video","name":"画面与同期声","clips":main})];
        for (id, name, clips) in
            [("music", "配乐", score), ("room", "环境", ambience), ("foley", "动作拟音", fx)]
        {
            if !clips.is_empty() {
                tracks.push(json!({"id":id,"name":name,"kind":"audio","overlay":true,"clips":clips}));
            }
        }
        Ok(json!({"tracks":tracks,"output":{"width":size(w),"height":size(h),"frameRate":24}}))
    }
}
