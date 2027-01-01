//! 短片创意明文/区块解析器与 R53–R58 历史回包离线回放适配。
//!
//! 关键不变量：
//! 1. 兼容 R53–R58 实证发现的 5 种 `创意｜`/`梗概｜` 标题漂移及无片名回包；
//! 2. 多案切分失败时保留整段原稿并给出明确 `parse_warnings`，绝不静默丢案或硬切乱拼；
//! 3. 同步提供 R53/R54 纯文本票据解析与 R57 围栏 JSON 核查回放，仅供离线验收与兼容导入。

use serde_json::Value;
use std::collections::BTreeMap;

use super::{
    candidate_content_sha256, CandidateReadNote, CandidateRevisionSnapshot, ShortFilmCandidate,
    ShortFilmPitchMode,
};
use crate::novel::json_parser::strip_thinking;
use crate::novel::storage::utc_now_iso;

/// 解析单次创意生成回复（支持单案、双案 `【方案一/二】`、三案 `【方案一/二/三】` 或 `===` 分隔）。
pub fn parse_pitch_reply(raw: &str, mode: ShortFilmPitchMode) -> (Vec<ShortFilmCandidate>, Vec<String>) {
    let cleaned = strip_thinking(raw).trim().to_string();
    let expected = match mode {
        ShortFilmPitchMode::SingleFast | ShortFilmPitchMode::FidelityOnly => 1usize,
        ShortFilmPitchMode::DualCompare => 2usize,
        ShortFilmPitchMode::TripleDeep => 3usize,
    };
    let mut warnings = Vec::new();
    if cleaned.is_empty() {
        warnings.push("模型返回正文为空".into());
        return (vec![], warnings);
    }

    let blocks = if expected == 1 {
        vec![("方案一".to_string(), cleaned.clone())]
    } else {
        split_multi_blocks(&cleaned, expected, &mut warnings)
    };

    let now = utc_now_iso();
    let mut candidates = Vec::with_capacity(blocks.len());
    for (idx, (label, block)) in blocks.into_iter().enumerate() {
        let (title, idea, synopsis) = if !warnings.is_empty() {
            (None, None, block.clone())
        } else {
            extract_idea_and_synopsis(&block, mode == ShortFilmPitchMode::FidelityOnly)
        };
        let body = if synopsis.trim().is_empty() { block.trim().to_string() } else { synopsis };
        let sha = candidate_content_sha256(title.as_deref(), idea.as_deref(), &body);
        let snap = CandidateRevisionSnapshot {
            candidate_rev: 1,
            working_title: title.clone(),
            idea_line: idea.clone(),
            synopsis: body.clone(),
            content_sha256: sha.clone(),
            edited_by_user: false,
            saved_at: now.clone(),
            note: Some("模型初稿".into()),
        };
        candidates.push(ShortFilmCandidate {
            candidate_id: format!("cand-{}", idx + 1),
            slot_label: label,
            working_title: title,
            idea_line: idea,
            synopsis: body,
            raw_text: block,
            candidate_rev: 1,
            content_sha256: sha,
            edited_by_user: false,
            check_findings: vec![],
            revisions: vec![snap],
        });
    }
    (candidates, warnings)
}

fn split_multi_blocks(text: &str, expected: usize, warnings: &mut Vec<String>) -> Vec<(String, String)> {
    let markers = [
        ("方案一", &["【方案一】", "【方案1】", "## 方案一", "### 方案一"][..]),
        ("方案二", &["【方案二】", "【方案2】", "## 方案二", "### 方案二"][..]),
        ("方案三", &["【方案三】", "【方案3】", "## 方案三", "### 方案三"][..]),
    ];
    let mut hits: Vec<(usize, usize, String)> = Vec::new();
    let mut cursor = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = strip_md_decor(line.trim());
        for (lbl, pats) in &markers[..expected.min(3)] {
            if pats.iter().any(|p| trimmed == strip_md_decor(p)) {
                hits.push((cursor, cursor + line.len(), (*lbl).to_string()));
                break;
            }
        }
        cursor += line.len();
    }
    if hits.len() >= 2 {
        let distinct: std::collections::HashSet<_> = hits.iter().map(|h| &h.2).collect();
        if !text[..hits[0].0].trim().is_empty() || distinct.len() != hits.len() {
            warnings.push("编号重复或首案前还有文字，已保留整份原稿供核对".into());
            return vec![("原稿".into(), text.into())];
        }
        let mut out = Vec::new();
        for i in 0..hits.len() {
            let start = hits[i].1;
            let end = if i + 1 < hits.len() { hits[i + 1].0 } else { text.len() };
            let body = text[start..end].trim().to_string();
            if !body.is_empty() {
                out.push((hits[i].2.clone(), body));
            }
        }
        if out.len() != expected || out.len() != hits.len() {
            warnings.push(format!("预期 {expected} 份候选，实际按区块拆出 {} 份，已完整保留原文", out.len()));
            return vec![("原稿".into(), text.into())];
        }
        return out;
    }

    // 回退兼容 R53/R54 的独立行 `===` 分隔符
    let sep_parts: Vec<String> = text
        .lines()
        .fold(vec![Vec::<String>::new()], |mut acc, line| {
            if line.trim() == "===" {
                acc.push(Vec::new());
            } else if let Some(last) = acc.last_mut() {
                last.push(line.to_string());
            }
            acc
        })
        .into_iter()
        .map(|ls| ls.join("\n").trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if sep_parts.len() >= 2 {
        if sep_parts.len() != expected {
            warnings.push(format!("预期 {expected} 份候选，按 `===` 拆出 {} 份，已完整保留原文", sep_parts.len()));
            return vec![("原稿".into(), text.into())];
        }
        let labels = ["方案一", "方案二", "方案三"];
        return sep_parts
            .into_iter()
            .enumerate()
            .map(|(i, b)| (labels.get(i).copied().unwrap_or("方案").to_string(), b))
            .collect();
    }

    warnings.push(format!("未能按【方案一】/【方案二】或 === 拆出 {expected} 份候选，已完整保留整段原稿防止丢字"));
    vec![("整段原稿".into(), text.to_string())]
}

fn strip_md_decor(s: &str) -> String {
    s.trim()
        .trim_start_matches('#')
        .trim()
        .trim_matches('*')
        .trim()
        .to_string()
}

fn extract_title_line(line: &str) -> Option<String> {
    let clean = strip_md_decor(line).replace("**", "");
    for prefix in ["片名｜", "片名|", "片名：", "片名:", "短片片名：", "短片片名:"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            let t = strip_md_decor(rest).trim_matches(['《', '》']).trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

enum HeadingHit {
    Idea(Option<String>),
    Synopsis(Option<String>),
}

fn detect_heading(line: &str) -> Option<HeadingHit> {
    let clean = strip_md_decor(line);
    if clean.is_empty() {
        return None;
    }
    for prefix in ["创意｜", "创意|", "创意：", "创意:"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            let r = rest.trim();
            let is_placeholder = matches!(r, "" | "一句话核心" | "一句话主意" | "核心创意");
            return Some(HeadingHit::Idea((!is_placeholder).then(|| r.to_string())));
        }
    }
    if clean == "创意" {
        return Some(HeadingHit::Idea(None));
    }
    for prefix in ["梗概｜", "梗概|", "梗概：", "梗概:", "核心梗概｜", "核心梗概：", "核心梗概:"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            let r = rest.trim();
            let is_placeholder = r.is_empty()
                || r.starts_with("包含开场")
                || matches!(r, "完整故事" | "完整经过与结局" | "简短完整梗概" | "完整剧情梗概");
            return Some(HeadingHit::Synopsis((!is_placeholder).then(|| r.to_string())));
        }
    }
    if matches!(clean.as_str(), "梗概" | "核心梗概") {
        return Some(HeadingHit::Synopsis(None));
    }
    None
}

/// 兼容 5 种 R53–R58 真实标题漂移，保真单案无 `创意｜` 时整篇留入 `synopsis`。
pub fn extract_idea_and_synopsis(block: &str, fidelity_mode: bool) -> (Option<String>, Option<String>, String) {
    let mut title: Option<String> = None;
    let mut idea_lines: Vec<String> = Vec::new();
    let mut syn_lines: Vec<String> = Vec::new();
    let mut state = 0u8; // 0=pre, 1=idea, 2=synopsis

    for line in block.lines() {
        let trimmed = line.trim();
        if state == 0 && title.is_none() {
            if let Some(t) = extract_title_line(trimmed) {
                title = Some(t);
                continue;
            }
        }
        if let Some(hit) = detect_heading(trimmed) {
            match hit {
                HeadingHit::Idea(inline) => {
                    state = 1;
                    if let Some(v) = inline {
                        idea_lines.push(v);
                    }
                }
                HeadingHit::Synopsis(inline) => {
                    state = 2;
                    if let Some(v) = inline {
                        syn_lines.push(v);
                    }
                }
            }
            continue;
        }
        match state {
            1 => idea_lines.push(line.to_string()),
            2 => syn_lines.push(line.to_string()),
            _ => {}
        }
    }

    let idea = idea_lines.join("\n").trim().to_string();
    let syn = syn_lines.join("\n").trim().to_string();
    if state == 0 || (fidelity_mode && syn.is_empty()) {
        return (title, None, block.trim().to_string());
    }
    let idea_opt = (!idea.is_empty()).then_some(idea);
    let body = if syn.is_empty() { block.trim().to_string() } else { syn };
    (title, idea_opt, body)
}

/// 离线回放辅助：解析 R53/R54 纯文本 `选择｜`/`入围｜`/`甲｜`/`关键｜` 选票。
pub fn parse_legacy_pipe_ballot(
    raw: &str,
    blind_map: &BTreeMap<String, String>,
) -> Result<(String, Option<String>, Option<Vec<String>>, String, BTreeMap<String, CandidateReadNote>), String> {
    let mut choice_lbl: Option<String> = None;
    let mut acceptable: Option<Vec<String>> = None;
    let mut key_reason = String::new();
    let mut notes = BTreeMap::new();

    for line in strip_thinking(raw).lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("选择｜").or_else(|| line.strip_prefix("选择|")) {
            choice_lbl = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("入围｜").or_else(|| line.strip_prefix("入围|")) {
            let r = rest.trim();
            if r == "无" || r.is_empty() {
                acceptable = Some(vec![]);
            } else {
                let mut ids = Vec::new();
                for tok in r.split(['、', ',', '，', ' ']).map(str::trim).filter(|s| !s.is_empty()) {
                    let id = blind_map
                        .get(tok)
                        .ok_or_else(|| format!("入围行包含未知盲标：{tok}"))?;
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
                acceptable = Some(ids);
            }
        } else if let Some(rest) = line.strip_prefix("关键｜").or_else(|| line.strip_prefix("关键|")) {
            key_reason = rest.trim().to_string();
        } else {
            for lbl in ["甲", "乙", "丙"] {
                if let Some(rest) = line
                    .strip_prefix(&format!("{lbl}｜"))
                    .or_else(|| line.strip_prefix(&format!("{lbl}|")))
                {
                    if let Some(cid) = blind_map.get(lbl) {
                        notes.insert(
                            cid.clone(),
                            CandidateReadNote {
                                candidate_id: cid.clone(),
                                highlight: rest.trim().to_string(),
                                gap_or_condition: String::new(),
                                risk_notes: vec![],
                            },
                        );
                    }
                }
            }
        }
    }

    let raw_choice = choice_lbl.ok_or_else(|| "历史选票缺少「选择｜」行".to_string())?;
    let (verdict, pick_id) = match raw_choice.as_str() {
        "无" | "reject" => ("reject".to_string(), None),
        "并列" | "tie" => ("tie".to_string(), None),
        lbl => {
            let id = blind_map
                .get(lbl)
                .ok_or_else(|| format!("选择行包含未知盲标：{lbl}"))?;
            ("pick".to_string(), Some(id.clone()))
        }
    };
    Ok((verdict, pick_id, acceptable, key_reason, notes))
}

/// 离线回放辅助：解析 R57 围栏/裸 JSON 核查回包并映射为四栏只读结构（忽略 `overall_verdict` 阻断）。
pub fn parse_r57_verify_json(raw: &str) -> Result<Value, String> {
    let cleaned = strip_thinking(raw);
    let trimmed = cleaned
        .trim()
        .strip_prefix("```json")
        .or_else(|| cleaned.trim().strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(cleaned.trim())
        .trim();
    let v: Value = serde_json::from_str(trimmed).map_err(|e| format!("核查 JSON 解析失败: {e}"))?;
    if !v.is_object() {
        return Err("核查回包须为 JSON 对象".into());
    }
    Ok(serde_json::json!({
        "protectedChoices": v.get("authorized_creations").cloned().unwrap_or_else(|| serde_json::json!([])),
        "contradictions": v.get("hard_errors").cloned().unwrap_or_else(|| serde_json::json!([])),
        "unverifiedItems": v.get("uncertain_items").cloned().unwrap_or_else(|| serde_json::json!([])),
        "optionalNotes": [],
    }))
}
