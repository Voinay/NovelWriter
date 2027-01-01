//! 根据场记锚点选取短原文给终审。匹配只负责检索，不能把相似度当作剧情通过的证据。
use serde_json::{json, Value};
use std::collections::HashSet;

const WIDTH: usize = 240;
const LIMIT: usize = 4;

/// 场记锚点只负责检索，不能把模型改写当成引文。
fn anchor_excerpts(chapter: &str, appearance: Option<&Value>) -> Vec<Value> {
    let Some(anchors) = appearance.and_then(|v| v["dramatic_anchors"].as_array()) else {
        return vec![];
    };
    let mut queries: Vec<_> = anchors
        .iter()
        .filter_map(|a| {
            let detail = a["detail"].as_str()?;
            let priority = match a["kind"].as_str()? {
                "turning_point" | "stakes_target" => 0,
                "hazard" => 1,
                "visual_goal" => 2,
                _ => return None,
            };
            let chars: Vec<char> = detail.chars().take(180).collect();
            let grams: HashSet<[char; 4]> = chars
                .windows(4)
                .filter(|s| s.iter().all(|c| c.is_alphanumeric()))
                .map(|s| [s[0], s[1], s[2], s[3]])
                .collect();
            (!grams.is_empty()).then_some((priority, grams))
        })
        .collect();
    if queries.is_empty() {
        return vec![];
    }
    queries.sort_by_key(|q| q.0);
    let mut best = vec![(0, 0, 0, String::new()); queries.len()];
    for (i, line) in chapter.lines().enumerate() {
        let text: Vec<_> = line.chars().collect();
        for start in (0..text.len()).step_by(WIDTH / 2) {
            let slice = &text[start..(start + WIDTH).min(text.len())];
            let grams: HashSet<[char; 4]> =
                slice.windows(4).map(|w| [w[0], w[1], w[2], w[3]]).collect();
            for ((_, query), slot) in queries.iter().zip(&mut best) {
                let score = query.intersection(&grams).count();
                if score >= 2 && score > slot.0 {
                    *slot = (score, i + 1, start, slice.iter().collect());
                }
            }
            if start + WIDTH >= text.len() {
                break;
            }
        }
    }
    let mut picked = Vec::new();
    for (score, line, start, text) in best {
        if score == 0
            || picked
                .iter()
                .any(|(l, s, _): &(usize, usize, String)| *l == line && s.abs_diff(start) < WIDTH)
        {
            continue;
        }
        picked.push((line, start, text));
        if picked.len() == LIMIT {
            break;
        }
    }
    picked.sort_by_key(|v| (v.0, v.1));
    picked
        .into_iter()
        .enumerate()
        .map(|(i, (line, _, text))| json!({"id":i+1,"line":line,"text":text}))
        .collect()
}

// 用人物设定中的关键行动作第二条检索线索。仅选最高匹配的一段，设定与原文明示分开。
fn agency_match(chapter: &str, bible: &Value) -> Option<Value> {
    let grams = |text: &str| {
        text.chars()
            .collect::<Vec<_>>()
            .windows(3)
            .filter(|w| w.iter().all(|c| c.is_alphanumeric()))
            .map(|w| [w[0], w[1], w[2]])
            .collect::<HashSet<_>>()
    };
    let queries: Vec<_> = bible
        .get("characters")
        .or_else(|| bible.get("character_profiles"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c["name"].as_str()?.trim();
            let hint = c["save_the_cat_moment"]
                .as_str()?
                .trim()
                .chars()
                .take(100)
                .collect::<String>();
            if name.is_empty() || hint.is_empty() {
                return None;
            }
            Some((grams(&hint), name, hint))
        })
        .collect();
    if queries.is_empty() {
        return None;
    }
    let mut best = None;
    let mut high = 0;
    for (i, line) in chapter.lines().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        for start in (0..chars.len()).step_by(WIDTH / 2) {
            let text: String = chars[start..(start + WIDTH).min(chars.len())]
                .iter()
                .collect();
            let words = grams(&text);
            for (q, name, hint) in &queries {
                let score = q.intersection(&words).count();
                let threshold = if hint.chars().any(|c| ('一'..='鿿').contains(&c)) {
                    4
                } else {
                    9
                };
                if score >= threshold && score > high {
                    high = score;
                    best = Some(
                        json!({"line":i+1,"text":text,"bible_hint":{"name":name,"action":hint}}),
                    );
                }
            }
            if start + WIDTH >= chars.len() {
                break;
            }
        }
    }
    best
}

/// 最多四段场记引文加一段强相关人物引文，正文仍限制在原来 960 字内。只记录选中行号供回查。
pub(super) fn excerpts(chapter: &str, appearance: Option<&Value>, bible: &Value) -> Vec<Value> {
    let mut rows = anchor_excerpts(chapter, appearance);
    if let Some(extra) = agency_match(chapter, bible) {
        if let Some(hit) = rows
            .iter_mut()
            .find(|r| r["line"] == extra["line"] && r["text"] == extra["text"])
        {
            hit["bible_hint"] = extra["bible_hint"].clone();
        } else {
            let chars = |r: &Value| r["text"].as_str().unwrap_or_default().chars().count();
            if rows.iter().map(chars).sum::<usize>() + chars(&extra) > LIMIT * WIDTH {
                if let Some((idx, _)) = rows.iter().enumerate().max_by_key(|(_, r)| chars(r)) {
                    rows.remove(idx);
                }
            }
            rows.push(extra);
            rows.sort_by_key(|r| r["line"].as_u64());
        }
    }
    for (idx, r) in rows.iter_mut().enumerate() {
        r["id"] = json!(idx + 1);
    }
    rows
}

/// 保留可追溯的终审疑点，错误编号不允许挂到其他镜头。疑点仅进入质量复核。
pub(super) fn conflicts(review: &Value, blocks: &[Value], excerpts: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for c in review["source_conflicts"].as_array().into_iter().flatten() {
        let Some(msg) = c["reason"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(b) = c["block_index"]
            .as_u64()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| blocks.get(i as usize))
        else {
            continue;
        };
        let Some(source) = excerpts.iter().find(|x| x["id"] == c["excerpt_id"]) else {
            continue;
        };
        let issue = json!({"kind":"source_action_conflict","block_key":b["row_id"],"source_line":source["line"],
            "message":format!("{} 与原文第 {} 行可能不符：{}",b["row_id"].as_str().unwrap_or_default(),source["line"],msg.chars().take(160).collect::<String>())});
        if !out.contains(&issue) {
            out.push(issue);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_is_bounded_and_only_real_sources_can_be_cited() {
        let text = format!(
            "一个雨天。\n{}小路挡在渡口边，先推开木筏，再拉住绳子。{}",
            "前".repeat(230),
            "后".repeat(300)
        );
        let app = json!({"dramatic_anchors":[{"kind":"turning_point","detail":"先推开木筏，再拉住绳子。"}]});
        let rows = excerpts(&text, Some(&app), &Value::Null);
        assert_eq!(rows.len(), 1);
        let excerpt = rows[0]["text"].as_str().unwrap();
        assert!(
            text.contains(excerpt)
                && excerpt.contains("先推开木筏，再拉住绳子")
                && excerpt.chars().count() <= WIDTH
        );
        assert!(excerpts("无关的故事", Some(&app), &Value::Null).is_empty());
        let review = json!({"source_conflicts":[{"block_index":1,"excerpt_id":1,"reason":"动作次序反了"},
            {"block_index":0,"excerpt_id":1,"reason":"无镜号"},{"block_index":1,"excerpt_id":7,"reason":"无引文"}]});
        let issues = conflicts(&review, &[json!({"row_id":"task-a"})], &rows);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0]["source_line"], 2);
        assert_eq!(issues[0]["block_key"], "task-a");
    }

    #[test]
    fn a_missing_action_can_be_located_without_treating_the_bible_as_source() {
        let chapter = "她拉住木筏。\n师傅推开门，徒弟把铜牌挂回窗边的铁钩。";
        let bible =
            json!({"characters":[{"name":"师傅","save_the_cat_moment":"把铜牌挂回窗边的铁钩。"}]});
        let rows = excerpts(chapter, None, &bible);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["line"], 2);
        assert!(rows[0]["text"].as_str().unwrap().contains("徒弟把铜牌"));
        assert_eq!(rows[0]["bible_hint"]["name"], "师傅");
        let app = json!({"dramatic_anchors":[{"kind":"turning_point","detail":"徒弟把铜牌挂回窗边的铁钩"}]});
        assert_eq!(excerpts(chapter, Some(&app), &bible).len(), 1);
    }

    #[test]
    fn reported_source_mismatch_requires_review_without_blocking_technical_readiness() {
        use crate::drama::{
            episode_verifier::sync_and_verify_episode_refs,
            video_prompt_adapter::resolve_video_model_spec,
        };
        let mut ep = json!({"video_15s_blocks":[{"row_id":"task-a","production_mode":"dynamic_clip",
            "duration_sec":4,"prompt":"Two people pull on a rope."}]});
        let review =
            json!({"source_conflicts":[{"block_index":1,"excerpt_id":1,"reason":"先后次序相反"}]});
        let rows = [json!({"id":1,"line":12,"text":"她先放开，又拉住绳索。"})];
        let issues = conflicts(&review, ep["video_15s_blocks"].as_array().unwrap(), &rows);
        ep["qa_audit_report"] = json!({"source_conflicts":issues});
        let report = sync_and_verify_episode_refs(
            &mut ep,
            &std::env::temp_dir(),
            &json!({}),
            &json!({}),
            resolve_video_model_spec("minimax_h3"),
        );
        assert_eq!(
            report["continuity_issues"][0]["kind"],
            "source_action_conflict"
        );
        assert_eq!(report["quality_gate_status"], "needs_review");
        assert_eq!(report["technical_render_ready"], true);
    }
}

/// 导演先行的定向改编没有按拍回查原文的上下文。短稿保持原样，长稿在锚点外补首尾，沿用原预算。
pub(super) fn include_source(rows: &mut Vec<Value>, chapter: &str) {
    let chapter = chapter.trim_end();
    if chapter.is_empty() {
        return;
    }
    if chapter.chars().take(WIDTH * LIMIT + 1).count() <= WIDTH * LIMIT
        && !rows.iter().any(|r| r.get("bible_hint").is_some())
    {
        let mut start = 1;
        let mut chunk = String::new();
        rows.clear();
        for (i, line) in chapter.split_inclusive('\n').enumerate() {
            if chunk.is_empty() && line.trim().is_empty() {
                start = i + 2;
                continue;
            }
            if !chunk.is_empty()
                && chunk.chars().count() + line.chars().count() > WIDTH
                && rows.len() + 1 < LIMIT
            {
                rows.push(json!({"id":rows.len()+1,"line":start,"text":chunk.trim_end()}));
                start = i + 1;
                chunk.clear();
            }
            chunk.push_str(line);
        }
        rows.push(json!({"id":rows.len()+1,"line":start,"text":chunk}));
        return;
    }
    let lines: Vec<_> = chapter
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    for (at, tail) in [(lines.first(), false), (lines.last(), true)] {
        let Some(&(i, line)) = at else { continue };
        if rows.len() >= LIMIT {
            break;
        }
        let used = rows
            .iter()
            .filter_map(|r| r["text"].as_str())
            .map(|t| t.chars().count())
            .sum::<usize>();
        let size = WIDTH.min((WIDTH * LIMIT).saturating_sub(used));
        let skip = if tail {
            line.chars().count().saturating_sub(size)
        } else {
            0
        };
        let text: String = line.chars().skip(skip).take(size).collect();
        if !text.is_empty() && !rows.iter().any(|r| r["line"] == i + 1 && r["text"] == text) {
            rows.push(json!({"id":rows.len()+1,"line":i+1,"text":text}));
        }
    }
}
