//! 绑定的是短片的写作需要。未知手法、禁用媒介、已选技能和不同稿件各有边界。
use super::*;
use AdaptationGoal::*;

fn plan(goal: AdaptationGoal, raw: &str) -> Idea {
    let mut idea = Idea::parse(raw).unwrap();
    craft::respect_medium(Some(goal), &mut idea);
    idea
}

#[test]
fn fictional_proposals_are_optional_and_independent() {
    let a = plan(Ad, "@虚构 冷面、喜剧\n有一件事");
    let b = plan(Ad, "@虚构 商品\n另一件事");
    let (text, log) = craft::notes(Some(Ad), &a, "", &[]);
    assert!(text.contains("挤眉弄眼") && text.contains("嘴上"));
    assert!(log["applied"][0]["source"] == "jp-deadpan-visual-gag");
    assert_eq!(a.core, "有一件事");
    let (other, _) = craft::notes(Some(Ad), &b, "", &[]);
    assert!(!other.contains("挤眉弄眼") && other.contains("用途"));
    assert!(a.lens.is_empty());
    assert!(Idea::parse("@虚构 冷面").is_err());
    for raw in [
        "无标签",
        "@自创\n新写法",
        "@虚构 另创\n新写法",
        "@据实\n照原话",
    ] {
        let custom = plan(Short, raw);
        assert_eq!(craft::notes(Some(Short), &custom, "", &[]).0, "");
    }
}

#[test]
fn facts_and_silent_cannot_be_overridden_by_a_tag() {
    for goal in [
        Diary, Experiment, Tutorial, Comparison, Tour, Event, Brand, Original,
    ] {
        let take = plan(goal, "@虚构 喜剧 冷面\n我来改编");
        assert_eq!(take.lens, "");
        assert!(craft::menu(Some(goal)).is_empty());
        assert_eq!(craft::notes(Some(goal), &take, "", &[]).0, "");
    }
    assert_eq!(plan(Short, "@喜剧\n记录").lens, "");
    let take = plan(Silent, "@虚构 潜台词 体感\n无言");
    let text = craft::notes(Some(Silent), &take, "", &[]).0;
    assert!(!text.contains("说话") && text.contains("身体"));
    assert!(!craft::menu(Some(Silent)).contains("潜台词"));
}

#[test]
fn manual_first_no_duplicate_or_partial_skill() {
    let a = plan(Short, "@虚构 冷面 冷面 关系\n场面");
    assert_eq!(a.tools.len(), 2);
    let (text, log) = craft::notes(Some(Short), &a, "手选", &["jp-deadpan-visual-gag".into()]);
    assert!(text.starts_with("手选") && !text.contains("挤眉弄眼"));
    assert_eq!(log["applied"][0]["source"], Value::Null);
    let full = "字".repeat(2599);
    assert_eq!(craft::notes(Some(Short), &a, &full, &[]).0, full);
}

#[test]
fn alternate_punctuation_and_same_line_prose_survive() {
    let a = plan(Ad, "@虚构 冷面·物性\n再试一次");
    assert_eq!(a.tools, ["冷面", "物性"]);
    assert_eq!(a.core, "再试一次");
    let b = plan(Short, "@据实：只整理这一句");
    assert!(b.factual && b.core == "只整理这一句");
    assert!(plan(Short, "@纪实\n一句话").factual);
    assert_eq!(
        plan(Ad, "@虚构 体感 还有独创的写法\n留住细节").core,
        "还有独创的写法\n留住细节"
    );
}
#[test]
fn avoid_dialogue_and_duplicate_prompts() {
    for (goal, tag) in [
        (Silent, "@虚构 喜剧"),
        (Silent, "@喜剧"),
        (Ad, "@虚构 无言 潜台词"),
    ] {
        let idea = plan(goal, &format!("{tag}\n一份设计"));
        let (body, _) = craft::notes(Some(goal), &idea, "", &[]);
        assert!(!body.contains("接话") && !body.contains("吐槽"));
    }
    let old = plan(Story, "@喜剧\n一份设计");
    let full = "字".repeat(2600);
    assert_eq!(craft::notes(Some(Story), &old, &full, &[]).0, full);
    assert!(craft::legacy_card(&old, &full).is_null());
}

#[test]
fn bare_pair_needs_explicit_creative_goal() {
    let src = "@悬疑 物性\n给作者的设想";
    let idea = plan(Story, src);
    assert_eq!(idea.tools, ["悬疑", "物性"]);
    assert_eq!(idea.core, "给作者的设想");
    for goal in [Short, Diary, Tutorial] {
        assert!(plan(goal, src).tools.is_empty());
    }
    assert!(plan(Ad, "@悬疑 某种新形式\n细节").tools.is_empty());
    assert!(plan(Story, "@据实\n@悬疑 物性\n文字").tools.is_empty());
}

#[test]
fn independent_second_route_preserves_brief_and_methods_without_either_plot() {
    for goal in [
        Story, Ad, Silent, Short, Diary, Brand, Event, Tutorial, Tour, Experiment, Comparison,
    ] {
        let mut job = Commission {
            goal: Some(goal),
            mode: CreativeMode::Deep,
            kind: "unit_story",
            no_dialogue: goal == Silent,
            lang: "中文",
            pacing: "片长不超过 43 秒",
            target: None,
            context: "两位旧识。保留原定结尾与商品条件。",
            skills: &[],
        };
        let take = plan(goal, "@虚构\n乙策划秘密");
        let first = json!(plan(goal, "@虚构\n甲策划秘密"));
        let open = job.open_route(&first, &take);
        assert_eq!(open, matches!(goal, Story | Ad | Silent | Short));
        let (sys, user) = job.second_prompt(&take, "手选写法", open);
        assert!(sys.contains(job.pacing) && sys.contains("手选写法"));
        let obj: Value = serde_json::from_str(&user).unwrap();
        assert_eq!(obj["制片要求与素材"], job.context);
        assert!(!user.contains("甲策划秘密"));
        assert_eq!(user.contains("乙策划秘密"), !open);
        if open {
            assert_eq!(obj.as_object().unwrap().len(), 1);
            assert!(!sys.contains("乙策划秘密") && !sys.contains("创作设计是素材"));
        }
        let real = plan(goal, "@据实\n实际情况");
        assert!(!job.open_route(&first, &real) && !job.open_route(&json!(real), &take));
        if goal == Short {
            let ambiguous = plan(goal, "没有体裁标签");
            assert!(!job.open_route(&first, &ambiguous));
            assert!(!job.open_route(&json!(ambiguous), &take));
        }
        job.mode = CreativeMode::Standard;
        assert!(!job.open_route(&first, &take));
        assert_eq!(
            job.second_prompt(&take, "卡", false),
            (job.author(&take, "卡"), job.author_input(&take))
        );
    }
}
