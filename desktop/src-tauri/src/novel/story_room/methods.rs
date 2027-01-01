//! 短篇创作技巧按观众体验组织。策划可不选，作者与试读者各看一面，长篇路径不读取。
use super::*;
use crate::novel::skills_parser::collect_all_skills;

/// 内嵌的短作品技巧与长篇技能发现目录隔离；关联条目仅标明可选的深入技能。
#[derive(Deserialize)]
struct Lens {
    name: String,
    write: String,
    read: String,
    related_skill: Option<String>,
}
static LENSES: std::sync::LazyLock<Vec<Lens>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../shared/skills/short-works.json"
    ))
    .expect("invalid embedded short works skills")
});

/// 只记实际使用的写作启发，相关长篇技能没有被自动开启。
pub(super) fn applied(name: &str) -> Value {
    LENSES.iter().find(|card| card.name == name).map_or(
        Value::Null,
        |card| json!({"name":card.name,"note":card.write,"related_skill":card.related_skill}),
    )
}

/// 工作稿只保留模型主动选的提示名称。未识别的写法不强行改成别的类别。
pub(super) fn lens(name: &str, reading: bool) -> String {
    LENSES
        .iter()
        .find(|l| l.name == name)
        .map(|card| {
            format!(
                "{} · {}",
                card.name,
                if reading { &card.read } else { &card.write }
            )
        })
        .unwrap_or_default()
}

/// 提供创作启发，策划判断是否适合本次委托。实际手法由选中的构思带给作者。
pub(crate) fn menu(goal: Option<AdaptationGoal>) -> String {
    format!(
        "{}\n{}",
        super::prompts::form(goal),
        suggestions(goal, false)
    )
}

/// 仅注入主动选择的写作技能。按阶段和用途过滤，正文之外的技术指令不参与创意投票。
pub(super) fn selected(root: &Path, ids: &[String], planning: bool) -> (String, Vec<String>) {
    let (mut result, mut used) = (String::new(), vec![]);
    let mut budget = 2600usize;
    if ids.is_empty() {
        return (result, used);
    }
    let list = collect_all_skills(root);
    for id in ids {
        let Some(s) = list.iter().find(|s| s.id == *id) else {
            continue;
        };
        if used.contains(id)
            || s.category == "cinema"
            || s.id == "voice-design-acoustic-7d"
            || !s.scopes.iter().any(|t| {
                matches!(t.as_str(), "all" | "writing")
                    || if planning {
                        t == "premise"
                    } else {
                        matches!(t.as_str(), "dialogue" | "rewrite")
                    }
            })
        {
            continue;
        }
        let note = if planning && !s.description.trim().is_empty() {
            &s.description
        } else {
            &s.body
        };
        let prefix = format!("\n{} · ", s.name);
        let available = budget.saturating_sub(prefix.chars().count());
        let excerpt = note
            .chars()
            .take(available.min(if planning { 350 } else { 1200 }))
            .collect::<String>();
        if excerpt.trim().is_empty() {
            continue;
        }
        budget -= prefix.chars().count() + excerpt.chars().count();
        used.push(id.clone());
        result.push_str(&prefix);
        result.push_str(&excerpt);
        if budget == 0 {
            break;
        }
    }
    (result, used)
}

/// 只改变给策划的起点。手法不是白名单，指定技巧、混合题材和自创形式依然可用。
pub(super) fn suggestions(goal: Option<AdaptationGoal>, questions: bool) -> String {
    use AdaptationGoal as Goal;
    let focus: &[&str] = match goal {
        Some(Goal::Diary) => &["纪实", "发现", "余味", "节奏"],
        Some(Goal::Tour | Goal::Experiment | Goal::Tutorial | Goal::Comparison) => {
            &["说明", "发现", "意象", "节奏"]
        }
        Some(Goal::Event | Goal::Brand) => {
            &["邀约", "意象", "发现", "群像", "纪实", "喜剧", "节奏"]
        }
        Some(Goal::Silent) => &[
            "无言", "意象", "发现", "喜剧", "反转", "余味", "节奏", "群像",
        ],
        _ => &[],
    };
    LENSES
        .iter()
        .filter(|m| focus.is_empty() || focus.contains(&m.name.as_str()))
        .map(|m| {
            format!(
                "{} · {}",
                m.name,
                if questions { &m.read } else { &m.write }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn advice_changes_by_medium_and_remains_optional() {
    use AdaptationGoal::*;
    let doc = suggestions(Some(Diary), false);
    let event = suggestions(Some(Event), false);
    assert!(doc.contains("纪实") && !doc.contains("悬疑"));
    assert!(event.contains("意象") && event.contains("邀约"));
    assert!(!suggestions(Some(Experiment), false).contains("商品"));
    assert!(lens("悬疑", false).contains("证据"));
    assert_ne!(
        suggestions(Some(Silent), true),
        suggestions(Some(Silent), false)
    );
    assert_eq!(lens("自创写法", false), "");
}
