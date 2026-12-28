//! 资产去重与准入守卫：防止道具爆炸、同义词重复建卡、重复换装与泛滥状态变体。
//!
//! 职责边界：
//! 1. `prop_names_match`：识别词序调换与常见同义词尾（如 `剑士见习徽记` / `见习剑士别针` / `剑士见习徽针`）；
//! 2. `should_admit_prop`：过滤低重要度一次性杂物，只保留武器、标志性装备与跨章复用核心道具；
//! 3. `variant_names_overlap` / `outfit_duplicates_default`：拦截雷同状态变体及与默认常服高度重合的冗余换装。

use serde_json::{json, Value};
use std::collections::HashSet;

/// 单次初始美术提炼最多保留的核心道具数（聚焦武器与主线复用道具）。
pub const MAX_INITIAL_HERO_PROPS: usize = 8;
/// 单章场记每章最多新增的核心道具数（避免一次性纸片/背景件刷屏）。
pub const MAX_NEW_PROPS_PER_CHAPTER: usize = 3;
/// 单件道具最多保留的剧烈形态变化数（普通动作过程不建状态卡）。
pub const MAX_PROP_STATE_VARIANTS: usize = 2;

const PROP_SYNONYM_TAILS: &[(&str, &str)] = &[
    ("徽针", "徽记"),
    ("别针", "徽记"),
    ("胸针", "徽记"),
    ("徽章", "徽记"),
    ("纹章", "徽记"),
    ("令牌", "牌"),
    ("腰牌", "牌"),
    ("玉佩", "佩"),
    ("吊坠", "坠"),
];

const OUTFIT_DELTA_MARKERS: &[&str] = &[
    "烧", "焦", "破", "裂", "撕", "血", "湿", "泥", "黑灰", "沾灰", "战损",
    "礼服", "夜行", "铠甲", "战甲", "甲胄", "盔甲", "斗篷", "披风", "睡衣", "囚服", "便装", "伪装", "蒙面",
];

fn strip_parens_and_punct(raw: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for ch in raw.trim().chars() {
        match ch {
            '（' | '(' | '【' | '[' => depth += 1,
            '）' | ')' | '】' | ']' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            ' ' | '\t' | '·' | '•' | '-' | '_' | '的' | '之' | '、' | '，' | ',' => {}
            _ => out.push(ch.to_ascii_lowercase()),
        }
    }
    out
}

/// 归一化道具名称：剥离括号注释、标点与常见同义后缀，用于跨章防重。
pub fn normalize_prop_key(name: &str) -> String {
    let mut s = strip_parens_and_punct(name);
    for (from, to) in PROP_SYNONYM_TAILS {
        if let Some(prefix) = s.strip_suffix(from) {
            if !prefix.is_empty() {
                s = format!("{prefix}{to}");
                break;
            }
        }
    }
    s
}

fn char_jaccard(a: &str, b: &str) -> f64 {
    let sa: HashSet<char> = a.chars().collect();
    let sb: HashSet<char> = b.chars().collect();
    let union = sa.union(&sb).count();
    if union == 0 {
        return 0.0;
    }
    sa.intersection(&sb).count() as f64 / union as f64
}

fn bigram_overlap_ratio(base: &str, candidate: &str) -> f64 {
    let to_bigrams = |s: &str| -> HashSet<(char, char)> {
        let chars: Vec<char> = s.chars().collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let bg_a = to_bigrams(base);
    let bg_b = to_bigrams(candidate);
    let denom = bg_a.len().min(bg_b.len());
    if denom < 4 {
        return 0.0;
    }
    bg_a.intersection(&bg_b).count() as f64 / denom as f64
}

fn single_prop_key_match(a_raw: &str, b_raw: &str) -> bool {
    let a = a_raw.trim();
    let b = b_raw.trim();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b || a.contains(b) || b.contains(a) {
        return true;
    }
    let na = normalize_prop_key(a);
    let nb = normalize_prop_key(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb || (na.chars().count() >= 3 && nb.chars().count() >= 3 && (na.contains(&nb) || nb.contains(&na))) {
        return true;
    }
    na.chars().count() >= 4 && nb.chars().count() >= 4 && char_jaccard(&na, &nb) >= 0.72
}

/// 判断候选道具名是否与已有道具（或其别名）指代同一物品，支持词序互换与同义词尾归并。
pub fn prop_names_match(existing_name: &str, aliases: &[String], candidate: &str) -> bool {
    if single_prop_key_match(existing_name, candidate) {
        return true;
    }
    aliases.iter().any(|al| single_prop_key_match(al, candidate))
}

/// 命中重复道具时，将新称呼追加到已有道具的 `aliases` 中，避免后续分镜引用丢失。
pub fn record_prop_alias(existing_prop: &mut Value, candidate: &str) {
    let cand = candidate.trim();
    let cur = existing_prop.get("name").and_then(Value::as_str).unwrap_or("").trim();
    if cand.is_empty() || cand == cur {
        return;
    }
    let mut aliases: Vec<String> = existing_prop
        .get("aliases")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    if !aliases.iter().any(|a| a.trim() == cand) {
        aliases.push(cand.to_string());
        existing_prop["aliases"] = json!(aliases);
    }
}

/// 道具准入过滤：武器与 IP 主角商品/周边一律保留；显式标为 `minor` / 非复用一次性杂物的直接跳过。
pub fn should_admit_prop(raw: &Value) -> bool {
    if raw.get("is_weapon").and_then(Value::as_bool) == Some(true)
        || raw.get("is_hero_product").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    if raw.get("is_recurring").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let imp = raw
        .get("importance")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    !matches!(imp.as_str(), "minor" | "oneoff" | "one_off" | "trivial" | "background")
}

/// 判断两个状态变体名称是否实质重复（如 `松动翘起后被压回槽` 与 `环沿翘起后落回槽内`）。
pub fn variant_names_overlap(existing: &str, candidate: &str) -> bool {
    let clean = |s: &str| {
        strip_parens_and_punct(s)
            .trim_end_matches(['态', '版'])
            .to_string()
    };
    let a = clean(existing);
    let b = clean(candidate);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b || a.contains(&b) || b.contains(&a) {
        return true;
    }
    a.chars().count() >= 4 && b.chars().count() >= 4 && char_jaccard(&a, &b) >= 0.58
}

/// 判断候选换装描述是否仅仅重复了角色默认常服（无实质换衣或明显战损变化）。
pub fn outfit_duplicates_default(wardrobe_default: &str, outfit_prompt: &str) -> bool {
    let def_clean = strip_parens_and_punct(wardrobe_default);
    let out_clean = strip_parens_and_punct(outfit_prompt);
    if def_clean.chars().count() < 8 || out_clean.chars().count() < 8 {
        return false;
    }
    let has_new_delta = OUTFIT_DELTA_MARKERS
        .iter()
        .any(|m| outfit_prompt.contains(m) && !wardrobe_default.contains(m));
    if has_new_delta {
        return false;
    }
    bigram_overlap_ratio(&def_clean, &out_clean) >= 0.32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prop_dedup_catches_reordered_and_synonym_pins_without_false_positives() {
        assert!(prop_names_match("剑士见习徽记", &[], "见习剑士别针"));
        assert!(prop_names_match("剑士见习徽记", &[], "剑士见习徽针"));
        assert!(prop_names_match("短剑（无刃维修剑）", &[], "短剑"));
        assert!(!prop_names_match("启灵晶盘", &[], "启灵铜环"));
        assert!(!prop_names_match("扁头探针", &[], "水晶探针"));
        assert!(!prop_names_match("薄钢楔", &[], "宽铁楔"));
    }

    #[test]
    fn test_outfit_duplicates_default_blocks_redundant_wardrobe_and_keeps_battle_damage() {
        let def = "深灰学院见习剑士短袍，外罩补过三次的旧褐色硬皮护腕，腰间挂无刃短剑鞘。";
        let dup = "十八岁见习剑士，深灰学院短袍外罩旧皮护腕，护腕外侧补过三次的硬皮垫，皮面留有一道白痕，腰间挂无刃短剑鞘。";
        let dmg = "见习剑士短袍，左袖被烧掉半截有焦痕，裙摆沾灰破损。";
        assert!(outfit_duplicates_default(def, dup));
        assert!(!outfit_duplicates_default(def, dmg));
    }

    #[test]
    fn test_variant_overlap_and_prop_admission() {
        assert!(variant_names_overlap("裂纹逸青气版", "裂纹逸青气态"));
        assert!(variant_names_overlap("落锁贴封待验", "落锁贴封态"));
        assert!(!should_admit_prop(&json!({ "name": "工具清单", "is_weapon": false, "importance": "minor" })));
        assert!(should_admit_prop(&json!({ "name": "短剑", "is_weapon": true, "importance": "minor" })));
        assert!(should_admit_prop(&json!({ "name": "水母氛围小夜灯", "is_hero_product": true, "is_recurring": false })));
    }
}
