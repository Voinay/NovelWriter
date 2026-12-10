//! `2.0` 剧集多模态视觉资产归一化器 —— 消除历史格式差异并自动清洗脏数据，100% 兼容磁盘数据。
//!
//! 声画分镜与多语种音色归一化由子模块 `normalizer_audio` 提供并在此统一重导出。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::drama::asset_stylist::{build_character_card, build_prop_card, build_scene_card};

pub use crate::drama::normalizer_audio::{
    normalize_drama_pack, normalize_music_pack, normalize_voice_cast,
};

/// 解析并清洗可能被序列化为 Python dict 字符串的名称与描述。
pub fn clean_python_dict_string(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.contains("'name'") {
        let name_re = Regex::new(r"'name'\s*:\s*'([^']+)'").ok();
        let rule_re = Regex::new(r"'(?:visual_and_rule|description)'\s*:\s*'([^']+)'").ok();
        let parsed_name = name_re
            .and_then(|r| r.captures(trimmed))
            .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()));
        let parsed_desc = rule_re
            .and_then(|r| r.captures(trimmed))
            .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()));
        if let Some(nm) = parsed_name {
            return (nm, parsed_desc);
        }
    }
    (trimmed.to_string(), None)
}

/// 校验并归一化场景树的 `parent_scene_id` 与 `parent_scene_relation`（去自指、去无效目标、去环、限深 ≤ 4）。
pub fn sanitize_scene_parent_links(scenes: &mut [Value]) {
    let valid_ids: HashSet<String> = scenes
        .iter()
        .filter_map(|s| s.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty()).map(String::from))
        .collect();
    let mut parent_map: HashMap<String, String> = HashMap::new();
    for s in scenes.iter() {
        let Some(id) = s.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()) else { continue };
        if let Some(pid) = s.get("parent_scene_id").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty() && *p != id && valid_ids.contains(*p)) {
            parent_map.insert(id.to_string(), pid.to_string());
        }
    }
    for s in scenes.iter_mut() {
        let id = s.get("asset_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let mut valid_parent = parent_map.get(&id).cloned();
        if let Some(ref start_p) = valid_parent {
            let mut seen = HashSet::from([id.clone()]);
            let mut cur = Some(start_p.clone());
            let mut depth = 0usize;
            while let Some(node) = cur {
                depth += 1;
                if !seen.insert(node.clone()) || depth > 4 {
                    valid_parent = None;
                    break;
                }
                cur = parent_map.get(&node).cloned();
            }
        }
        if let Some(obj) = s.as_object_mut() {
            if let Some(pid) = valid_parent {
                let rel = match obj.get("parent_scene_relation").and_then(Value::as_str).map(str::trim) {
                    Some("sub_area") => "sub_area",
                    _ => "adjacent",
                };
                obj.insert("parent_scene_id".into(), json!(pid));
                obj.insert("parent_scene_relation".into(), json!(rel));
            } else {
                obj.remove("parent_scene_id");
                obj.remove("parent_scene_relation");
            }
        }
    }
}

/// 归一化 `drama/styled_assets.json`（统一输出干净的 `character_sheets`、`scene_sheets`、`prop_sheets`）。
pub fn normalize_styled_assets(
    raw: Option<Value>,
    story_bible: &Value,
    greenlight_card: Option<&Value>,
) -> Value {
    let style_default = "写实电影光影质感，细腻材质纹理";
    let Some(mut doc) = raw else {
        let char_sheets: Vec<Value> = story_bible
            .get("characters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(idx, c)| build_character_card(&format!("char-{:03}", idx + 1), &c, style_default))
            .collect();

        let scene_sheets: Vec<Value> = greenlight_card
            .and_then(|g| g.get("reusable_canvas_scenes"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(idx, s)| {
                let seed = json!({
                    "name": s.get("name").and_then(Value::as_str).unwrap_or("主场景"),
                    "place_type": "内景",
                    "time_of_day": "夜晚",
                    "spatial_notes": s.get("visual_anchor").and_then(Value::as_str).unwrap_or("")
                });
                build_scene_card(&format!("scene-{:03}", idx + 1), &seed, style_default)
            })
            .collect();

        let prop_sheets: Vec<Value> = greenlight_card
            .and_then(|g| g.get("signature_props"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(idx, p)| {
                let seed = json!({
                    "name": p.get("name").and_then(Value::as_str).unwrap_or("关键道具"),
                    "description": p.get("visual_and_rule").and_then(Value::as_str).unwrap_or(""),
                    "scale_cm_note": "约成年人手掌可握尺寸（约15~20cm）"
                });
                build_prop_card(&format!("prop-{:03}", idx + 1), &seed, style_default)
            })
            .collect();

        return json!({
            "schema_version": "nw-styled-assets/2.0",
            "from_bible_seed": true,
            "visual_style_anchor": style_default,
            "character_sheets": char_sheets,
            "scene_sheets": scene_sheets,
            "prop_sheets": prop_sheets
        });
    };

    if doc.get("character_sheets").is_none() {
        let mapped: Vec<Value> = doc.get("characters").and_then(Value::as_array).cloned().unwrap_or_default()
            .into_iter().enumerate()
            .map(|(i, c)| json!({
                "asset_id": c.get("asset_id").or_else(|| c.get("id")).and_then(Value::as_str).unwrap_or(&format!("char-{:03}", i + 1)),
                "name": c.get("name").and_then(Value::as_str).unwrap_or("角色"),
                "aliases": c.get("aliases").cloned().unwrap_or_else(|| json!([])),
                "role": c.get("role").and_then(Value::as_str).unwrap_or(""),
                "is_object_speaker": c.get("is_object_speaker").and_then(Value::as_bool).unwrap_or(false),
                "appearance": c.get("appearance").and_then(Value::as_str).unwrap_or(""),
                "wardrobe_default": c.get("wardrobe_default").and_then(Value::as_str).unwrap_or("日常常服"),
                "aspect_ratio": "4:5",
                "primary_sheet_prompt": c.get("primary_sheet_prompt").or_else(|| c.get("prompt")).and_then(Value::as_str).unwrap_or(""),
                "outfit_variants": c.get("outfit_variants").or_else(|| c.get("wardrobe_variants")).cloned().unwrap_or_else(|| json!([])),
                "weapon_ids": c.get("weapon_ids").cloned().unwrap_or_else(|| json!([]))
            })).collect();
        doc["character_sheets"] = json!(mapped);
    }

    if doc.get("scene_sheets").is_none() {
        let mapped: Vec<Value> = doc.get("scenes").and_then(Value::as_array).cloned().unwrap_or_default()
            .into_iter().enumerate()
            .map(|(i, s)| json!({
                "asset_id": s.get("asset_id").or_else(|| s.get("id")).and_then(Value::as_str).unwrap_or(&format!("scene-{:03}", i + 1)),
                "name": s.get("name").and_then(Value::as_str).unwrap_or("场景"),
                "place_type": s.get("place_type").and_then(Value::as_str).unwrap_or("内景"),
                "time_of_day": s.get("time_of_day").and_then(Value::as_str).unwrap_or("夜晚"),
                "spatial_notes": s.get("spatial_notes").or_else(|| s.get("environment")).and_then(Value::as_str).unwrap_or(""),
                "four_view_prompt": s.get("four_view_prompt").or_else(|| s.get("prompt")).and_then(Value::as_str).unwrap_or(""),
                "reverse_angle_prompt": s.get("reverse_angle_prompt").or_else(|| s.get("reverse_angle_anchor")).and_then(Value::as_str).unwrap_or(""),
                "reverse_angle_optional": true,
                "state_variants": s.get("state_variants").cloned().unwrap_or_else(|| json!([])),
                "aspect_ratio": "16:9"
            })).collect();
        doc["scene_sheets"] = json!(mapped);
    }
    let v_style = doc.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(style_default).to_string();
    if let Some(arr) = doc.get_mut("character_sheets").and_then(Value::as_array_mut) {
        for (i, ch) in arr.iter_mut().enumerate() {
            let p = ch.get("primary_sheet_prompt").and_then(Value::as_str).unwrap_or("").trim();
            let is_stub = p.is_empty() || (p.starts_with("4:5竖版上二下三人物设定图，") && !p.contains("五个独立视图"));
            if is_stub {
                let cid = ch.get("asset_id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("char-{:03}", i + 1));
                let rebuilt = build_character_card(&cid, ch, &v_style);
                ch["primary_sheet_prompt"] = rebuilt["primary_sheet_prompt"].clone();
            }
        }
    }
    if let Some(arr) = doc.get_mut("scene_sheets").and_then(Value::as_array_mut) {
        sanitize_scene_parent_links(arr);
        for (i, sc) in arr.iter_mut().enumerate() {
            let p = sc.get("four_view_prompt").and_then(Value::as_str).unwrap_or("").trim();
            if p.is_empty() || (p.starts_with("16:9四宫格场景设定图（无人物），") && !p.contains("左上顶视平面图")) {
                let sid = sc.get("asset_id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("scene-{:03}", i + 1));
                let rebuilt = build_scene_card(&sid, sc, &v_style);
                sc["four_view_prompt"] = rebuilt["four_view_prompt"].clone();
                if sc.get("reverse_angle_prompt").and_then(Value::as_str).unwrap_or("").starts_with("180度反打立面视角，") {
                    sc["reverse_angle_prompt"] = rebuilt["reverse_angle_prompt"].clone();
                }
            }
        }
    }

    if doc.get("prop_sheets").is_none() {
        let mapped: Vec<Value> = doc.get("props").and_then(Value::as_array).cloned().unwrap_or_default()
            .into_iter().enumerate()
            .map(|(i, p)| {
                let is_weapon = p.get("is_weapon").and_then(Value::as_bool).unwrap_or_else(|| p.get("prop_type").and_then(Value::as_str) == Some("weapon"));
                json!({
                    "asset_id": p.get("asset_id").or_else(|| p.get("id")).and_then(Value::as_str).unwrap_or(&format!("prop-{:03}", i + 1)),
                    "name": p.get("name").and_then(Value::as_str).unwrap_or("道具"),
                    "is_weapon": is_weapon,
                    "owner_name": p.get("owner_name").or_else(|| p.get("owner_character")).and_then(Value::as_str).unwrap_or(""),
                    "neutral_gray_808080_required": p.get("neutral_gray_808080_required").and_then(Value::as_bool).unwrap_or(true),
                    "scale_cm_note": p.get("scale_cm_note").and_then(Value::as_str).unwrap_or(""),
                    "description": p.get("description").and_then(Value::as_str).unwrap_or(""),
                    "image_generation_prompt": p.get("image_generation_prompt").or_else(|| p.get("prompt")).and_then(Value::as_str).unwrap_or(""),
                    "state_variants": p.get("state_variants").cloned().unwrap_or_else(|| json!([])),
                    "aspect_ratio": "1:1"
                })
            }).collect();
        doc["prop_sheets"] = json!(mapped);
    }

    if let Some(scenes) = doc.get_mut("scene_sheets").and_then(Value::as_array_mut) {
        for s in scenes.iter_mut() {
            if s.get("state_variants").is_none() {
                s["state_variants"] = json!([]);
            }
        }
    }

    if let Some(props) = doc.get_mut("prop_sheets").and_then(Value::as_array_mut) {
        for p in props.iter_mut() {
            if p.get("state_variants").is_none() {
                p["state_variants"] = json!([]);
            }
            let raw_name = p.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let (clean_nm, parsed_desc) = clean_python_dict_string(&raw_name);
            if clean_nm != raw_name {
                p["name"] = json!(clean_nm);
                if let Some(d) = parsed_desc {
                    if p.get("description").and_then(Value::as_str).unwrap_or("").is_empty() {
                        p["description"] = json!(d);
                    }
                    let old_prompt = p.get("image_generation_prompt").and_then(Value::as_str).unwrap_or("");
                    if old_prompt.contains(&raw_name) {
                        p["image_generation_prompt"] = json!(old_prompt.replace(&raw_name, &format!("{}（{}）", clean_nm, d)));
                    }
                }
            }
        }
    }
    doc
}
