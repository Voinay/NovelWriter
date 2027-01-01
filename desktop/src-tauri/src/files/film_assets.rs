//! 短片视觉资产卡片保真构建器 —— 严格隔离常规小说兜底，不伪造未提供的身份/场景/道具资料。
//!
//! 严格对齐 `AI-Canvas-tauri` 的 `dramaAssetTransferFormat.ts` 字段白名单：
//! - `character` 必填仅 `identity`；`ageBand`、`gender`、`personality`、`wardrobeDefault`、`voiceNotes` 均为可选；
//! - `scene` 的 `placeType`、`timeOfDay`、`atmosphere`、`spatialNotes` 均为可选；
//! - `prop` 的 `ownerName`、`category`、`significance`、`propType` 均为可选。

use serde_json::{json, Map, Value};

use crate::files::archive_assets_ext::{
    build_voice_notes, format_char_visual_notes, format_prop_visual_notes, format_scene_visual_notes,
};

fn opt_str(v: &Value, keys: &[&str], trunc: fn(&str, usize) -> String, max_c: usize) -> Option<String> {
    keys.iter()
        .filter_map(|k| v.get(*k).and_then(Value::as_str))
        .map(|s| trunc(s, max_c))
        .find(|s| !s.is_empty())
}

fn opt_gender(c: &Value, matched_v: Option<&Value>) -> Option<String> {
    for src in [Some(c), matched_v].into_iter().flatten() {
        if let Some(raw) = src.get("gender").and_then(Value::as_str).map(str::trim) {
            if !raw.is_empty() {
                return Some(raw.to_string());
            }
        }
    }
    None
}

/// 构建短片模式下的保真角色卡（不伪造青年、男、日常常服、招牌动作或虚构音色描述）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_short_film_character_card(
    idx: usize,
    c: &Value,
    cid: &str,
    cname: &str,
    aliases: Vec<String>,
    matched_v: Option<&Value>,
    ts: u64,
    trunc: fn(&str, usize) -> String,
    voice_text: fn(&str) -> String,
) -> Value {
    let role = opt_str(c, &["role", "story_role", "storyRole"], trunc, 160);
    let identity = opt_str(c, &["identity"], trunc, 160)
        .or_else(|| role.clone())
        .or_else(|| opt_str(c, &["base_name"], trunc, 100))
        .unwrap_or_else(|| cname.to_string());
    let appearance = opt_str(c, &["appearance"], trunc, 400).unwrap_or_default();
    let wardrobe = opt_str(c, &["wardrobe_default", "wardrobeDefault"], trunc, 240);
    let age_band = opt_str(c, &["age_band", "ageBand"], trunc, 60);
    let gender = opt_gender(c, matched_v);
    let personality = opt_str(c, &["personality"], trunc, 320);
    let explicit_voice = opt_str(c, &["voice_notes", "voiceNotes"], trunc, 400);
    let v_notes = if matched_v.is_some() {
        Some(build_voice_notes(matched_v, voice_text))
    } else {
        explicit_voice
    };

    let summary = match (&role, appearance.is_empty()) {
        (Some(r), false) => trunc(&format!("{r}。{appearance}"), 480),
        (Some(r), true) => r.clone(),
        (None, false) => appearance.clone(),
        (None, true) => cname.to_string(),
    };
    let visual_notes = if let Some(ref w) = wardrobe {
        trunc(&format_char_visual_notes(&appearance, w, c.get("outfit_variants")), 1600)
    } else if !appearance.is_empty() {
        let mut base = format!("【外观】{appearance}");
        if c.get("outfit_variants").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            let full = format_char_visual_notes(&appearance, "", c.get("outfit_variants"));
            if let Some(pos) = full.find(" 【同人物多服装变体】") {
                base.push_str(&full[pos..]);
            }
        }
        trunc(&base, 1600)
    } else {
        cname.to_string()
    };

    let mut card = Map::new();
    card.insert("id".into(), json!(cid));
    card.insert("libraryOrder".into(), json!(idx));
    card.insert("kind".into(), json!("character"));
    card.insert("name".into(), json!(cname));
    card.insert("key".into(), json!(format!("char_{:03}", idx + 1)));
    card.insert("aliases".into(), json!(aliases));
    card.insert("summary".into(), json!(summary));
    card.insert("visualNotes".into(), json!(visual_notes));
    if let Some(r) = role {
        card.insert("storyRole".into(), json!(r));
    }
    card.insert("importance".into(), json!(if idx < 4 { "main" } else { "supporting" }));
    card.insert("confirmed".into(), json!(true));
    card.insert("createdAt".into(), json!(ts));
    card.insert("updatedAt".into(), json!(ts));
    card.insert("source".into(), json!("ai"));
    card.insert("identity".into(), json!(identity));
    if let Some(ab) = age_band {
        card.insert("ageBand".into(), json!(ab));
    }
    if let Some(g) = gender {
        card.insert("gender".into(), json!(g));
    }
    if let Some(p) = personality {
        card.insert("personality".into(), json!(p));
    }
    if let Some(w) = wardrobe {
        card.insert("wardrobeDefault".into(), json!(w));
    }
    if let Some(vn) = v_notes {
        card.insert("voiceNotes".into(), json!(vn));
    }
    card.insert("relationships".into(), json!([]));
    card.insert("referenceImages".into(), json!([]));
    card.insert("voiceClips".into(), json!([]));
    card.insert("refmods".into(), json!([]));
    card.insert("actions".into(), json!([]));
    Value::Object(card)
}

/// 构建短片模式下的保真场景卡（不伪造“内景·夜晚”与“电影级戏剧光影层次”）。
pub(crate) fn build_short_film_scene_card(
    idx: usize,
    s: &Value,
    sid: &str,
    sname: &str,
    ts: u64,
    trunc: fn(&str, usize) -> String,
) -> Value {
    let ptype = opt_str(s, &["place_type", "placeType"], trunc, 40);
    let tod = opt_str(s, &["time_of_day", "timeOfDay"], trunc, 40);
    let atmosphere = opt_str(s, &["atmosphere"], trunc, 120);
    let spatial = opt_str(s, &["spatial_notes", "spatialNotes"], trunc, 500).unwrap_or_default();
    let four_view = s.get("four_view_prompt").or_else(|| s.get("prompt")).and_then(Value::as_str).unwrap_or("");
    let reverse = s.get("reverse_angle_prompt").and_then(Value::as_str).unwrap_or("");
    let scene_vnotes = format_scene_visual_notes(&spatial, four_view, reverse, s.get("state_variants"));

    let summary = match (&ptype, &tod) {
        (Some(p), Some(t)) => trunc(&format!("{sname}（{p}·{t}）"), 400),
        (Some(p), None) => trunc(&format!("{sname}（{p}）"), 400),
        (None, Some(t)) => trunc(&format!("{sname}（{t}）"), 400),
        (None, None) if !spatial.is_empty() => trunc(&spatial, 400),
        (None, None) => sname.to_string(),
    };

    let mut card = Map::new();
    card.insert("id".into(), json!(sid));
    card.insert("kind".into(), json!("scene"));
    card.insert("name".into(), json!(sname));
    card.insert("key".into(), json!(format!("scene_{:03}", idx + 1)));
    card.insert("summary".into(), json!(summary));
    card.insert("visualNotes".into(), json!(trunc(&scene_vnotes, 2800)));
    card.insert("importance".into(), json!(if idx < 6 { "main" } else { "supporting" }));
    card.insert("confirmed".into(), json!(true));
    card.insert("createdAt".into(), json!(ts));
    card.insert("updatedAt".into(), json!(ts));
    card.insert("source".into(), json!("ai"));
    if let Some(p) = ptype {
        card.insert("placeType".into(), json!(p));
    }
    if let Some(t) = tod {
        card.insert("timeOfDay".into(), json!(t));
    }
    if let Some(a) = atmosphere {
        card.insert("atmosphere".into(), json!(a));
    }
    if !spatial.is_empty() {
        card.insert("spatialNotes".into(), json!(spatial));
    }
    card.insert("referenceImages".into(), json!([]));
    Value::Object(card)
}

/// 构建短片模式下的保真道具卡（不伪造“标准手持尺寸”或公共归属）。
pub(crate) fn build_short_film_prop_card(
    idx: usize,
    p: &Value,
    pid: &str,
    pname: &str,
    ts: u64,
    trunc: fn(&str, usize) -> String,
) -> (Value, Option<String>, bool) {
    let desc = opt_str(p, &["description"], trunc, 400).unwrap_or_else(|| pname.to_string());
    let scale = opt_str(p, &["scale_cm_note", "scaleCmNote"], trunc, 160);
    let owner = opt_str(p, &["owner_name", "ownerName"], trunc, 120);
    let significance = opt_str(p, &["significance"], trunc, 200);
    let category = opt_str(p, &["category"], trunc, 80);
    let is_weapon = p.get("is_weapon").and_then(Value::as_bool) == Some(true);
    let gray = p.get("neutral_gray_808080_required").and_then(Value::as_bool) == Some(true);
    let img_prompt = p.get("image_generation_prompt").or_else(|| p.get("prompt")).and_then(Value::as_str).unwrap_or("");

    let summary = match &scale {
        Some(sc) => trunc(&format!("{desc}（{sc}）"), 480),
        None => trunc(&desc, 480),
    };
    let prop_vnotes = if let Some(ref sc) = scale {
        format_prop_visual_notes(&desc, sc, gray, img_prompt, p.get("state_variants"))
    } else {
        let mut parts = Vec::new();
        if !img_prompt.trim().is_empty() {
            parts.push(format!("【道具定妆提示词】{}", img_prompt.trim()));
        }
        if !desc.is_empty() {
            parts.push(desc.clone());
        }
        if gray {
            parts.push("背景：#808080中性灰底。".into());
        }
        parts.join("\n")
    };

    let mut card = Map::new();
    card.insert("id".into(), json!(pid));
    card.insert("kind".into(), json!("prop"));
    card.insert("name".into(), json!(pname));
    card.insert("key".into(), json!(format!("prop_{:03}", idx + 1)));
    card.insert("summary".into(), json!(summary));
    card.insert("visualNotes".into(), json!(trunc(&prop_vnotes, 2800)));
    card.insert("importance".into(), json!(if idx < 8 || is_weapon { "main" } else { "supporting" }));
    card.insert("confirmed".into(), json!(true));
    card.insert("createdAt".into(), json!(ts));
    card.insert("updatedAt".into(), json!(ts));
    card.insert("source".into(), json!("ai"));
    if let Some(ref ow) = owner {
        card.insert("ownerName".into(), json!(ow));
    }
    if let Some(cat) = category {
        card.insert("category".into(), json!(cat));
    } else if is_weapon {
        card.insert("category".into(), json!("随身法器/工具"));
    }
    if let Some(sig) = significance {
        card.insert("significance".into(), json!(sig));
    }
    card.insert("referenceImages".into(), json!([]));
    if is_weapon {
        card.insert("propType".into(), json!("weapon"));
    }
    (Value::Object(card), owner, is_weapon)
}
