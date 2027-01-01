//! 仅短作品使用的策划目录和按需写作摘录。自动选项不读用户目录，不回写项目 Skills。
use super::*;
use crate::novel::{adaptation_goal::AdaptationGoal as Goal, skills_parser::bundled_skill};
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Technique {
    name: String,
    when: String,
    try_it: String,
    source: Option<String>,
    #[serde(default)]
    parts: Vec<String>,
}

static TOOLS: LazyLock<Vec<Technique>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../shared/skills/short-craft.json"
    ))
    .expect("invalid embedded short craft directory")
});

fn creative(goal: Option<Goal>) -> bool {
    matches!(
        goal,
        Some(Goal::Short | Goal::Story | Goal::Ad | Goal::Silent)
    )
}

fn offered(goal: Option<Goal>, name: &str) -> bool {
    creative(goal) && !(goal == Some(Goal::Silent) && matches!(name, "潜台词" | "喜剧"))
}

pub(super) fn menu(goal: Option<Goal>) -> String {
    if !creative(goal) {
        return String::new();
    }
    let menu = TOOLS
        .iter()
        .filter(|t| offered(goal, &t.name))
        .map(|t| format!("{}·{}", t.name, t.when))
        .collect::<Vec<_>>()
        .join("\n");
    format!("先找本篇独特的观看或阅读体验，再按需要查下面的写作工具。按用途挑，不按题材、地区或片长套模板。\n{menu}\n仅在委托允许虚构时，可在首行写 @虚构 加上最能解决具体难点的一两项名称，空格隔开。可以空选或自创。亲历、实用、忠实整理或拿不准时首行写 @据实，不选虚构工具。下一行开始给作者的设计。")
}

fn separator(c: char) -> bool {
    c.is_whitespace() || "，、,+：:|｜/·・;；".contains(c)
}

/// 兼容旧策划常用的 @名称 名称。仅已指定创作类型、且整行都是目录名时认领。
fn legacy_pair(goal: Option<Goal>, take: &mut Idea) {
    if take.factual
        || !take.lens.is_empty()
        || !take.tools.is_empty()
        || !matches!(goal, Some(Goal::Ad | Goal::Story | Goal::Silent))
    {
        return;
    }
    let Some((line, body)) = take.core.split_once('\n') else {
        return;
    };
    let Some(raw) = line.strip_prefix('@') else {
        return;
    };
    let names = raw
        .split(separator)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if names.len() != 2
        || !names
            .iter()
            .all(|name| TOOLS.iter().any(|t| t.name == *name))
    {
        return;
    }
    if let Some(Ok(parsed)) = selection(&format!("@虚构 {raw}\n{body}")) {
        *take = parsed;
    }
}

/// 只有明确授权的策划标签才能开启扩展。无标签时保留原构思，绝不从用户散文猜选项。
pub(super) fn selection(txt: &str) -> Option<AppResult<Idea>> {
    let (line, body) = txt.split_once('\n').unwrap_or((txt, ""));
    let sep = separator;
    let line = line.strip_prefix('@')?.trim_start();
    let (tag, mut rest) = line.split_at(line.find(sep).unwrap_or(line.len()));
    let factual = match tag {
        "据实" => true,
        "虚构" => false,
        _ => return None,
    };
    let mut tools = vec![];
    // 只消费行首识别出的工具，遇到作者自己的描述就停，同行的文字也要交给作者。
    while !factual {
        let tail = rest.trim_start_matches(sep);
        let (name, next) = tail.split_at(tail.find(sep).unwrap_or(tail.len()));
        if !TOOLS.iter().any(|t| t.name == name) {
            break;
        }
        if tools.len() < 2 && !tools.iter().any(|x| x == name) {
            tools.push(name.to_owned());
        }
        rest = next;
    }
    let text = format!("{}\n{}", rest.trim_start_matches(sep), body);
    let core = text.trim();
    if core.is_empty() {
        return Some(Err(AppError::llm("只收到技巧名，没有创作设计")));
    }
    Some(Ok(Idea {
        declared_fiction: !factual,
        factual,
        tools,
        lens: String::new(),
        core: core.into(),
    }))
}

impl Commission<'_> {
    pub(super) fn tool_goal(&self) -> Option<Goal> {
        if self.no_dialogue && creative(self.goal) {
            Some(Goal::Silent)
        } else {
            self.goal
        }
    }
}

fn legacy_hint(take: &Idea, manual: &str) -> String {
    let mut hint = methods::lens(&take.lens, false);
    if !take.tools.is_empty() || hint.chars().count() + manual.chars().count() > 2600 {
        hint.clear();
    }
    hint
}

pub(super) fn legacy_card(take: &Idea, manual: &str) -> Value {
    if legacy_hint(take, manual).is_empty() {
        Value::Null
    } else {
        methods::applied(&take.lens)
    }
}

/// 按内嵌章节名读取完整条目，长篇章法、固定拍数和模型专用指令不随短篇自动启用。
fn extracts(tool: &Technique) -> Vec<&'static str> {
    let Some(raw) = tool.source.as_deref().and_then(bundled_skill) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|l| l.split_once(". **").map(|(_, s)| s))
        .filter(|s| tool.parts.iter().any(|p| s.starts_with(p)))
        .filter_map(|s| s.split_once("**：").map(|(_, body)| body.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

#[derive(Debug, Serialize)]
struct Applied<'a> {
    name: &'a str,
    source: Option<&'a str>,
    excerpt: String,
}

/// 显式技法先占预算。自动只补完整的、不冲突的可选条目，逐路记录作者实际收到的文字。
pub(super) fn notes(
    goal: Option<Goal>,
    take: &Idea,
    manual: &str,
    ids: &[String],
) -> (String, Value) {
    let mut used: Vec<Applied> = vec![];
    let mut text = legacy_hint(take, manual);
    text.push_str(manual);
    let mut remaining = 2600usize.saturating_sub(text.chars().count());
    let visual_only = take.tools.iter().any(|t| t == "无言");
    for name in &take.tools {
        if take.factual || (visual_only && matches!(name.as_str(), "喜剧" | "潜台词")) {
            continue;
        }
        let Some(t) = TOOLS
            .iter()
            .find(|t| &t.name == name && offered(goal, name))
        else {
            continue;
        };
        let mut source = None;
        let mut excerpt = format!("\n{} · {}", t.name, t.try_it);
        let parts = extracts(t);
        if let Some(id) = t.source.as_deref().filter(|id| {
            !parts.is_empty()
                && !ids.iter().any(|s| s == id)
                && !used.iter().any(|other| other.source == Some(*id))
        }) {
            let full = format!("{excerpt}\n{}", parts.join("\n"));
            if full.chars().count() <= remaining.min(1200) {
                source = Some(id);
                excerpt = full;
            }
        }
        let cost = excerpt.chars().count();
        if cost > remaining.min(1200) {
            continue;
        }
        text.push_str(&excerpt);
        remaining -= cost;
        used.push(Applied {
            name: &t.name,
            source,
            excerpt,
        });
    }
    (
        text,
        json!({"requested":take.tools,"manual_ids":ids,"applied":used}),
    )
}

/// 老格式仍支持主动选卡，但资料类和未声明虚构的混合入口不因选卡获得虚构许可。
pub(super) fn respect_medium(goal: Option<Goal>, take: &mut Idea) {
    legacy_pair(goal, take);
    if !take.tools.is_empty()
        || (goal == Some(Goal::Silent) && matches!(take.lens.as_str(), "喜剧" | "潜台词"))
    {
        take.lens.clear();
    } else if (!creative(goal) || goal == Some(Goal::Short))
        && !matches!(
            take.lens.as_str(),
            "纪实" | "说明" | "邀约" | "发现" | "节奏" | "意象"
        )
    {
        take.lens.clear();
    }
}

#[test]
fn catalog_sections_exist_in_embedded_skills() {
    let mut names = std::collections::HashSet::new();
    for t in TOOLS.iter() {
        assert!(names.insert(&t.name));
        assert_eq!(t.source.is_some(), !t.parts.is_empty());
        assert_eq!(extracts(t).len(), t.parts.len(), "{}", t.name);
    }
}
