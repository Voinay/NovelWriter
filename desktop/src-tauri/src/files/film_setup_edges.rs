//! 短片定妆画布（`Canvas[0]`）母图依赖提示词与有向连线构建器。
//!
//! 严格对齐 `AI-Canvas-tauri` 双机制执行约定：
//! 1. `edges`（`sourceHandle: "right" -> targetHandle: "left"`）驱动 `batchExecute.ts` 拓扑排序与失败阻断；
//! 2. 衍生卡提示词内的 `@drama{母卡ID:母卡名}` 驱动 `generateImage.ts` / `promptResolver.ts` 在母图回填后自动走图生图参考；
//! 3. 仅在 `short_film_visual_mode` 下生效，常规小说定妆画布保持零连线透传。

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use super::is_short_film_styled;

/// 清洗描述句末多余中英文标点，拼接附带细节时杜绝 `。，` 与 `。。`。
pub(crate) fn join_clean_desc(summary: &str, bundled_details: &[String], fallback: &str) -> String {
    let mut base = summary
        .trim()
        .trim_end_matches(['。', '，', ',', ';', '；', '.'])
        .trim()
        .to_string();
    if base.is_empty() {
        base = fallback.trim().to_string();
    }
    let details: Vec<&str> = bundled_details
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !details.is_empty() {
        base.push_str("，包含");
        base.push_str(&details.join("、"));
    }
    base
}

/// 组装短片定妆提示词；若为同主体多态衍生卡，则注入 `@drama{母卡ID:母卡名}` 以驱动 AI-Canvas 图生图连戏。
pub(crate) fn format_short_film_card_prompt(
    kind: &str,
    name: &str,
    desc: &str,
    guide: &str,
    mother: Option<(&str, &str)>,
) -> String {
    let clean_desc = desc
        .trim()
        .trim_end_matches(['。', '，', ',', ';', '；', '.'])
        .trim();
    let clean_guide = guide.trim().trim_end_matches(['。', '.']).trim();
    let body = if clean_desc.is_empty() || clean_desc == name {
        name.to_string()
    } else {
        format!("{name}，{clean_desc}")
    };
    if let Some((mid, mname)) = mother {
        let token = format!("@drama{{{mid}:{mname}}}");
        let anchor_prefix = match kind {
            "character" => format!("沿用{token}的人物面部、体态与整体造型一致，仅呈现当前状态变化："),
            "location" => format!("沿用{token}的建筑结构、空间布局与主体材质一致，仅呈现当前状态与光影变化："),
            _ => format!("沿用{token}的器物主体造型、比例与材质一致，仅呈现当前状态变化："),
        };
        if body.contains(&format!("@drama{{{mid}:")) {
            format!("{body}。{clean_guide}。")
        } else {
            format!("{anchor_prefix}{body}。{clean_guide}。")
        }
    } else {
        format!("{body}。{clean_guide}。")
    }
}

/// 为 `Canvas[0]` 短片定妆画布构建母图→衍生状态卡有向依赖边（`right -> left`），确保 AI-Canvas 拓扑先出母图再图生图。
pub(crate) fn build_setup_dependency_edges(styled: &Value, nodes: &[Value]) -> Vec<Value> {
    if !is_short_film_styled(styled) {
        return Vec::new();
    }
    let mut primary_node_by_asset: HashMap<String, String> = HashMap::new();
    let mut parent_asset_by_asset: HashMap<String, String> = HashMap::new();
    for field in ["character_sheets", "scene_sheets", "prop_sheets"] {
        for item in styled.get(field).and_then(Value::as_array).into_iter().flatten() {
            let Some(aid) = item.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let parent = item
                .get("state_parent_asset_id")
                .or_else(|| item.get("parent_scene_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|p| !p.is_empty() && *p != aid);
            if let Some(pid) = parent {
                parent_asset_by_asset.insert(aid.to_string(), pid.to_string());
            }
        }
    }

    for node in nodes {
        let Some(nid) = node.get("id").and_then(Value::as_str) else { continue };
        let Some(aid) = node.pointer("/data/dramaAssetId").and_then(Value::as_str) else { continue };
        let is_base = nid.starts_with("node-setup-char-")
            || (nid.starts_with("node-setup-scene-") && !nid.starts_with("node-setup-scene-rev-"))
            || nid.starts_with("node-setup-prop-");
        if is_base {
            primary_node_by_asset.entry(aid.to_string()).or_insert_with(|| nid.to_string());
        }
    }

    let mut edges = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut push_edge = |src: &str, dst: &str| {
        if src == dst || !seen.insert((src.to_string(), dst.to_string())) {
            return;
        }
        edges.push(json!({
            "id": format!("edge-setup-{src}-to-{dst}"),
            "source": src,
            "target": dst,
            "sourceHandle": "right",
            "targetHandle": "left"
        }));
    };

    for node in nodes {
        let Some(nid) = node.get("id").and_then(Value::as_str) else { continue };
        let Some(aid) = node.pointer("/data/dramaAssetId").and_then(Value::as_str) else { continue };
        let is_variant_node = nid.starts_with("node-setup-outfit-")
            || nid.starts_with("node-setup-scenevar-")
            || nid.starts_with("node-setup-scene-rev-")
            || nid.starts_with("node-setup-propvar-");
        if is_variant_node {
            if let Some(base_nid) = primary_node_by_asset.get(aid) {
                push_edge(base_nid, nid);
            }
            continue;
        }
        if let Some(parent_aid) = parent_asset_by_asset.get(aid) {
            if let Some(parent_nid) = primary_node_by_asset.get(parent_aid) {
                push_edge(parent_nid, nid);
            }
        }
    }
    edges
}

/// 仅供 `SETUP_ASSETS.txt` 顶部展示当前生效的视觉风格说明。
pub(crate) fn setup_style_summary_line(styled: &Value) -> Option<String> {
    if !is_short_film_styled(styled) {
        return None;
    }
    let anchor = styled
        .get("visual_style_anchor")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let source = styled
        .get("visual_style_source")
        .and_then(Value::as_str)
        .unwrap_or("none");
    if anchor.is_empty() || source == "none" {
        Some("视觉风格：未强制锁定（由 AI-Canvas 项目设置或创作者自由选择）".into())
    } else {
        let label = match source {
            "override" => "用户显式指定（锁定）",
            "inherited" => "继承项目已有风格（锁定）",
            _ => "委托原话视觉线索（可在 AI-Canvas 调整）",
        };
        Some(format!("视觉风格[{label}]：{anchor}"))
    }
}
