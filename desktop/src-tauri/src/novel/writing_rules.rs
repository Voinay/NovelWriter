//! 跨端共享写作规则加载器 —— 读取 `shared/writing_rules/*.json`（含编译期回退内嵌）。
//!
//! 关键职责：
//! 1. 统一加载爽感配方菜单、跨界防坍塌种子池、v3.2 五大叙事引擎 × 四类开篇曲线心法与去 AI 味静态词库；
//! 2. 自动清洗 `forbidden_premature_spoilers` 与 `ch1_opening_forbidden_terms`（2～10 字字面词，剔除本批已出场角色名）；
//! 3. 检测 `SLOT_REASONING` / `SLOT_PROSE` 误配轻量（Flash/Mini/Lite）模型并生成温和提示。

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const EMBEDDED_SEED_BANK: &str = include_str!("../../../../shared/writing_rules/seed_bank.json");
const EMBEDDED_PLAYBOOKS: &str = include_str!("../../../../shared/writing_rules/engine_playbooks.json");
const EMBEDDED_LINTER: &str = include_str!("../../../../shared/writing_rules/linter_rules.json");

/// 去书名化爽感配方菜单项。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlavorMenuItem {
    pub id: String,
    pub label: String,
    pub label_en: String,
}

/// v3.2 开篇成长曲线配置包（由 `shared/writing_rules/engine_playbooks.json` 驱动）。
#[derive(Debug, Clone)]
pub struct OpeningCurveSpec {
    pub id: String,
    pub label: String,
    pub bible_pacing_rule: String,
    pub ch_focus_hint: String,
    pub decision_q1: String,
    pub decision_q2_ch1: String,
    pub decision_q2_later: String,
}

fn load_rule_json(workspace_root: Option<&Path>, filename: &str, embedded: &str) -> Value {
    if let Some(root) = workspace_root {
        let p = root.join("shared").join("writing_rules").join(filename);
        if let Ok(raw) = fs::read_to_string(p) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                return val;
            }
        }
    }
    serde_json::from_str(embedded).unwrap_or_else(|_| json!({}))
}

pub fn load_seed_bank(workspace_root: Option<&Path>) -> Value {
    load_rule_json(workspace_root, "seed_bank.json", EMBEDDED_SEED_BANK)
}

pub fn load_engine_playbooks(workspace_root: Option<&Path>) -> Value {
    load_rule_json(workspace_root, "engine_playbooks.json", EMBEDDED_PLAYBOOKS)
}

pub fn load_linter_rules(workspace_root: Option<&Path>) -> Value {
    load_rule_json(workspace_root, "linter_rules.json", EMBEDDED_LINTER)
}

/// 返回前端展示的去书名化爽感配方菜单。
pub fn get_flavor_menu(workspace_root: Option<&Path>) -> Vec<FlavorMenuItem> {
    let doc = load_seed_bank(workspace_root);
    doc.get("flavor_menu")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|it| FlavorMenuItem {
                    id: it.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    label: it.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                    label_en: it.get("label_en").and_then(Value::as_str).unwrap_or("").to_string(),
                })
                .filter(|x| !x.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn infer_domain_from_text(text_low: &str) -> Option<&'static str> {
    if ["修仙", "玄幻", "仙侠", "宗门", "炼丹", "筑基", "xianxia"].iter().any(|w| text_low.contains(w)) {
        Some("xianxia")
    } else if ["科幻", "机甲", "星际", "末世", "废土", "深空", "西幻", "魔法", "巨龙", "蒸汽", "scifi"].iter().any(|w| text_low.contains(w)) {
        Some("scifi_fantasy")
    } else if ["校园", "大学", "高中", "校花", "同班", "室友", "助学金", "宿舍", "都市异能", "现代异能", "警花", "有关部门"].iter().any(|w| text_low.contains(w)) {
        Some("modern_urban_campus")
    } else if ["怪谈", "悬疑", "刑侦", "horror"].iter().any(|w| text_low.contains(w)) {
        Some("mystery_rule")
    } else if ["豪门", "宅斗", "权谋", "商战", "年代"].iter().any(|w| text_low.contains(w)) {
        Some("urban_counterattack")
    } else if ["民俗", "志怪", "纸扎", "器物", "古董", "渔具", "凶宅"].iter().any(|w| text_low.contains(w)) {
        Some("modern_folklore")
    } else {
        None
    }
}

/// 根据 `genre_id` 与用户原始文本智能推导跨界种子池领域（优先尊重用户真实题材）。
pub fn resolve_seed_domain_data(workspace_root: Option<&Path>, genre_or_hint: &str, raw_text: &str) -> (String, Value) {
    let doc = load_seed_bank(workspace_root);
    let domains = doc.get("domains").cloned().unwrap_or_else(|| json!({}));
    let key = genre_or_hint.trim();
    let text_low = raw_text.to_lowercase();
    if let Some(hit) = infer_domain_from_text(&text_low) {
        if matches!(key, "" | "auto" | "urban_folklore" | "modern_folklore" | "superpower_action") {
            if let Some(d) = domains.get(hit) {
                return (hit.to_string(), d.clone());
            }
        }
    }
    if let Some(d) = domains.get(key) {
        return (key.to_string(), d.clone());
    }
    if key != "auto" {
        if let Some(mapped) = doc.pointer(&format!("/genre_to_domain/{key}")).and_then(Value::as_str) {
            if let Some(d) = domains.get(mapped) {
                return (mapped.to_string(), d.clone());
            }
        }
    }
    // 缺少对应题材时不借用其他题材的职业、规则或黑名单。
    (String::new(), Value::Null)
}

/// 兼容旧签名的口味与场景预算合同入口。
pub fn build_tone_and_payoff_contract(flavor_ids: &[String], raw_text: &str) -> String {
    build_tone_and_payoff_contract_for_curve(flavor_ids, raw_text, "")
}

/// 按爽感配方、原文与开篇曲线生成「以读者上头体验为核心」的柔性创作准则（取代僵硬的机械死锁）。
pub fn build_tone_and_payoff_contract_for_curve(flavor_ids: &[String], raw_text: &str, opening_curve: &str) -> String {
    let light_flavor = flavor_ids.iter().any(|f| {
        matches!(f.as_str(), "misunderstanding_comedy" | "info_gap_counterattack" | "hidden_master_reveal" | "rule_bug_underdog" | "broke_duo_adventure")
    });
    let light_text = ["轻喜", "迪化", "搞笑", "扮猪吃老虎", "恶霸", "打脸", "逆袭", "校花", "爽", "暖愈", "冷幽默"].iter().any(|w| raw_text.contains(w));
    let mut out = String::from(
        "【读者体验与反枯燥准则】：\n\
1. 零门槛常识落地：前 500 字绝不堆砌陌生行业黑话，所有大场面或奇幻异象必须用普通人秒懂的生活常识与感官画面呈现；\n\
2. 人物来历与锚点必现：抓完开篇钩子后，务必用轻倒叙、自然补叙或活人吐槽交代主角是谁、从哪来、和搭档怎么凑到一起的，让读者先爱上活人再看故事；\n\
3. 严禁“全员好人修机器”与问答水字数：每单元必须有活人阻力（撒谎/隐瞒/私心/对立）与至少 1 次认知反转（原以为是 A，结果居然是 B），禁止靠一问一答解释设定撑篇幅；",
    );
    if light_flavor || light_text {
        if opening_curve == "NOVICE_AWAKENING_GROWTH" {
            out.push_str("\n4. 轻喜成长与高光爽感：严禁无意义的苦情虐主；保留鲜活斗嘴与人物反差幽默，前 2 章务必给出痛快的反差名场面与情绪宣泄！");
        } else {
            out.push_str("\n4. 趣味反差与奇观爽感：绝不把奇幻/轻喜写死成严肃检修手册！高光奇观要写得绚丽痛快，日常互动要有烟火气与活人笑点。");
        }
    }
    out
}

/// 推导作品对应的 v3.2 `engine_dna` 与破制式心法（`dna`, `label`, `anti_formula_rules`, `prose_rhythm_rules`）。
pub fn resolve_engine_playbook(workspace_root: Option<&Path>, bible: &Value, genre_id: &str) -> (String, String, String, String) {
    resolve_engine_playbook_with_flavors(workspace_root, bible, genre_id, &[])
}

fn strip_negated_clauses(text: &str) -> String {
    Regex::new(r"(?:严禁|禁止|不要|别写|拒绝|切忌|杜绝)[^。；！？\n]{0,60}")
        .map(|re| re.replace_all(text, "").into_owned())
        .unwrap_or_else(|_| text.to_string())
}

pub fn resolve_engine_playbook_with_flavors(
    workspace_root: Option<&Path>,
    bible: &Value,
    genre_id: &str,
    flavor_ids: &[String],
) -> (String, String, String, String) {
    let doc = load_engine_playbooks(workspace_root);
    let engines = doc.get("engines").cloned().unwrap_or_else(|| json!({}));
    let explicit = bible.get("engine_dna").and_then(Value::as_str).unwrap_or("").trim();
    let hint = strip_negated_clauses(&format!(
        "{} {}",
        bible.get("genre_and_tone").and_then(Value::as_str).unwrap_or(""),
        bible.get("logline").and_then(Value::as_str).unwrap_or("")
    ));
    let is_slice_biz = ["市井", "开店", "经营", "渔具", "试睡", "凶宅", "掌柜", "铺子", "货栈"].iter().any(|w| hint.contains(w));
    let is_comedy_mis = flavor_ids.iter().any(|f| f == "misunderstanding_comedy")
        || ["迪化", "错位", "扮猪吃老虎", "真话", "说真话"].iter().any(|w| hint.contains(w))
        || (["轻喜", "搞笑", "社死"].iter().any(|w| hint.contains(w))
            && ["校园", "异能", "觉醒", "升级", "校花", "超能力"].iter().any(|w| hint.contains(w)));

    let dna = if engines.get(explicit).is_some() {
        explicit.to_string()
    } else if is_comedy_mis && !is_slice_biz && engines.get("COMEDY_MISUNDERSTANDING_GROWTH").is_some() {
        "COMEDY_MISUNDERSTANDING_GROWTH".to_string()
    } else if is_slice_biz && engines.get("SLICE_COMEDY_RULE").is_some() {
        "SLICE_COMEDY_RULE".to_string()
    } else if let Some(m) = doc.pointer(&format!("/genre_to_default_engine/{genre_id}")).and_then(Value::as_str) {
        m.to_string()
    } else if ["怪谈", "诡秘", "刑侦", "惊悚", "悬疑"].iter().any(|w| hint.contains(w)) {
        "MYSTERY_RULE_HORROR".to_string()
    } else if ["轻喜", "搞笑", "日常"].iter().any(|w| hint.contains(w)) {
        "SLICE_COMEDY_RULE".to_string()
    } else if ["豪门", "宅斗", "权谋", "逆袭", "复仇"].iter().any(|w| hint.contains(w)) {
        "EMOTION_COUNTERATTACK".to_string()
    } else {
        "SPECTACLE_ACTION".to_string()
    };
    let pb = engines.get(&dna).or_else(|| engines.get("SPECTACLE_ACTION")).cloned().unwrap_or_else(|| json!({}));
    (
        dna,
        pb.get("label").and_then(Value::as_str).unwrap_or("高燃奇观型").to_string(),
        pb.get("anti_formula_rules").and_then(Value::as_str).unwrap_or("").to_string(),
        pb.get("prose_rhythm_rules").and_then(Value::as_str).unwrap_or("").to_string(),
    )
}

/// 推导 v3.2 开篇成长曲线及其节奏与盲读配置。
pub fn resolve_opening_curve(
    workspace_root: Option<&Path>,
    bible: &Value,
    flavor_ids: &[String],
    raw_text: &str,
    engine_dna: &str,
) -> OpeningCurveSpec {
    let doc = load_engine_playbooks(workspace_root);
    let curves = doc.get("opening_curves").cloned().unwrap_or_else(|| json!({}));
    let explicit = bible.get("opening_curve").and_then(Value::as_str).unwrap_or("").trim();
    let txt = strip_negated_clauses(&format!(
        "{} {} {} {}",
        raw_text,
        bible.get("genre_and_tone").and_then(Value::as_str).unwrap_or(""),
        bible.get("logline").and_then(Value::as_str).unwrap_or(""),
        bible.get("core_ability_and_upgrade_anchor").and_then(Value::as_str).unwrap_or("")
    ));
    let id = if curves.get(explicit).is_some() {
        explicit.to_string()
    } else if matches!(engine_dna, "MYSTERY_RULE_HORROR" | "SPECTACLE_ACTION" | "EMOTION_COUNTERATTACK") {
        "VETERAN_DIRECT_ACTION".to_string()
    } else if ["开店", "渔具", "铺子", "掌柜", "经营", "继承", "货栈", "摊子"].iter().any(|w| txt.contains(w)) {
        "SLICE_MANAGEMENT".to_string()
    } else if engine_dna == "COMEDY_MISUNDERSTANDING_GROWTH"
        || ((flavor_ids.iter().any(|f| f == "misunderstanding_comedy") || ["轻喜", "搞笑", "迪化", "扮猪吃老虎", "校园"].iter().any(|w| txt.contains(w)))
            && ["觉醒", "初阶", "1级", "一级", "升级", "异能", "超能力", "菜鸟", "新手", "变强", "真话"].iter().any(|w| txt.contains(w)))
    {
        "NOVICE_AWAKENING_GROWTH".to_string()
    } else if engine_dna == "SLICE_COMEDY_RULE" || ["试睡", "凶宅", "老家具", "轻喜", "吐槽"].iter().any(|w| txt.contains(w)) {
        "SLICE_COMEDY_DISCOVERY".to_string()
    } else {
        "VETERAN_DIRECT_ACTION".to_string()
    };
    let c = curves.get(&id).or_else(|| curves.get("VETERAN_DIRECT_ACTION")).cloned().unwrap_or_else(|| json!({}));
    let gs = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    OpeningCurveSpec {
        id,
        label: gs("label"),
        bible_pacing_rule: gs("bible_pacing_rule"),
        ch_focus_hint: gs("ch_focus_hint"),
        decision_q1: gs("decision_q1"),
        decision_q2_ch1: gs("decision_q2_ch1"),
        decision_q2_later: gs("decision_q2_later"),
    }
}

fn clean_term_vec(raw: Option<&Value>, active_names: &HashSet<String>) -> Vec<String> {
    let punct_re = Regex::new(r#"[，。！？；：、,.!?;:\n\r（）()【】\[\]“”"']"#).unwrap();
    let mut out = Vec::new();
    if let Some(arr) = raw.and_then(Value::as_array) {
        for item in arr.iter().filter_map(Value::as_str) {
            let t = item.trim();
            let len = t.chars().count();
            if !(2..=10).contains(&len) || punct_re.is_match(t) {
                continue;
            }
            if active_names.iter().any(|nm| !nm.is_empty() && (t == nm || t.contains(nm) || nm.contains(t))) {
                continue;
            }
            if !out.iter().any(|x| x == t) {
                out.push(t.to_string());
            }
        }
    }
    out
}

/// 自动清洗 `story_bible` 的剧透禁词与首章禁抛词（2～10 字纯字面词，剔除本批已登场角色名）。
pub fn sanitize_bible_spoilers(bible: &mut Value, max_chapter_in_batch: u32) {
    let mut active_names = HashSet::new();
    let mut ch1_names = HashSet::new();
    if let Some(chars) = bible.get("characters").and_then(Value::as_array) {
        for c in chars {
            let first_ch = c.get("first_appear_ch").and_then(Value::as_u64).unwrap_or(1) as u32;
            let mut names = Vec::new();
            if let Some(n) = c.get("name").and_then(Value::as_str) {
                if n.trim().chars().count() >= 2 { names.push(n.trim().to_string()); }
            }
            if let Some(als) = c.get("aliases").and_then(Value::as_array) {
                for a in als.iter().filter_map(Value::as_str) {
                    if a.trim().chars().count() >= 2 { names.push(a.trim().to_string()); }
                }
            }
            if first_ch <= max_chapter_in_batch { active_names.extend(names.iter().cloned()); }
            if first_ch <= 1 { ch1_names.extend(names); }
        }
    }
    let clean_spoilers = clean_term_vec(bible.get("forbidden_premature_spoilers"), &active_names);
    let clean_ch1 = clean_term_vec(bible.get("ch1_opening_forbidden_terms"), &ch1_names);
    if let Some(obj) = bible.as_object_mut() {
        obj.insert("forbidden_premature_spoilers".into(), json!(clean_spoilers));
        obj.insert("ch1_opening_forbidden_terms".into(), json!(clean_ch1));
    }
}

/// 检测 `SLOT_REASONING` 或 `SLOT_PROSE` 首选模型是否误配为轻量（Flash/Mini/Lite）模型。
pub fn check_slot_quality_warnings(workspace_root: Option<&Path>, slot_reasoning: &str, slot_prose: &str) -> Vec<String> {
    let doc = load_linter_rules(workspace_root);
    let kws: Vec<String> = doc.get("light_model_keywords").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.to_lowercase()).collect())
        .unwrap_or_else(|| vec!["flash".into(), "mini".into(), "lite".into()]);
    let mut warnings = Vec::new();
    for (label, spec) in [("总编推理槽 (REASONING)", slot_reasoning), ("小说主笔槽 (PROSE)", slot_prose)] {
        let primary = spec.split(',').next().unwrap_or("").trim().to_lowercase();
        let model_part = primary.split_once(':').map(|(_, m)| m).unwrap_or(&primary);
        if model_part.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).any(|tok| kws.iter().any(|kw| kw == tok)) {
            warnings.push(format!("{label} 首选模型当前为轻量模型 `{primary}`，会显著拉低文笔活人感与反转上限；建议仅用于高速槽 (FAST)，主笔与总编使用旗舰模型。"));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_light_model_warning_uses_token_boundaries() {
        assert!(check_slot_quality_warnings(None, "google:gemini-2.5-pro", "openai:gpt-4.1").is_empty());
        assert_eq!(check_slot_quality_warnings(None, "google:gemini-2.5-flash", "openai:gpt-4o-mini").len(), 2);
    }

    #[test]
    fn test_v32_dual_axis_routing() {
        let (dom, _) = resolve_seed_domain_data(None, "urban_folklore", "校园异能，大二男主惩戒恶霸，帮助校花");
        assert_eq!(dom, "modern_urban_campus");
        let b = json!({"logline": "大二校园异能，说真话武器，初阶1级笨拙觉醒升级"});
        let (dna, _, _, _) = resolve_engine_playbook_with_flavors(None, &b, "", &["misunderstanding_comedy".into()]);
        assert_eq!(dna, "COMEDY_MISUNDERSTANDING_GROWTH");
        let curve = resolve_opening_curve(None, &b, &["misunderstanding_comedy".into()], "", &dna);
        assert_eq!(curve.id, "NOVICE_AWAKENING_GROWTH");
    }
}
