//! 创作者 Skills 解析层 —— 负责内嵌/磁盘内置与用户 Skills 发现、YAML Frontmatter 解析与规范化。

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const BUILTIN_EMBEDS: &[(&str, &str)] = &[
    ("world-rules-and-consequences", include_str!("../../../../shared/skills/builtin/world-rules-and-consequences/SKILL.md")),
    ("character-depth-and-flaw", include_str!("../../../../shared/skills/builtin/character-depth-and-flaw/SKILL.md")),
    ("goldfinger-and-upgrade-cap", include_str!("../../../../shared/skills/builtin/goldfinger-and-upgrade-cap/SKILL.md")),
    ("hook-and-cliffhanger", include_str!("../../../../shared/skills/builtin/hook-and-cliffhanger/SKILL.md")),
    ("payoff-and-pacing", include_str!("../../../../shared/skills/builtin/payoff-and-pacing/SKILL.md")),
    ("twist-and-suspense-chain", include_str!("../../../../shared/skills/builtin/twist-and-suspense-chain/SKILL.md")),
    ("dialogue-subtext", include_str!("../../../../shared/skills/builtin/dialogue-subtext/SKILL.md")),
    ("show-emotion-and-scene", include_str!("../../../../shared/skills/builtin/show-emotion-and-scene/SKILL.md")),
    ("comedy-and-banter-timing", include_str!("../../../../shared/skills/builtin/comedy-and-banter-timing/SKILL.md")),
    ("de-ai-humanizer", include_str!("../../../../shared/skills/builtin/de-ai-humanizer/SKILL.md")),
    ("platform-publish-proofread", include_str!("../../../../shared/skills/builtin/platform-publish-proofread/SKILL.md")),
    ("short-story-paywall-hook", include_str!("../../../../shared/skills/builtin/short-story-paywall-hook/SKILL.md")),
    ("cinematic-blocking", include_str!("../../../../shared/skills/builtin/cinematic-blocking/SKILL.md")),
    ("fight-scene-director", include_str!("../../../../shared/skills/builtin/fight-scene-director/SKILL.md")),
    ("visual-storytelling-beats", include_str!("../../../../shared/skills/builtin/visual-storytelling-beats/SKILL.md")),
    ("voice-design-acoustic-7d", include_str!("../../../../shared/skills/builtin/voice-design-acoustic-7d/SKILL.md")),
    ("thai-emotional-twist", include_str!("../../../../shared/skills/builtin/thai-emotional-twist/SKILL.md")),
    ("jp-deadpan-visual-gag", include_str!("../../../../shared/skills/builtin/jp-deadpan-visual-gag/SKILL.md")),
    ("chiikawa-merch-soul", include_str!("../../../../shared/skills/builtin/chiikawa-merch-soul/SKILL.md")),
    ("us-high-concept-hero-shot", include_str!("../../../../shared/skills/builtin/us-high-concept-hero-shot/SKILL.md")),
    ("cn-viral-banter-currency", include_str!("../../../../shared/skills/builtin/cn-viral-banter-currency/SKILL.md")),
    ("drama-compliance-anti-hardsell", include_str!("../../../../shared/skills/builtin/drama-compliance-anti-hardsell/SKILL.md")),
    ("opening-grounding-and-anchor", include_str!("../../../../shared/skills/builtin/opening-grounding-and-anchor/SKILL.md")),
    ("mru-interiority-and-breath", include_str!("../../../../shared/skills/builtin/mru-interiority-and-breath/SKILL.md")),
    ("anti-dialogue-bloat", include_str!("../../../../shared/skills/builtin/anti-dialogue-bloat/SKILL.md")),
    ("kishotenketsu-warm-twist", include_str!("../../../../shared/skills/builtin/kishotenketsu-warm-twist/SKILL.md")),
    ("dramatic-irony-and-promise", include_str!("../../../../shared/skills/builtin/dramatic-irony-and-promise/SKILL.md")),
    ("multi-tier-foreshadowing", include_str!("../../../../shared/skills/builtin/multi-tier-foreshadowing/SKILL.md")),
    ("short-drama-rhythm-adaptation", include_str!("../../../../shared/skills/builtin/short-drama-rhythm-adaptation/SKILL.md")),
    ("ai-drama-visual-kinetic", include_str!("../../../../shared/skills/builtin/ai-drama-visual-kinetic/SKILL.md")),
];

const VALID_SCOPES: &[&str] = &["premise", "writing", "rewrite", "storyboard", "assets", "all"];
const VALID_CATEGORIES: &[&str] = &["structure", "plot", "craft", "polish", "cinema", "commercial"];

/// 前端展示的单个 Skill 摘要信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub scopes: Vec<String>,
    pub source: String, // "builtin" | "imported" | "distilled"
    pub source_project: String,
    pub builtin: bool,
    pub enabled_for_project: bool,
    pub enabled_by_default: bool,
    pub reference_count: usize,
    pub char_count: usize,
}

/// 单个 Skill 完整内容与附属参考文件列表。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDetail {
    pub summary: SkillSummary,
    pub body: String,
    pub raw_markdown: String,
    pub references: Vec<String>,
}

/// 新建或编辑用户 Skill 的载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSkillInput {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    pub description: String,
    pub scopes: Vec<String>,
    pub body: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub source_project: Option<String>,
}

/// 内部加载态 Skill 对象（含磁盘目录与 `references/*.md` 清单）。
#[derive(Debug, Clone)]
pub(crate) struct LoadedSkill {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub scopes: Vec<String>,
    pub source: String,
    pub source_project: String,
    pub builtin: bool,
    pub body: String,
    pub raw_markdown: String,
    pub dir_path: Option<PathBuf>,
    pub references: Vec<String>,
}

/// 将任意名称规范化为路径安全的 Skill ID（仅允许 `[a-z0-9-]`）。
pub fn sanitize_skill_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if matches!(ch, '-' | '_' | ' ' | '.') && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let hash = raw.bytes().fold(5381u32, |acc, b| acc.wrapping_mul(33).wrapping_add(b as u32));
        format!("skill-{hash:08x}")
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// 规范化作用域标签；缺省时根据名称/描述自动推断，否则默认 `all`。
pub fn normalize_scopes(raw: &[String], text_hint: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for s in raw {
        let low = s.trim().to_ascii_lowercase();
        if VALID_SCOPES.contains(&low.as_str()) && seen.insert(low.clone()) {
            out.push(low);
        }
    }
    if !out.is_empty() {
        return out;
    }
    let low_hint = text_hint.to_ascii_lowercase();
    if low_hint.contains("storyboard") || low_hint.contains("分镜") || low_hint.contains("h3") || low_hint.contains("seedance") {
        return vec!["storyboard".into(), "assets".into()];
    }
    if low_hint.contains("premise") || low_hint.contains("大纲") || low_hint.contains("立项") {
        return vec!["premise".into(), "writing".into()];
    }
    vec!["all".into()]
}

/// 规范化 5 大创作分类标签；缺失时依据 scopes 与关键词自动推断。
pub fn normalize_category(raw: Option<&str>, scopes: &[String], text_hint: &str) -> String {
    if let Some(c) = raw.map(|s| s.trim().to_ascii_lowercase()) {
        if VALID_CATEGORIES.contains(&c.as_str()) {
            return c;
        }
    }
    let low = text_hint.to_ascii_lowercase();
    if low.contains("广告") || low.contains("周边") || low.contains("种草") || low.contains("商单") || low.contains("hero shot") {
        return "commercial".into();
    }
    if scopes.iter().any(|s| s == "storyboard" || s == "assets")
        || low.contains("分镜")
        || low.contains("漫剧")
        || low.contains("打戏")
    {
        return "cinema".into();
    }
    if low.contains("ai") || low.contains("去味") || low.contains("校对") || low.contains("过审") || low.contains("盐选") {
        return "polish".into();
    }
    if low.contains("钩子") || low.contains("爽点") || low.contains("反转") || low.contains("节奏") || low.contains("悬疑") {
        return "plot".into();
    }
    if scopes.iter().any(|s| s == "premise") && !scopes.iter().any(|s| s == "rewrite") {
        return "structure".into();
    }
    "craft".into()
}

fn category_rank(cat: &str) -> usize {
    VALID_CATEGORIES.iter().position(|&c| c == cat).unwrap_or(VALID_CATEGORIES.len())
}

/// 解析 `SKILL.md` 的 YAML Frontmatter 与正文。
pub fn parse_frontmatter(raw: &str) -> (HashMap<String, String>, String) {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim_start();
    if !trimmed.starts_with("---\n") {
        return (HashMap::new(), normalized.trim().to_string());
    }
    let rest = &trimmed[4..];
    let Some(end_idx) = rest.find("\n---") else {
        return (HashMap::new(), normalized.trim().to_string());
    };
    let fm_block = &rest[..end_idx];
    let body = rest[end_idx + 4..].trim_start_matches('\n').trim().to_string();
    let mut map: HashMap<String, String> = HashMap::new();
    let mut cur_key: Option<String> = None;
    for line in fm_block.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(item) = t.strip_prefix("- ") {
            if let Some(ref k) = cur_key {
                let entry = map.entry(k.clone()).or_default();
                if !entry.is_empty() {
                    entry.push(',');
                }
                entry.push_str(item.trim().trim_matches('"').trim_matches('\''));
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            cur_key = Some(key.clone());
            if !val.is_empty() && val != "|" && val != ">" {
                map.insert(key, val);
            } else {
                map.entry(key).or_default();
            }
        }
    }
    (map, body)
}

/// 组装带标准 YAML Frontmatter 的 `SKILL.md` 文本。
pub fn compose_skill_markdown(
    id: &str,
    name: &str,
    category: &str,
    description: &str,
    scopes: &[String],
    source: &str,
    source_project: &str,
    body: &str,
) -> String {
    let clean_name = name.trim().replace('\n', " ");
    let clean_desc = description.trim().replace('\n', " ");
    let norm_scopes = normalize_scopes(scopes, &format!("{clean_name} {clean_desc}"));
    let clean_cat = normalize_category(Some(category), &norm_scopes, &format!("{clean_name} {clean_desc}"));
    let sc = norm_scopes.join(", ");
    let sp_line = if source_project.trim().is_empty() {
        String::new()
    } else {
        format!("source_project: {}\n", source_project.trim().replace('\n', " "))
    };
    format!(
        "---\nid: {id}\nname: {clean_name}\ncategory: {clean_cat}\ndescription: {clean_desc}\nscopes: [{sc}]\nsource: {source}\n{sp_line}---\n\n{}\n",
        body.trim()
    )
}

pub(crate) fn parse_loaded_skill(fallback_id: &str, raw: &str, builtin: bool, dir_path: Option<PathBuf>) -> LoadedSkill {
    let (fm, body) = parse_frontmatter(raw);
    let id = fm.get("id").filter(|s| !s.trim().is_empty()).map(|s| sanitize_skill_id(s)).unwrap_or_else(|| sanitize_skill_id(fallback_id));
    let name = fm.get("name").filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| id.clone());
    let description = fm.get("description").cloned().unwrap_or_else(|| {
        body.lines().find(|l| !l.trim().is_empty() && !l.trim().starts_with('#')).unwrap_or("自定义创作技能规范").trim().chars().take(120).collect()
    });
    let raw_scopes: Vec<String> = fm
        .get("scopes")
        .map(|s| s.trim_matches(|c| c == '[' || c == ']').split(',').map(|x| x.trim().to_string()).collect())
        .unwrap_or_default();
    let scopes = normalize_scopes(&raw_scopes, &format!("{name} {description}"));
    let category = normalize_category(fm.get("category").map(String::as_str), &scopes, &format!("{name} {description}"));
    let source = if builtin {
        "builtin".into()
    } else {
        fm.get("source").filter(|s| matches!(s.as_str(), "imported" | "distilled")).cloned().unwrap_or_else(|| "imported".into())
    };
    let source_project = fm.get("source_project").cloned().unwrap_or_default();
    let mut references = Vec::new();
    if let Some(ref dp) = dir_path {
        let ref_dir = dp.join("references");
        if let Ok(rd) = fs::read_dir(&ref_dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md")) {
                    if let Some(fnm) = p.file_name().and_then(|s| s.to_str()) {
                        references.push(fnm.to_string());
                    }
                }
            }
            references.sort();
        }
    }
    LoadedSkill {
        id, name, category, description, scopes, source, source_project, builtin,
        body, raw_markdown: raw.to_string(), dir_path, references,
    }
}

pub(crate) fn user_skills_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join("skills").join("user")
}

/// 收集全部内嵌、磁盘内置与用户 Skills（内置优先，按名称排序）。
pub(crate) fn collect_all_skills(workspace_root: &Path) -> Vec<LoadedSkill> {
    let mut by_id: HashMap<String, LoadedSkill> = HashMap::new();
    for &(fid, raw) in BUILTIN_EMBEDS {
        let sk = parse_loaded_skill(fid, raw, true, None);
        by_id.insert(sk.id.clone(), sk);
    }
    let builtin_dir = workspace_root.join("shared").join("skills").join("builtin");
    for (dir, is_builtin) in [(builtin_dir, true), (user_skills_dir(workspace_root), false)] {
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if p.is_dir() && p.join("SKILL.md").is_file() {
                    if let Ok(raw) = fs::read_to_string(p.join("SKILL.md")) {
                        let fid = p.file_name().and_then(|s| s.to_str()).unwrap_or("skill").to_string();
                        let sk = parse_loaded_skill(&fid, &raw, is_builtin, Some(p));
                        by_id.insert(sk.id.clone(), sk);
                    }
                }
            }
        }
    }
    let mut list: Vec<LoadedSkill> = by_id.into_values().collect();
    list.sort_by(|a, b| {
        a.builtin
            .cmp(&b.builtin)
            .reverse()
            .then_with(|| category_rank(&a.category).cmp(&category_rank(&b.category)))
            .then_with(|| a.name.cmp(&b.name))
    });
    list
}

/// 短作品自动匹配只读随包发布的正文，磁盘覆盖和外部技能仍须用户主动选择。
pub(super) fn bundled_skill(id: &str) -> Option<&'static str> {
    BUILTIN_EMBEDS
        .iter()
        .find_map(|(key, text)| (*key == id).then_some(*text))
}
