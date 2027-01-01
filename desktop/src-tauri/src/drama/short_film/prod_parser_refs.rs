//! 导演分镜中可选 `coreAssets` 与逐镜 `referenceIntent` 的宽容无损解析器。
//!
//! 关键不变量：
//! 1. 旧格式分镜 JSON 缺少 `coreAssets` / `referenceIntent` 时严格返回 `None`，绝不凭空补成“明确不用图”；
//! 2. 不做子串合并、不强行删减单镜关键道具，完整保留导演声明的状态标签与显式理由。

use serde_json::Value;

use super::prod_refs::{FilmCoreAsset, FilmShotReferenceIntent, FilmShotVisualRef};

fn s_field(v: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = v.get(*k).and_then(Value::as_str) {
            return s.trim().to_string();
        }
    }
    String::new()
}

fn opt_s(v: &Value, keys: &[&str]) -> Option<String> {
    let s = s_field(v, keys);
    (!s.is_empty()).then_some(s)
}

fn s_vec(v: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        if let Some(arr) = v.get(*k).and_then(Value::as_array) {
            return arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
    }
    vec![]
}

/// 解析顶层可选 `coreAssets` 数组（JSON 中不存在该字段时返回 `None`）。
pub(crate) fn parse_core_assets(doc: &Value, warnings: &mut Vec<String>) -> Option<Vec<FilmCoreAsset>> {
    let val = doc.get("coreAssets").or_else(|| doc.get("core_assets"))?;
    let Some(arr) = val.as_array() else {
        warnings.push("coreAssets 不是数组格式，已忽略该字段。".into());
        return None;
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let name = s_field(item, &["name", "label"]);
        let key_raw = s_field(item, &["assetKey", "asset_key", "key", "id"]);
        let asset_key = if key_raw.is_empty() {
            if !name.is_empty() {
                name.clone()
            } else {
                format!("asset-{}", idx + 1)
            }
        } else {
            key_raw
        };
        let display_name = if name.is_empty() { asset_key.clone() } else { name };
        let kind_raw = s_field(item, &["kind", "type"]).to_ascii_lowercase();
        let kind = match kind_raw.as_str() {
            "character" | "location" | "prop" => kind_raw,
            "scene" | "place" => "location".into(),
            "role" | "person" => "character".into(),
            _ => {
                warnings.push(format!("核心资产「{display_name}」缺少有效 kind，已归类为 prop。"));
                "prop".into()
            }
        };
        let imp_raw = s_field(item, &["importance", "priority"]).to_ascii_lowercase();
        let importance = match imp_raw.as_str() {
            "core_continuity" | "single_shot_key" | "explicit_binding" => imp_raw,
            _ => "core_continuity".into(),
        };
        out.push(FilmCoreAsset {
            asset_key,
            kind,
            name: display_name,
            state_label: opt_s(item, &["stateLabel", "state_label", "state"]),
            importance,
            visual_summary: opt_s(item, &["visualSummary", "visual_summary", "summary"]),
            bundled_details: s_vec(item, &["bundledDetails", "bundled_details"]),
            existing_asset_ref: opt_s(item, &["existingAssetRef", "existing_asset_ref", "existingRef"]),
        });
    }
    Some(out)
}

/// 解析单镜可选 `referenceIntent` 对象（旧分镜未提供时严格返回 `None`）。
pub(crate) fn parse_shot_reference_intent(item: &Value) -> Option<FilmShotReferenceIntent> {
    let raw = item
        .get("referenceIntent")
        .or_else(|| item.get("reference_intent"))
        .filter(|v| v.is_object())?;

    let visual_refs = raw
        .get("visualRefs")
        .or_else(|| raw.get("visual_refs"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|vr| {
                    if let Some(simple) = vr.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        return Some(FilmShotVisualRef {
                            asset_key: simple.to_string(),
                            state_label: None,
                            role: "subject".into(),
                            required: true,
                            reason: None,
                        });
                    }
                    let key = s_field(vr, &["assetKey", "asset_key", "key", "id", "name"]);
                    // 显式选择却没有有效键的条目应交由体检指出，不能当作旧稿自动补图。
                    if !vr.is_object() && !vr.is_string() {
                        return None;
                    }
                    let role_raw = s_field(vr, &["role"]).to_ascii_lowercase();
                    let role = match role_raw.as_str() {
                        "subject" | "location" | "key_prop" | "state_anchor" => role_raw,
                        _ => "subject".into(),
                    };
                    let required = vr.get("required").and_then(Value::as_bool).unwrap_or(true);
                    Some(FilmShotVisualRef {
                        asset_key: key,
                        state_label: opt_s(vr, &["stateLabel", "state_label", "state"]),
                        role,
                        required,
                        reason: opt_s(vr, &["reason", "note"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let no_visual_refs_needed = raw
        .get("noVisualRefsNeeded")
        .or_else(|| raw.get("no_visual_refs_needed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    Some(FilmShotReferenceIntent {
        visual_refs,
        no_visual_refs_needed,
        voice_only_speakers: s_vec(raw, &["voiceOnlySpeakers", "voice_only_speakers"]),
        voice_ref_speakers: s_vec(raw, &["voiceRefSpeakers", "voice_ref_speakers"]),
        set_dressing: s_vec(raw, &["setDressing", "set_dressing"]),
        space_group: opt_s(raw, &["spaceGroup", "space_group"]),
        state_transition: opt_s(raw, &["stateTransition", "state_transition"]),
    })
}
