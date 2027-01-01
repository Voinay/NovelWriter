//! 区分描述物料加工结果的英语分词和剪辑指令。必须同时满足受事、连续语法和物理结果。
use regex::Regex;
use std::sync::LazyLock;

static MATERIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:bunch|bouquet|bundles?|branches|plants?|vines?|stems?|flowers?|hedges?|",
        r"wood|timber|boards?|planks?|paper|sheets?|cloth|fabric|ribbons?|hair|vegetables?|",
        r"onions?|potatoes|carrots?|bread|fruit|meat|dough|wires?|pipes?)",
        r"(?:[ \t]+(?:is|are|was|were|already|freshly|now))?[ \t]+$"
    ))
    .unwrap()
});
static RESULT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^cut[ \t]+to[ \t]+(?:(?:bare|short|long|thin|equal|small|narrow|fine|even|tiny|thick)[ \t]+){0,2}",
        r"(?:sticks|stumps|stems|stubs|lengths|strips|slices|chunks|cubes|squares|slivers|splinters|fragments)\b"
    )).unwrap()
});

/// 只豁免当前命中，标点、句首、显式剪辑词和下一次真实转场仍由主扫描器处理。
pub(super) fn physical_result(before: &str, tail: &str) -> bool {
    RESULT.is_match(tail) && MATERIAL.is_match(before)
}

#[test]
fn keep_camera_edits_around_material_changes() {
    use super::{count_explicit_cut_markers as count, first_explicit_cut_marker as first};
    for raw in [
        "A bunch cut to bare sticks.",
        "The board was cut to equal lengths.",
        "An onion cut to thin slices fills the bowl.",
        "A sheet of paper cut to narrow strips.",
    ] {
        assert_eq!(count(raw), 0);
        assert!(first(raw).is_none());
        assert_eq!(count(&format!("{raw} Cut to the other side.")), 1);
    }
    for raw in [
        "Cut to bare sticks.",
        "A bouquet, cut to bare stems.",
        "A bundle. cut to strips of fabric.",
        "Hard cut to slices.",
        "The board cut to a close-up.",
        "A flower match cut to bare stems.",
        "The camera cuts to thin slices.",
        "A bunch cut to black.",
    ] {
        assert!(count(raw) > 0, "{raw}");
    }
}
