//! H3 标签段边界。仅折叠主体定义的排版，不移动正文、镜号、对白或声音段。
use regex::Regex;
use std::sync::LazyLock;

static SECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?m)^[ \t]*(subject_definitions|summary|retention_analysis|detailed_description|overall_soundscape|non_diegetic_music):"
).unwrap()
});

/// 只识别实际的画面段，不把定义、空白或独立声音段当作终审基线。
pub(super) fn has_body(text: &str) -> bool {
    static EMPTY_MARKERS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:\s*\[shot\s+\d+\]\s*)*$").unwrap());
    let Some((_, rest)) = text.split_once("detailed_description:") else {
        return false;
    };
    let end = ["overall_soundscape:", "non_diegetic_music:"]
        .iter()
        .filter_map(|key| rest.find(key))
        .min()
        .unwrap_or(rest.len());
    !EMPTY_MARKERS.is_match(rest[..end].trim())
}

/// 兼容标签后另起一行以及逐行定义。出现未知续行时保留原文，由绑定校验报告。
pub(super) fn normalize(text: &str) -> String {
    let mut headers = SECTION.captures_iter(text);
    let Some(start) = headers.next() else {
        return text.into();
    };
    if &start[1] != "subject_definitions" {
        return text.into();
    }
    let Some(next) = headers.next() else {
        return text.into();
    };
    let begin = start.get(0).unwrap().end();
    let end = next.get(0).unwrap().start();
    let section = &text[begin..end];
    let lines: Vec<_> = section
        .lines()
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .collect();
    if lines.is_empty()
        || !section.trim_end().contains('\n')
        || !lines
            .iter()
            .all(|s| s.starts_with("<Subject ") && s.contains("@drama{"))
    {
        return text.into();
    }
    let mut flat = String::new();
    for line in lines {
        if !flat.is_empty() {
            if !flat.ends_with([';', '；']) {
                flat.push(';');
            }
            flat.push(' ');
        }
        flat.push_str(line);
    }
    format!("{} {flat}\n{}", &text[..begin], &text[end..])
}

#[test]
fn folded_definitions_preserve_dialogue_and_section_boundaries() {
    let body="summary: move\ndetailed_description:\n[Shot 1] <Subject 1> <d>别走。</d>\noverall_soundscape: wind";
    let p=format!("subject_definitions:\n<Subject 1> (coat) is @drama{{char-001:甲}}\n<Subject 2> is @drama{{prop-001:灯}}\n\n{body}");
    let out = normalize(&p);
    assert!(out.starts_with("subject_definitions: <Subject 1>"));
    assert!(out.contains("甲}; <Subject 2>"));
    assert!(out.ends_with(body));
    assert_eq!(out, normalize(&out));
    assert!(has_body(&out));
    assert!(!has_body(
        "detailed_description:\n\noverall_soundscape: wind"
    ));
    assert!(!has_body(
        "detailed_description: [Shot 1]  overall_soundscape: wind"
    ));
    assert!(has_body(
        "summary: back. detailed_description: Turn. overall_soundscape: wind"
    ));
    let unknown = p.replace("<Subject 2>", "other:");
    assert_eq!(normalize(&unknown), unknown);
}

/// 只取画面正文，兼容旧单行与逐镜分行，声音和参考说明不能充当画面证据。
pub(super) fn picture_body(text: &str) -> Option<&str> {
    let (_, tail) = text.split_once("detailed_description:")?;
    Some(
        tail.split("overall_soundscape:")
            .next()?
            .split("non_diegetic_music:")
            .next()?
            .trim(),
    )
}

/// 只排版已锁定且镜号完整的画面段。切点和发声模板已展开，不能修复或隐藏冲突。
pub(super) fn layout(text: &str, count: usize) -> String {
    static SHOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[shot\s+\d+\]").unwrap());
    let Some((head, tail)) = text.split_once("detailed_description:") else {
        return text.into();
    };
    let Some((body, sound)) = tail.split_once("overall_soundscape:") else {
        return text.into();
    };
    let marks: Vec<_> = SHOT.find_iter(body).collect();
    if count == 0
        || marks.len() != count
        || !body[..marks[0].start()].trim().is_empty()
        || !marks
            .iter()
            .map(|m| m.as_str())
            .eq((1..=count).map(|i| format!("[Shot {i}]")))
    {
        return text.into();
    }
    let mut out = format!("{head}detailed_description:\n");
    for (i, m) in marks.iter().enumerate() {
        let end = marks.get(i + 1).map_or(body.len(), |next| next.start());
        out.push_str(body[m.start()..end].trim_end());
        out.push('\n');
    }
    format!("{out}overall_soundscape:{sound}")
}

/// 只在新交付的多参考图模式且预算允许时补任务类型。保留已有模式和无图任务。
pub(super) fn reference_mode(text: &str, limit: usize) -> String {
    let Some((defs, rest)) = text.split_once("summary:") else {
        return text.into();
    };
    let Some((summary, _)) = rest.split_once("retention_analysis:") else {
        return text.into();
    };
    let prefix = "[reference generation] ";
    if !defs.trim_start().starts_with("subject_definitions:")
        || !defs.contains("<Subject ")
        || !defs.contains("@drama{")
        || defs.contains("#voice/")
        || summary.trim().is_empty()
        || summary.trim_start().starts_with('[')
        || text.chars().count() + prefix.len() > limit
    {
        return text.into();
    }
    format!("{defs}summary: {prefix}{}", rest.trim_start())
}
