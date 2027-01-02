//! 短片视觉交付核心模块 —— 风格继承与显式覆盖、短片/小说路径隔离、多态定妆母图依赖与身份资料保真。
//!
//! 隔离不变量：
//! 1. 仅在 `apply` 标记 `short_film_visual_mode: true` 后启用短片视觉规则，常规小说导出路径零改动透传；
//! 2. 风格优先级：显式 `style_override` > 项目已有真实 `visual_style_anchor` > 委托原话显式视觉线索 > 无强制风格；
//! 3. 短片人物/场景/道具卡片绝不伪造未提供的年龄段、性别、常服、昼夜或手持尺寸，严格对齐 `AI-Canvas` 可选字段白名单。

use serde_json::{json, Map, Value};

use crate::files::archive_nodes::AiCanvasExportOptions;

#[path = "film_assets.rs"]
pub(super) mod assets;
#[path = "film_setup_edges.rs"]
mod setup_edges;

pub(crate) use setup_edges::{
    build_setup_dependency_edges, format_short_film_card_prompt, join_clean_desc, setup_style_summary_line,
};

/// `normalize_styled_assets` 在磁盘无 `styled_assets.json` 时写入的合成默认句。
pub(super) const NORMALIZER_DEFAULT_STYLE: &str = "写实电影光影质感，细腻材质纹理";

const SYNTHETIC_STYLE_DEFAULTS: &[&str] =
    &[NORMALIZER_DEFAULT_STYLE, "高质感电影光影", "实拍35mm电影写实质感"];

const VISUAL_MEDIA_CUES: &[(&str, &str)] = &[
    ("定格动画", "定格动画"),
    ("黏土动画", "黏土定格动画"),
    ("粘土动画", "黏土定格动画"),
    ("偶动画", "偶动画"),
    ("剪纸动画", "剪纸动画"),
    ("水墨动画", "水墨动画"),
    ("手绘动画", "手绘动画"),
    ("像素动画", "像素动画"),
    ("国风动画", "国风动画"),
    ("3D动画", "3D 动画"),
    ("3D 动画", "3D 动画"),
    ("三维动画", "3D 动画"),
    ("2D动画", "2D 动画"),
    ("2D 动画", "2D 动画"),
    ("二维动画", "2D 动画"),
    ("AI 动画", "AI 动画"),
    ("AI动画", "AI 动画"),
    ("CG动画", "CG 动画"),
    ("国漫", "国漫风格"),
    ("日漫", "日系动漫风格"),
    ("二次元", "二次元动漫风格"),
    ("动漫", "动漫风格"),
    ("动画", "动画风格"),
    ("中国水墨", "中国水墨画风格"),
    ("水墨", "水墨画风格"),
    ("工笔画", "工笔画风格"),
    ("水彩", "水彩画风格"),
    ("油画", "油画风格"),
    ("素描", "素描风格"),
    ("版画", "版画风格"),
    ("扁平插画", "扁平插画风格"),
    ("绘本", "绘本插画风格"),
    ("插画", "插画风格"),
    ("像素风", "像素艺术风格"),
    ("像素艺术", "像素艺术风格"),
    ("3D渲染", "3D 渲染风格"),
    ("3D 渲染", "3D 渲染风格"),
    ("赛博朋克", "赛博朋克风格"),
    ("黑白胶片", "黑白胶片风格"),
    ("复古胶片", "复古胶片风格"),
    ("35mm胶片", "35mm 胶片质感"),
    ("35mm 胶片", "35mm 胶片质感"),
    ("胶片质感", "胶片质感"),
    ("纪录片质感", "纪录片写实质感"),
    ("写实摄影", "写实摄影风格"),
    ("真人实拍", "实拍写实质感"),
    ("写实短片", "写实短片质感"),
    ("写实风格", "写实风格"),
];

const VISUAL_TONE_CUES: &[(&str, &str)] = &[
    ("童话气质", "童话气质"),
    ("童话风", "童话氛围"),
    ("童话感", "童话氛围"),
    ("绘本感", "绘本氛围"),
    ("微缩模型", "微缩模型质感"),
    ("国风", "国风美学"),
    ("新中式", "新中式美学"),
    ("日系治愈", "日系治愈色调"),
    ("蒸汽朋克", "蒸汽朋克质感"),
    ("黑白默片", "黑白默片影调"),
];

const NEGATION_SUFFIXES: &[&str] = &[
    "不要",
    "别做",
    "别拍",
    "别用",
    "不是",
    "不做",
    "不拍",
    "非",
    "勿",
    "拒绝",
    "避免",
    "切忌",
    "不用",
    "不想要",
    "不要用",
    "不要做",
    "不要拍",
    "不使用",
    "不需要",
    "不要使用",
];

/// 判断当前 `styled` 是否处于短片交付隔离模式。
pub(super) fn is_short_film_styled(styled: &Value) -> bool {
    styled.get("short_film_visual_mode").and_then(Value::as_bool) == Some(true)
}

fn has_existing_project_sheets(styled: &Value) -> bool {
    ["character_sheets", "scene_sheets", "prop_sheets"]
        .iter()
        .any(|field| {
            styled
                .get(*field)
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty())
        })
}

fn is_negated_before(text: &str, byte_pos: usize) -> bool {
    let prefix = &text[..byte_pos];
    let tail: String = prefix
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let trimmed =
        tail.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '的' | '成' | '为' | '种' | '类'));
    NEGATION_SUFFIXES.iter().any(|neg| trimmed.ends_with(neg))
}

fn contains_unnegated(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(pos, _)| {
        // 否定作用于整个复合词，不能从已排除的媒介名称内再提取一个短词。
        let nested_negation = VISUAL_MEDIA_CUES.iter().chain(VISUAL_TONE_CUES).any(|(term, _)| {
            term.match_indices(needle).any(|(offset, _)| {
                offset > 0
                    && pos.checked_sub(offset).is_some_and(|start| {
                        text.get(start..).is_some_and(|s| s.starts_with(term))
                            && is_negated_before(text, start)
                    })
            })
        });
        !is_negated_before(text, pos) && !nested_negation
    })
}

/// 仅从用户原话中提取明确提出的视觉媒介或美学气质，绝不替中性委托猜测画风。
pub(super) fn extract_commission_style(raw_request: &str) -> Option<String> {
    let text = raw_request.trim();
    if text.is_empty() {
        return None;
    }
    let mut picked: Vec<&str> = Vec::new();
    for (needle, canonical) in VISUAL_MEDIA_CUES {
        if contains_unnegated(text, needle) && !picked.contains(canonical) {
            picked.push(canonical);
            break;
        }
    }
    for (needle, canonical) in VISUAL_TONE_CUES {
        if contains_unnegated(text, needle) && !picked.contains(canonical) {
            picked.push(canonical);
            if picked.len() >= 3 {
                break;
            }
        }
    }
    if picked.is_empty() {
        None
    } else {
        Some(picked.join("，"))
    }
}

/// 共同接口：按「显式覆盖 > 项目继承 > 原话显式视觉线索 > 无强制风格」把视觉风格注入 `styled`。
#[cfg(test)]
pub(super) fn apply(styled: &mut Value, style_override: &str, raw_request: &str) {
    let snapshot = styled.clone();
    apply_with_project_style(styled, style_override, raw_request, Some(&snapshot));
}

/// 先基于完整项目资产元数据判定真实继承画风，再注入目标 `styled`（保证 `assets=false` 与 `assets=true` 画风一致）。
pub(super) fn apply_with_project_style(
    styled: &mut Value,
    style_override: &str,
    raw_request: &str,
    project_styled: Option<&Value>,
) {
    if !styled.is_object() {
        *styled = json!({});
    }
    let style_src = project_styled.unwrap_or(styled);
    let existing = style_src
        .get("visual_style_anchor")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let has_sheets = has_existing_project_sheets(style_src);
    let inherited =
        !existing.is_empty() && (!SYNTHETIC_STYLE_DEFAULTS.contains(&existing.as_str()) || has_sheets);

    let override_clean = style_override.trim();
    let (anchor, source, locked) = if !override_clean.is_empty() {
        (override_clean.to_string(), "override", true)
    } else if inherited {
        (existing, "inherited", true)
    } else if let Some(inferred) = extract_commission_style(raw_request) {
        (inferred, "commission", false)
    } else {
        (String::new(), "none", false)
    };

    if let Some(obj) = styled.as_object_mut() {
        obj.insert("short_film_visual_mode".into(), json!(true));
        obj.insert("visual_style_anchor".into(), json!(anchor));
        obj.insert("visual_style_source".into(), json!(source));
        obj.insert("visual_style_locked".into(), json!(locked));
    }
}

/// 为 `project.json` 构建 `defaultSettings.visualStyle`；常规小说 100% 保留旧行为，短片无风格时省略。
pub(super) fn project_visual_style(styled: &Value) -> Option<Value> {
    if !is_short_film_styled(styled) {
        let visual_style = styled
            .get("visual_style_anchor")
            .and_then(Value::as_str)
            .unwrap_or("高质感电影光影");
        return Some(json!({
            "styleId": "custom",
            "styleName": "NovelWriter 锁定剧集母风格",
            "prompt": visual_style,
            "locked": true
        }));
    }
    let anchor = styled
        .get("visual_style_anchor")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if anchor.is_empty() {
        return None;
    }
    let source = styled
        .get("visual_style_source")
        .and_then(Value::as_str)
        .unwrap_or("commission");
    let locked = styled
        .get("visual_style_locked")
        .and_then(Value::as_bool)
        .unwrap_or(matches!(source, "override" | "inherited"));
    let style_name = match source {
        "override" => "用户指定短片视觉风格",
        "inherited" => "继承项目视觉风格",
        _ => "短片委托视觉风格",
    };
    Some(json!({
        "styleId": "custom",
        "styleName": style_name,
        "prompt": anchor,
        "locked": locked
    }))
}

/// 组装 `project.json` 的 `defaultSettings`（严格对齐 `AI-Canvas-tauri` `ProjectSettings` 结构）。
pub(super) fn project_default_settings(styled: &Value, opts: &AiCanvasExportOptions) -> Value {
    let mut settings = Map::new();
    if let Some(vs) = project_visual_style(styled) {
        settings.insert("visualStyle".into(), vs);
    }
    settings.insert("modelAutoRouting".into(), json!(true));
    let mut generation = json!({
        "imageAspectRatio": "4:5",
        "imageSize": "2K",
        "videoAspectRatio": opts.video_aspect_ratio,
        "videoDuration": 15
    });
    // 工程设置只接受通用档位。H3 的专属档位由各视频节点携带。
    if !is_short_film_styled(styled) {
        generation["videoResolution"] = json!("1080p");
    } else if let Some(res @ ("480p" | "720p" | "1080p" | "4k")) = styled["short_film_resolution"].as_str() {
        generation["videoResolution"] = json!(res);
    }
    settings.insert("generation".into(), generation);
    Value::Object(settings)
}

#[cfg(test)]
#[path = "film_visual_tests.rs"]
mod tests;
