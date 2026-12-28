//! 改编当前节选时的上下文隔离、保密字段剥离与同场中段只读上文提取。
//!
//! 不变量：
//! 1. 剥离剧透/保密/后续章节规划字段，发送前不泄露给编剧或导演；
//! 2. 人物小传里的典型举动（`save_the_cat_moment`）仅在当段原文真实出现时保留；
//! 3. 当存在独立同章全文（`chapters/ch_{ep:03}.full.md` 或 `_full.md`）且当前节选唯一可定位时，提取切场分隔符后的同场只读上文（绝不引入后文）；
//!    若重复歧义或未提供全文来源，显式报告能力范围与未知状态，绝不靠资产卡猜测地点。

use serde_json::Value;
use std::fs;
use std::path::Path;

const SECRET_BIBLE_KEYS: &[&str] = &[
    "forbidden_premature_spoilers",
    "ch1_opening_forbidden_terms",
    "secrets",
    "hidden_plot",
    "future_chapters",
    "next_chapter_spoiler",
    "chapters_plan",
    "ending_reveal",
];

/// 发送给编剧/导演前剥离所有保密/剧透字段，且只保留本段原文真实出现的人物履历举动。
pub(in crate::drama) fn scope(brief: &mut Value, chapter: &str) {
    if let Some(obj) = brief.as_object_mut() {
        for key in SECRET_BIBLE_KEYS {
            obj.remove(*key);
        }
    }
    for row in brief["character_agency_anchors"].as_array_mut().into_iter().flatten() {
        if let Some(fields) = row.as_object_mut() {
            for secret in ["secret", "hidden_agenda", "future_twist"] {
                fields.remove(secret);
            }
            if !fields
                .get("save_the_cat_moment")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty() && chapter.contains(s.trim()))
            {
                fields.remove("save_the_cat_moment");
            }
        }
    }
}

/// 同场只读上文提取结果（用于截取本章中段时还原同场地点与在场人物，严禁把上文并入可演正文或引入后文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::drama) struct SameSceneContext {
    pub preceding_same_scene: String,
    pub location_unknown: bool,
    pub location_note: String,
    pub scope_status: String,
}

fn has_explicit_location_cue(text: &str) -> bool {
    const CJK_PLACES: &[&str] = &[
        "内景", "外景", "室内", "室外", "房间", "客厅", "厨房", "卧室", "书房", "走廊", "楼道",
        "仓库", "地下室", "甲板", "车厢", "船舱", "诊所", "医院", "办公室", "会议室", "实验室",
        "教室", "病房", "车站", "地铁站", "火车站", "公交站", "港口", "码头", "机场", "工厂",
        "修理厂", "车间", "庭院", "院子", "小院", "老宅", "旧屋", "木屋", "小屋", "巷子", "胡同",
        "街道", "街头", "巷口", "桥上", "桥头", "桥下", "天台", "屋顶", "广场", "公园", "大厅",
        "大堂", "礼堂", "酒店", "商店", "书店", "饭店", "咖啡馆", "酒馆", "茶馆",
    ];
    if CJK_PLACES.iter().any(|kw| text.contains(kw)) {
        return true;
    }
    static SPATIAL_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = SPATIAL_RE.get_or_init(|| {
        regex::Regex::new(concat!(
            r"(?:在|进|入|出|回|到|位于)[\u4e00-\u9fff]{0,4}[屋房厅室院巷街桥厂楼馆堂棚店舱]|",
            r"[屋房厅室院巷街桥厂楼馆堂棚店舱][内中外里上下旁口]|",
            r"(?i)\b(?:int\.|ext\.|room|shop|hall|street|bridge|station|factory|kitchen|office|alley|warehouse|cabin|deck|corridor|courtyard|clinic|hospital|lobby|rooftop)\b"
        ))
        .unwrap()
    });
    re.is_match(text)
}

/// 从 `full_chapter` 中按唯一匹配定位 `playable_excerpt`，仅向上回溯至最近切场分隔符提取只读同场上文（绝不引入后文）。
pub(in crate::drama) fn extract_same_scene_preceding_context(
    full_chapter: &str,
    playable_excerpt: &str,
) -> SameSceneContext {
    let needle = playable_excerpt.trim();
    let full = full_chapter.trim();
    let (mut preceding, scope_status) = if needle.is_empty() || full == needle {
        (String::new(), "full_or_excerpt_only_no_separate_source".to_string())
    } else if let Some(pos) = full.find(needle) {
        if full.rfind(needle) != Some(pos) {
            (String::new(), "ambiguous_excerpt_in_source（节选在全文中重复出现，未自动猜测同场上文）".to_string())
        } else {
            let before = full[..pos].trim_end();
            let mut kept_lines: Vec<&str> = Vec::new();
            for line in before.lines().rev() {
                let t = line.trim();
                if t.starts_with("***") || t.starts_with("---") || t.starts_with("===") || t.starts_with('#') {
                    break;
                }
                kept_lines.push(line);
                if t.starts_with('【') && t.ends_with('】') {
                    break;
                }
                if kept_lines.iter().map(|l| l.chars().count()).sum::<usize>() >= 360 {
                    break;
                }
            }
            kept_lines.reverse();
            let text = kept_lines.join("\n").trim().to_string();
            let status = if text.is_empty() {
                "same_scene_start_after_break".to_string()
            } else {
                "same_scene_preceding_recovered".to_string()
            };
            (text, status)
        }
    } else {
        (String::new(), "excerpt_not_found_in_source".to_string())
    };
    if preceding.chars().count() > 420 {
        preceding = preceding.chars().rev().take(420).collect::<String>().chars().rev().collect();
    }
    let has_loc = has_explicit_location_cue(needle) || has_explicit_location_cue(&preceding);
    let location_note = if has_loc {
        "地点已在原文或同场只读上文中出现，严格按文本表述执行。".to_string()
    } else {
        "地点未知（当前节选及可用同场只读上文均未交代具体地点，请标未知，严禁用资产卡或设定表回填猜测）。".to_string()
    };
    SameSceneContext { preceding_same_scene: preceding, location_unknown: !has_loc, location_note, scope_status }
}

/// 正式编译入口读取可选的同章独立全文（`chapters/ch_{ep:03}.full.md` 或 `ch_{ep:03}_full.md`），
/// 仅在全文存在且节选唯一匹配时提取只读同场上文；未提供全文来源时显式标明能力范围。
pub(in crate::drama) fn load_chapter_with_source(
    proj_dir: &Path,
    ep_num: u32,
    chapter_text: &str,
) -> SameSceneContext {
    let ch_dir = proj_dir.join("chapters");
    for name in [format!("ch_{ep_num:03}.full.md"), format!("ch_{ep_num:03}_full.md")] {
        let cand = ch_dir.join(name);
        if cand.is_file() {
            if let Ok(full_src) = fs::read_to_string(&cand) {
                return extract_same_scene_preceding_context(&full_src, chapter_text);
            }
        }
    }
    extract_same_scene_preceding_context(chapter_text, chapter_text)
}

/// 组装严格分区的单集上下文（显式传入真实 `SameSceneContext`）：同场只读上文与可演正文物理隔离。
#[allow(clippy::too_many_arguments)]
pub(in crate::drama) fn build_isolated_episode_context_with_scene(
    ep_num: u32,
    title: &str,
    visual_anchor: &str,
    hybrid_hint: &str,
    appearance_hint: &str,
    neighbor_hint: &str,
    writer_tokens: &str,
    lock_rule: &str,
    scoped_bible: &Value,
    playable_excerpt: &str,
    scene_ctx: &SameSceneContext,
) -> String {
    let upstream = if neighbor_hint.trim().is_empty() {
        "（无前情摘要，按本集可演正文独立起戏）".to_string()
    } else {
        neighbor_hint.trim().to_string()
    };
    let same_scene_line = if scene_ctx.preceding_same_scene.is_empty() {
        format!("（无同场前置上文；范围状态：{}）", scene_ctx.scope_status)
    } else {
        format!(
            "（仅作同场消歧，严禁写入 source 引文或补演；范围状态：{}）\n{}",
            scene_ctx.scope_status, scene_ctx.preceding_same_scene
        )
    };
    format!(
        "【本集标头】EP{ep_num}《{title}》 | 画面风格锚点：{visual_anchor}{hybrid_hint}\n\
【只读上游上下文（仅用于衔接与消歧，严禁将其当作本集可演正文、严禁补演其中情节、严禁写入 source 引文）】\n\
- 前情承接：{upstream}\n\
- 同场只读上文：{same_scene_line}\n\
- 地点核验状态：{}\n\
- 场记出镜参考（仅消歧，原文未写明的地点或物件状态须标未知，严禁用资产卡回填缺失地点）：{appearance_hint}\n\
- 可选视觉素材参考（仅选角/认物）：{writer_tokens}\n\
- 声音与字幕约束：{lock_rule}\n\
- 只读故事设定（已剥离保密与后续章节信息）：{scoped_bible}\n\
【本集可演正文（唯一合法 source 逐字引文来源）】\n\
{playable_excerpt}",
        scene_ctx.location_note
    )
}

/// 兼容单文本调用签名（未提供独立全文来源时明确标示仅节选范围）。
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(in crate::drama) fn build_isolated_episode_context(
    ep_num: u32, title: &str, visual_anchor: &str, hybrid_hint: &str, appearance_hint: &str,
    neighbor_hint: &str, writer_tokens: &str, lock_rule: &str, scoped_bible: &Value, playable_excerpt: &str,
) -> String {
    let ctx = extract_same_scene_preceding_context(playable_excerpt, playable_excerpt);
    build_isolated_episode_context_with_scene(
        ep_num, title, visual_anchor, hybrid_hint, appearance_hint,
        neighbor_hint, writer_tokens, lock_rule, scoped_bible, playable_excerpt, &ctx,
    )
}

/// 将同场只读上文状态拼入前情指纹；未配置独立全文且无同场上文时原样返回以保持旧指纹兼容。
pub(in crate::drama) fn neighbor_with_same_scene(neighbor_hint: &str, ctx: &SameSceneContext) -> String {
    if ctx.preceding_same_scene.is_empty() && ctx.scope_status == "full_or_excerpt_only_no_separate_source" {
        neighbor_hint.to_string()
    } else {
        format!(
            "{neighbor_hint}\n【同场范围={}】：{}",
            ctx.scope_status, ctx.preceding_same_scene
        )
    }
}

#[test]
fn background_and_secrets_cannot_leak_into_playable_scope() {
    let mut v = serde_json::json!({
        "series_title": "测试",
        "forbidden_premature_spoilers": ["真正凶手是馆长"],
        "secrets": ["第5章反转"],
        "chapters_plan": [{"chapter_num": 2, "title": "下一章"}],
        "character_agency_anchors": [
            {"name":"甲","save_the_cat_moment":"替邻居修门","want_vs_need":"学会求助","secret":"卧底身份"},
            {"name":"乙","save_the_cat_moment":"跑出去借伞"}
        ]
    });
    scope(&mut v, "乙跑出去借伞。");
    assert!(v.get("forbidden_premature_spoilers").is_none());
    assert!(v.get("secrets").is_none());
    assert!(v.get("chapters_plan").is_none());
    let rows = &v["character_agency_anchors"];
    assert!(rows[0].get("save_the_cat_moment").is_none());
    assert!(rows[0].get("secret").is_none());
    assert_eq!(rows[0]["want_vs_need"], "学会求助");
    assert_eq!(rows[1]["save_the_cat_moment"], "跑出去借伞");
}
