//! 镜头切点归一化、RenderLab 固定标题契约与 AI-Canvas 交付标注。
//!
//! 关键不变量：
//! 1. 所有消费端共享唯一的 `ShotDirectivePlan`，H3 第 2 镜起固定输出 `[Shot N] At 00:XX.XXX, the camera cuts to `；
//! 2. 先归一重复入口与比较级方位（`Cut closer/lower/wider/...`），再组合已授权特殊手法，彻底避免双重入口指令；
//! 3. AI-Canvas 分镜表 `transition` 与 `note` 由同一 `ShotDirectivePlan` 驱动，与 H3 正文语义严格一致。

use regex::Regex;
use serde_json::Value;

pub(super) use super::shot_boundary_check::{check_shot_boundaries, validate_shot_directives};
#[cfg(test)]
pub(crate) use super::shot_directives::{
    parse_black_hold_auth, parse_cut_directive, BlackHoldAuth, BlackHoldPosition, CutDirective,
};
pub(crate) use super::shot_directives::{
    interpret_shot, BlackHoldStrength, CutTechnique, EntryCutChoice,
};
use super::shot_directives::{format_sec, is_negated_clause, pos_cn, tech_label};

/// 生成始终兼容下游 RenderLab `_validate` 的锁定镜头标准句首。
pub(super) fn header(i: usize, s: &Value) -> String {
    let ms = s["start_ms"].as_u64().unwrap_or(0);
    if i == 0 {
        "[Shot 1] ".into()
    } else {
        format!("[Shot {}] At 00:{:02}.{:03}, the camera cuts to ", i + 1, ms / 1000, ms % 1000)
    }
}

/// 剥离合法锁定镜头标题（与下游 RenderLab 固定标题契约严格一致）。
pub(super) fn strip_locked_header<'a>(part: &'a str, i: usize, s: &Value) -> Option<&'a str> {
    part.strip_prefix(&header(i, s))
}

/// 仅当转场存在正向切黑条款（排除“禁止切黑 / Do not cut to black”等否定句）时授权片尾零时长切黑剥离。
pub(super) fn authorizes_terminal_black(transition: &str) -> bool {
    let hit_re = Regex::new(r"(?i)(?:硬?切黑|cut\s+to\s+black)").unwrap();
    for clause in transition.split(['，', '。', '；', ',', ';', '.', '\n']) {
        for m in hit_re.find_iter(clause) {
            if !is_negated_clause(&clause[..m.start()], &clause[m.end()..]) {
                return true;
            }
        }
    }
    false
}

fn rewrite_comparative_entry(rest: &str) -> Option<String> {
    let comp_re = Regex::new(
        r"(?i)^(?:hard\s+)?cut\s+((?:(?:a\s+little|slightly)\s+)?)(closer|lower|higher|wider|tighter)\b(\s+to\s+)?"
    ).unwrap();
    let cap = comp_re.captures(rest)?;
    let tail = &rest[cap.get(0).unwrap().end()..];
    if Regex::new(r"(?i)^(?:a\s+)?(?:black|white|darkness|fade)\b").unwrap().is_match(tail) {
        return None;
    }
    let mod_txt = cap.get(1).map_or("", |g| g.as_str()).to_ascii_lowercase();
    let comp = cap.get(2).unwrap().as_str().to_ascii_lowercase();
    let noun = if matches!(comp.as_str(), "lower" | "higher") { "angle" } else { "view" };
    if cap.get(3).is_some() {
        let framing = Regex::new(
            r"(?i)^(?:a|an|the)\s+(?:[a-z-]+\s+){0,4}(?:shot|angle|view|frame|framing|medium|wide|close-?up|medium-?wide|medium-?close|two-?shot|over-the-shoulder)\b"
        ).unwrap();
        if framing.is_match(tail) {
            Some(format!("a {mod_txt}{comp} framing, {tail}"))
        } else {
            Some(format!("a {mod_txt}{comp} {noun} {} {tail}", if noun == "angle" { "on" } else { "of" }))
        }
    } else {
        Some(format!("a {mod_txt}{comp} {noun}{tail}"))
    }
}

fn lowercase_leading_article(s: &str) -> String {
    for art in ["A ", "An ", "The "] {
        if let Some(rest) = s.strip_prefix(art) {
            if rest.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
                return format!("{}{rest}", art.to_ascii_lowercase());
            }
        }
    }
    s.to_string()
}

/// 幂等归一已锁摄影镜头入口重复切镜词：先归一比较级与普通重复入口，再组合已授权特殊手法，保持 RenderLab 固定标题。
pub(super) fn normalize_shot_entry_cuts(block: &Value, body: &str) -> String {
    let Some(shots) = block["camera_shots"].as_array().filter(|a| !a.is_empty()) else { return body.to_string(); };
    let marks: Vec<usize> = Regex::new(r"(?i)\[shot\s+\d+\]").unwrap().find_iter(body).map(|m| m.start()).collect();
    if marks.len() != shots.len() || marks.is_empty() { return body.to_string(); }
    let plain_lead = Regex::new(r"(?i)^(?:hard\s+)?cut\s+to\s+").unwrap();
    let blank_after = Regex::new(r"(?i)^(?:a\s+)?(?:black|white|darkness|fade)\b").unwrap();
    let framing_re = Regex::new(r"(?i)\b(?:shot|close-?up|angle|view|framing|in\s+frame|medium|wide|two-?shot|over-the-shoulder)\b").unwrap();
    let wait_act_re = Regex::new(r"(?i)\b(?:waits?|pauses?|hesitates?|turns?|steps?|walks?|moves?|reaches?|freezes?|for\s+a\s+beat|then)\b").unwrap();
    let new_frame_re = Regex::new(r"(?i)\b(?:frame\s+changes?|changes?\s+to|switches?\s+to|shifts?\s+to|new\s+shot|new\s+angle)\b").unwrap();
    let land_cut = Regex::new(r"(?i)([;,]\s*)(?:the\s+)?(?:hard\s+)?cut\s+lands\b").unwrap();
    let temporal_after = Regex::new(r"(?i)^(?:as|when|just\s+as|right\s+as|at\s+the\s+moment)\b").unwrap();
    let mut out = String::with_capacity(body.len());
    out.push_str(&body[..marks[0]]);
    for (i, shot) in shots.iter().enumerate() {
        let part = &body[marks[i]..marks.get(i + 1).copied().unwrap_or(body.len())];
        if i == 0 { out.push_str(part); continue; }
        let locked = header(i, shot);
        let Some(rest) = part.strip_prefix(&locked) else { out.push_str(part); continue; };
        let plan = interpret_shot(shot);
        let active_special = match plan.entry_cut {
            EntryCutChoice::Special(t) if plan.conflicts.is_empty() && !plan.forbidden_cuts.contains(&t) => Some(t),
            _ => None,
        };
        // 阶段 1：先剥离已授权特殊切法前缀，再统一归一比较级方位与普通重复 `Cut to`。
        let after_tech = if let Some(tech) = active_special {
            let (en, _, _) = tech_label(tech);
            let tech_re = Regex::new(&format!(r"(?i)^{en}\s+cut\s+to\s+")).unwrap();
            tech_re.find(rest).filter(|m| !blank_after.is_match(&rest[m.end()..])).map_or(rest, |m| &rest[m.end()..])
        } else {
            rest
        };
        let normalized_entry = if let Some(comp) = rewrite_comparative_entry(after_tech) {
            comp
        } else if let Some(m) = plain_lead.find(after_tech).filter(|m| !blank_after.is_match(&after_tech[m.end()..])) {
            after_tech[m.end()..].to_string()
        } else {
            after_tech.to_string()
        };
        // 阶段 2：在已归一的景别/方位短语前幂等组合已授权的特殊手法视觉关系。
        let rewritten = if let Some(tech) = active_special {
            let (cue, already) = match tech {
                CutTechnique::Match => ("a graphic-matched framing, ", Regex::new(r"(?i)^(?:a\s+)?(?:graphic|shape|visual(?:ly)?)[- ]matched\b").unwrap().is_match(&normalized_entry)),
                CutTechnique::Jump => ("an abrupt temporal jump along the same axis, ", Regex::new(r"(?i)^an?\s+abrupt\s+temporal\s+jump\b").unwrap().is_match(&normalized_entry)),
                CutTechnique::Smash => ("an abrupt high-contrast impact frame, ", Regex::new(r"(?i)^an?\s+abrupt\s+high-contrast\s+impact\b").unwrap().is_match(&normalized_entry)),
            };
            if already || blank_after.is_match(&normalized_entry) {
                normalized_entry
            } else {
                format!("{cue}{}", lowercase_leading_article(&normalized_entry))
            }
        } else {
            normalized_entry
        };
        let first_stop = rewritten.find(['.', '\n']).into_iter().chain(rewritten.find("<d>")).min().unwrap_or(rewritten.len());
        let (first_clause, tail) = rewritten.split_at(first_stop);
        let fixed_first = if let Some(cap) = land_cut.captures(first_clause) {
            let m = cap.get(0).unwrap();
            let before_m = &first_clause[..m.start()];
            let after_m = first_clause[m.end()..].trim_start();
            if framing_re.is_match(before_m) && !wait_act_re.is_match(before_m)
                && temporal_after.is_match(after_m) && !new_frame_re.is_match(after_m)
                && crate::drama::prompt_metrics::count_explicit_cut_markers(first_clause) == 1
            {
                land_cut.replace(first_clause, "${1}the new angle lands").into_owned()
            } else { first_clause.to_string() }
        } else { first_clause.to_string() };
        out.push_str(&locked);
        out.push_str(&fixed_first);
        out.push_str(tail);
    }
    out
}

/// 抽取任务内已授权/禁止的特殊切镜手法与黑场约束，供 AI-Canvas 分镜表交付字段核对（与 H3 共享同一 `ShotDirectivePlan`）。
pub(crate) fn shot_delivery_notes(block: &Value) -> (Vec<String>, Vec<String>) {
    let (mut trans_tags, mut note_tags) = (Vec::new(), Vec::new());
    for (i, shot) in block["camera_shots"].as_array().into_iter().flatten().enumerate() {
        let num = i + 1;
        let plan = interpret_shot(shot);
        let has_special = matches!(plan.entry_cut, EntryCutChoice::Special(_)) && plan.conflicts.is_empty();
        if i > 0 {
            if let EntryCutChoice::Special(t) = plan.entry_cut {
                if plan.conflicts.is_empty() && !plan.forbidden_cuts.contains(&t) {
                    let (en, cn, _) = tech_label(t);
                    let tag = format!("镜{num} {cn} ({en} cut)");
                    trans_tags.push(tag.clone());
                    note_tags.push(tag);
                }
            }
            for &ft in &plan.forbidden_cuts {
                let (_, _, short_cn) = tech_label(ft);
                if has_special {
                    note_tags.push(format!("镜{num} 禁{short_cn}"));
                } else {
                    note_tags.push(format!("镜{num} 常规切（禁{short_cn}）"));
                }
            }
        }
        for ev in &plan.black_holds {
            let kind = if ev.strength == BlackHoldStrength::Required { "要求黑场" } else { "允许黑场" };
            let dur = ev.duration_ms.map(format_sec).unwrap_or_else(|| "未定".into());
            note_tags.push(format!("镜{num} {kind}({} {dur})", pos_cn(ev.position)));
        }
        if plan.forbid_black_hold {
            note_tags.push(format!("镜{num} 禁黑场"));
        }
    }
    (trans_tags, note_tags)
}

/// 在终审前执行只读程序预检，仅在存在未解决的切点/对白/黑场/指令冲突问题时生成精确定位提示供终审对症处理。
pub(in crate::drama) fn pre_critic_diagnostics(ep: &Value) -> Vec<String> {
    if !super::is_supported_version(&ep["director_version"]) { return Vec::new(); }
    let mut notes = Vec::new();
    for (i, b) in ep["video_15s_blocks"].as_array().into_iter().flatten().enumerate() {
        if let Err(err) = super::native::check(b) {
            let trans = b["transition"].as_str().unwrap_or("");
            notes.push(format!(
                "T{:02} 程序预检未通过：{err}（锁定转场：{trans}；若仅为正文措辞问题请针对具体镜号用 shot_edits 修正，若确需更改镜头/时序/声源请列入 director_conflicts）",
                i + 1
            ));
        }
    }
    notes
}
