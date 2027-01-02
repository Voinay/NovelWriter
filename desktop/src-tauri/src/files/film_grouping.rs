//! 按实际段内去重后的图、音、合计、音频时长与提示词预算，在导演原切点间寻找合法分组。
use super::*;
use crate::drama::video_prompt_dialects::sanitize_dialect_prompt;

/// 一镜独立需求。必选和备选在合并前分开，防止次要素材占满位置。
#[derive(Default, Clone)]
pub(crate) struct FramePlan {
    pub(super) card: bool,
    pub(super) required: Vec<String>,
    pub(super) optional: Vec<String>,
    pub(super) declared_order: Vec<String>,
    pub(super) speakers: Vec<String>,
    pub(super) audio: Vec<(String, u64)>,
    pub(super) text: Vec<String>,
    pub(super) space: String,
    pub(super) states: Vec<(String, String)>,
    pub(super) transition: Option<String>,
}

impl FramePlan {
    pub(super) fn add(&mut self, tag: &str, required: bool) {
        if !self.declared_order.iter().any(|s| s == tag) {
            self.declared_order.push(tag.into());
        }
        if required {
            self.optional.retain(|s| s != tag);
        }
        if !self.required.iter().chain(&self.optional).any(|s| s == tag) {
            if required {
                self.required.push(tag.into())
            } else {
                self.optional.push(tag.into())
            }
        }
    }
    pub(super) fn describe(&mut self, name: &str) {
        if !name.trim().is_empty() && !self.text.iter().any(|s| s == name.trim()) {
            self.text.push(name.trim().to_string());
        }
    }
}

/// 一次生成的可执行材料与对应的原始镜头范围。
pub(super) struct Task {
    pub start: usize,
    pub end: usize,
    pub tags: Vec<String>,
    pub audio_ms: u64,
    pub text: Vec<String>,
    pub prompt: String,
}

fn different(a: &FramePlan, b: &FramePlan) -> bool {
    !a.space.is_empty() && !b.space.is_empty() && a.space != b.space
}

// 当前四种目标的参考音频合计秒数与各自的最长生成秒数相同，独立计量，不用目标剪辑时长裁声纹。
fn audio_limit_ms(spec: VideoModelSpec) -> u64 {
    match spec.id {
        "seedance_2_5" => 30_000,
        "happywan" => 45_000,
        _ => 15_000,
    }
}

fn candidate(
    shots: &[Shot],
    plans: &[FramePlan],
    spec: VideoModelSpec,
    lang: &str,
    visual_style: &str,
    start: usize,
) -> Result<Task, String> {
    let mut merged = FramePlan::default();
    let mut audio_ms = 0;
    for p in plans {
        for (key, tag) in &p.states {
            if merged.states.iter().any(|(k, v)| k == key && v != tag) {
                return Err(format!(
                    "同一主体的两个状态不可并用，请为「{key}」选择一个起始状态，变化写入画面或分镜切点"
                ));
            }
        }
        // 同镜内明确设计的双态变化可以共存，跨镜自动合并才需要避开双体。
        merged.states.extend(p.states.iter().cloned());
        for tag in &p.required {
            merged.add(tag, true);
        }
        for tag in &p.optional {
            merged.add(tag, false);
        }
        for name in &p.text {
            merged.describe(name);
        }
        for (voice, duration) in &p.audio {
            if !merged.audio.iter().any(|(k, _)| k == voice) {
                merged.audio.push((voice.clone(), *duration));
                audio_ms += duration;
            }
        }
    }
    let audio: Vec<_> = merged.audio.iter().map(|(t, _)| t.clone()).collect();
    let (n, v) = (merged.required.len(), audio.len());
    let limit = audio_limit_ms(spec);
    if n > spec.max_images || v > spec.max_audios || n + v > spec.max_total_refs || audio_ms > limit {
        let names = merged
            .required
            .iter()
            .chain(audio.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!("参考图 {n}/{}、音色 {v}/{}、合计 {}/{}、音频 {audio_ms}/{limit}ms。{names}。请核对必选项、改用较短音色样本、拆镜或换模型",
            spec.max_images,spec.max_audios,n+v,spec.max_total_refs));
    }
    let room = spec.max_images.min(spec.max_total_refs - v);
    let mut tags = merged.required;
    // 可选项只用剩余位置，不为它们增加生成次数。未采用的项在回执中明示。
    for tag in merged.optional {
        if tags.len() < room {
            tags.push(tag);
        } else {
            merged.text.push(label(&tag).into());
        }
    }
    let mut prompt;
    loop {
        prompt = sanitize_dialect_prompt(
            &format_prompt(shots, plans, &tags, &audio, spec, lang, visual_style),
            spec,
        );
        if prompt.chars().count() <= spec.max_prompt_chars {
            break;
        }
        if tags.len() <= n {
            return Err(format!(
                "完整提示词超过 {} 字符，请保留原稿另行拆镜或更换模型",
                spec.max_prompt_chars
            ));
        }
        merged.text.push(label(&tags.pop().unwrap()).into());
    }
    merged.text.retain(|s| !tags.iter().any(|t| label(t) == s));
    tags.extend(audio);
    Ok(Task {
        start,
        end: start + shots.len(),
        tags,
        audio_ms,
        text: merged.text,
        prompt,
    })
}

fn label(tag: &str) -> &str {
    tag.split_once(':').map_or(tag, |(_, v)| v.trim_end_matches('}'))
}

/// 仅针对本次交付目标，按导演原切点核验，可与引用冲突一并展示。
pub(super) fn timing_issues(shots: &[Shot], spec: VideoModelSpec, cards: bool) -> Vec<String> {
    let mut issues = Vec::new();
    let mut prev = 0;
    for (i, s) in shots.iter().enumerate() {
        let (a, b) = (ms(s.start_sec), ms(s.end_sec));
        let label = format!("第 {} 镜（{}）", i + 1, s.shot_id);
        if a != prev || b <= a || s.visual_action.trim().is_empty() {
            issues.push(format!(
                "{label}画面缺失或时码不连续，请检查分镜，或点击「衔接时码」"
            ));
        }
        let duration = b.saturating_sub(a);
        if duration > i64::from(spec.max_sec) * 1000 && !(cards && crate::files::post::film::is_card(s)) {
            issues.push(format!(
                "{label}长 {} 秒，超出 {} 的单次 {} 秒上限，请拆镜或换模型，已保留原稿",
                sec(duration),
                spec.display_name,
                spec.max_sec
            ));
        }
        prev = b;
    }
    issues
}

/// 在硬限制内保留原切点与总时长，按确定的优先顺序求解。
pub(super) fn groups(
    shots: &[Shot],
    plans: &[FramePlan],
    spec: VideoModelSpec,
    lang: &str,
    visual_style: &str,
) -> AppResult<Vec<Task>> {
    let n = shots.len();
    if n == 0 || n != plans.len() {
        return Err(AppError::invalid("分镜为空或引用计划与镜数不符"));
    }
    let max = i64::from(spec.max_sec) * 1000;
    let mut issues = timing_issues(shots, spec, plans.iter().any(|p| p.card));
    for (i, s) in shots.iter().enumerate() {
        if let Err(e) = candidate(&shots[i..=i], &plans[i..=i], spec, lang, visual_style, i) {
            issues.push(format!(
                "第 {} 镜（{}）无法交付给 {}。{e}",
                i + 1,
                s.shot_id,
                spec.display_name
            ));
        }
    }
    if !issues.is_empty() {
        return Err(AppError::invalid(issues.join("\n")));
    }
    // 同等申请时长和任务数下，优先沿导演明确的空间/时段边界切段，再平衡单段素材负载。
    let mut cost = vec![(0i64, 0usize, 0usize, 0usize, 0usize, 0usize); n + 1];
    let mut next: Vec<Option<Task>> = (0..n).map(|_| None).collect();
    for i in (0..n).rev() {
        let mut crossings = 0;
        let mut scene_changes = 0;
        for j in i..n {
            if j > i && (plans[i].card || plans[j].card) {
                break;
            }
            let duration = ms(shots[j].end_sec) - ms(shots[i].start_sec);
            if duration > max && !plans[i].card {
                break;
            }
            if j > i {
                let left = &plans[j - 1];
                let right = &plans[j];
                let period = |v: &FramePlan| v.space.split('·').nth(2).map(String::from);
                let declared = |s: &Shot| {
                    s.reference_intent
                        .as_ref()
                        .and_then(|r| r.space_group.as_deref())
                        .is_some_and(|v| !v.trim().is_empty())
                };
                if left.transition.as_deref().is_some_and(|v| !v.trim().is_empty())
                    || (different(left, right)
                        && ((declared(&shots[j - 1]) && declared(&shots[j]))
                            || matches!((period(left),period(right)),(Some(a),Some(b)) if a!=b)))
                {
                    scene_changes += 1;
                }
                crossings += usize::from(different(left, right));
            }
            let task = match candidate(&shots[i..=j], &plans[i..=j], spec, lang, visual_style, i) {
                Ok(t) => t,
                Err(_) => break,
            };
            let (padding, count, changes, peak, cuts, slots) = cost[j + 1];
            let pad = ((duration + 999) / 1000).max(i64::from(spec.min_sec)) * 1000 - duration;
            let score = (
                padding + pad,
                count + 1,
                changes + scene_changes,
                peak.max(task.tags.len()),
                cuts + crossings,
                slots + task.tags.len(),
            );
            if next[i].is_none() || score <= cost[i] {
                cost[i] = score;
                next[i] = Some(task);
            }
        }
    }
    let mut out = vec![];
    let mut i = 0;
    while i < n {
        let task = next[i]
            .take()
            .ok_or_else(|| AppError::invalid("无法在现有切点内完成分组"))?;
        i = task.end;
        out.push(task);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::short_film::tests_p0_production::sample_shots;

    #[test]
    fn voice_duration_count_shared_slots_and_repeated_lines_are_independent() {
        let shots = sample_shots();
        let h3 = resolve_video_model_spec("minimax_h3");
        let mut plans = vec![FramePlan::default(); 2];
        let a = ("@drama{a#voice/c:甲}".to_string(), 8_000);
        let b = ("@drama{b#voice/c:乙}".to_string(), 8_000);
        plans[0].audio = vec![a.clone(), a.clone()];
        plans[1].audio = vec![a.clone()];
        let tasks = groups(&shots, &plans, h3, "zh", "").unwrap();
        assert_eq!(
            (tasks.len(), tasks[0].tags.len(), tasks[0].audio_ms),
            (1, 1, 8000)
        );
        plans[1].audio = vec![b.clone()];
        assert_eq!(groups(&shots, &plans, h3, "zh", "").unwrap().len(), 2);
        plans[1].audio.push(a);
        assert!(groups(&shots, &plans, h3, "zh", "")
            .err()
            .unwrap()
            .message
            .contains("16000/15000"));
        plans[1].audio = (0..4)
            .map(|i| (format!("@drama{{c{i}#voice/c:人{i}}}"), 500))
            .collect();
        assert!(groups(&shots, &plans, h3, "zh", "")
            .err()
            .unwrap()
            .message
            .contains("4/3"));
        let sd = resolve_video_model_spec("seedance_2_5");
        plans[1].required = (0..27).map(|i| format!("@drama{{p{i}:物{i}}}")).collect();
        assert!(groups(&shots, &plans, sd, "zh", "")
            .err()
            .unwrap()
            .message
            .contains("31/30"));
    }
}
