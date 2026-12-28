//! 只归一化能用完整结构或已锁镜头证明的回显。不得推断缺失的动作、声音或新切点。
use regex::Regex;
use serde_json::Value;

/// 旧输入字段偶尔被当成整组输出键。只有唯一、顺序完整的整稿才能转成 prompt。
pub(super) fn recover(raw: &str) -> Option<String> {
    let mut text = raw.trim().to_owned();
    if !text.starts_with("subject_definitions:") {
        return None;
    }
    if !text.contains("detailed_description:") {
        let at = text.find("[Shot 1] ")?;
        if !text[..at].trim_end_matches([' ', '\t']).ends_with('\n') {
            return None;
        }
        text.insert_str(at, "detailed_description:\n");
    }
    let mut remaining = text.as_str();
    for key in [
        "subject_definitions:",
        "summary:",
        "retention_analysis:",
        "detailed_description:",
        "overall_soundscape:",
        "non_diegetic_music:",
    ] {
        if text.matches(key).count() != 1 {
            return None;
        }
        let (prev, next) = remaining.split_once(key)?;
        if key != "subject_definitions:" && prev.trim().is_empty() {
            return None;
        }
        if key == "detailed_description:" && !next.trim_start().starts_with("[Shot 1] ") {
            return None;
        }
        remaining = next;
    }
    if remaining.trim().is_empty() {
        return None;
    }
    Some(text)
}

/// 局部修订偶尔在画面前重复已锁时间。仅消去同镜相同的切点模板一次。
pub(super) fn strip_echo<'a>(body: &'a str, i: usize, locked: &str) -> &'a str {
    if i == 0 {
        return body;
    }
    let Some((_, cut)) = locked.split_once("] ") else {
        return body;
    };
    let alias = cut.replace(", the camera cuts to ", ", cut to ");
    if body == cut.trim_end() || body == alias.trim_end() {
        return "";
    }
    body.strip_prefix(cut)
        .or_else(|| body.strip_prefix(&alias))
        .unwrap_or(body)
}

/// 逐镜核对展开后的完整正文，不接受仅子串、别镜同文或覆盖掉局部修改的整稿。
pub(super) fn agrees(full: &str, local: &str, patches: &[Value]) -> bool {
    fn parts(p: &str) -> Option<Vec<&str>> {
        let body = p
            .split_once("detailed_description:")?
            .1
            .split_once("overall_soundscape:")?
            .0;
        Some(body.split("[Shot ").skip(1).map(str::trim).collect())
    }
    let (Some(a), Some(b)) = (parts(full), parts(local)) else {
        return false;
    };
    a.len() == b.len()
        && patches.iter().all(|edit| {
            edit["shot"]
                .as_u64()
                .and_then(|n| n.checked_sub(1))
                .is_some_and(|i| {
                    a.get(i as usize)
                        .is_some_and(|s| Some(s) == b.get(i as usize))
                })
        })
}

/// 末镜保持到结束后的剪辑指示属于任务边界。转场必须独立正向证明这是出口（否定句如“禁止切黑/Do not cut to black”绝不授权）。
pub(super) fn terminal(transition: &str, body: &str) -> Option<usize> {
    if super::cut_boundary::authorizes_terminal_black(transition) {
        let black_tail = Regex::new(
            r"(?i)(?:,\s*then|\.\s*Then)\s+(?:hard\s+)?cut\s+to\s+black(?:\s+at\s+the\s+(?:end|endpoint))?(?:\s+without\s+adding\s+(?:a\s+)?black(?:\s+hold|\s+frame|\s+duration)?)?\.\s*$"
        ).unwrap();
        if let Some(m) = black_tail.find(body) {
            let last = body[..m.start()].rsplit_once("[Shot ")?.1;
            if last.contains("] ") && last.matches("<d>").count() == last.matches("</d>").count() {
                return Some(m.start());
            }
        }
    }
    let exit=Regex::new(r"(?i)(?:^|[，。；,;]\s*)(?:硬切(?:结束|收尾)|(?:end|finish) (?:on|with) a hard cut)[。.!！\s]*$").unwrap();
    if !exit.is_match(transition) {
        return None;
    }
    let suffix =
        Regex::new(r"(?i)\bthrough the end(,\s+then (?:end on a )?hard cut)\.\s*$").unwrap();
    let m = suffix.captures(body)?.get(1)?;
    let last = body[..m.start()].rsplit_once("[Shot ")?.1;
    if !last.contains("] ") || last.matches("<d>").count() != last.matches("</d>").count() {
        return None;
    }
    Some(m.start())
}

pub(in crate::drama) use super::cut_boundary::pre_critic_diagnostics;

#[cfg(test)]
mod tests {
    use super::super::{edits::materialize, native, revisions, VERSION};
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        json!({"director_version":VERSION,"transition":"镜头到此，硬切结束。",
            "camera_shots":[{"start_ms":0},{"start_ms":3400}],
            "prompt":"subject_definitions: door\nsummary: opens\nretention_analysis: keep hinges\ndetailed_description:\n[Shot 1] A latch.\n[Shot 2] At 00:03.400, the camera cuts to a door.\noverall_soundscape: rain\nnon_diegetic_music: N/A"})
    }

    #[test]
    fn envelope_must_be_complete_with_matching_edits_at_correct_shot() {
        let b = fixture();
        let full = b["prompt"]
            .as_str()
            .unwrap()
            .replace("rain", "wind")
            .replace("A latch.", "A bolt.");
        let alias = full.replace("detailed_description:\n", "");
        let row = json!({"block_index":1,"needs_rewrite":true,"prompt_prefix":alias,
            "shot_edits":[{"shot":1,"body":"A bolt."}]});
        let mut result = json!({"blocks":[row]});
        revisions::normalize(&mut result);
        let normalized = &result["blocks"][0];
        assert_eq!(materialize(&b, normalized).unwrap()["prompt"], full);
        for wrong in [
            json!({"shot":2,"body":"A bolt."}),
            json!({"shot":1,"body":"A bolt"}),
            json!({"shot":1,"body":"Locked."}),
        ] {
            let mut r = normalized.clone();
            r["shot_edits"][0] = wrong;
            assert!(materialize(&b, &r).is_err());
        }
        for bad in [
            alias.replace("overall_soundscape:", ""),
            alias.replace("summary:", "summary: summary:"),
            alias.replace("\n[Shot 1]", " [Shot 1]"),
            String::from("summary: only"),
        ] {
            assert!(recover(&bad).is_none());
        }
        let mut canonical = json!({"blocks":[{"needs_rewrite":true,"prompt":alias}]});
        revisions::normalize(&mut canonical);
        assert_eq!(canonical["blocks"][0]["prompt"], full);
        let mut ambiguous = json!({"blocks":[row]});
        ambiguous["blocks"][0]["prompt"] = json!(full);
        revisions::normalize(&mut ambiguous);
        assert!(super::super::guard_revisions(
            &b,
            &ambiguous,
            ambiguous["blocks"].as_array().unwrap()
        )
        .is_err());
    }

    #[test]
    fn only_an_exact_locked_cut_may_be_collapsed() {
        let b = fixture();
        let edit = |body: &str| materialize(&b, &json!({"shot_edits":[{"shot":2,"body":body}]}));
        let cut = "At 00:03.400, the camera cuts to ";
        let echoed = edit(&format!("{cut}a door.")).unwrap();
        assert_eq!(echoed["prompt"], b["prompt"]);
        assert!(edit(cut).is_err());
        for wrong in [
            "At 00:03.401, the camera cuts to a door.",
            "She slips. Hard cut to a door.",
        ] {
            let mut result = b.clone();
            result["prompt"] = edit(wrong).unwrap()["prompt"].clone();
            assert!(native::check(&result).unwrap_err().contains("多出切点"));
        }
    }

    #[test]
    fn terminal_echo_does_not_excuse_real_cuts_or_edit_speech() {
        let mut b = fixture();
        let base = b["prompt"]
            .as_str()
            .unwrap()
            .replace("a door.", "a door. Hold through the end.");
        for tail in [", then hard cut.", ", then end on a hard cut."] {
            let p = base.replace("the end.", &format!("the end{tail}"));
            assert_eq!(native::clean_transition(&b, p), base);
        }
        for text in [
            "through the end, then hard cut to black.",
            "through the end, then hard cut. She turns.",
            "<d>through the end, then hard cut.</d>",
            "Hard cut.",
        ] {
            let p = base.replace("through the end.", text);
            assert_eq!(native::clean_transition(&b, p.clone()), p);
        }
        b["transition"] = json!("渐隐");
        let p = base.replace("the end.", "the end, then hard cut.");
        assert_eq!(native::clean_transition(&b, p.clone()), p);
    }
}
