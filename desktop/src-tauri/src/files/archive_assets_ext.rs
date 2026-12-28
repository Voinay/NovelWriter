//! AI-Canvas 资产扩展辅助模块 —— 同人物多服装、同场景多变化、真实参考台词与旁白/纯发声角色打包。

use regex::Regex;
use serde_json::{json, Value};
use super::archive_assets::read_bound_voice;
use crate::response::AppResult;
use std::collections::HashSet;
use std::path::Path;

use crate::files::archive_assets::PackedMediaBlob;

/// 优先按 `character_id`、其次按名称、再次按别名匹配 `voice_casting.json` 中的声音档案。
pub fn find_matching_voice<'a>(
    voice_chars: &'a [Value],
    cid: &str,
    name: &str,
    aliases: &[String],
) -> Option<&'a Value> {
    voice_chars
        .iter()
        .find(|v| v.get("character_id").and_then(Value::as_str).map(str::trim) == Some(cid))
        .or_else(|| {
            voice_chars
                .iter()
                .find(|v| v.get("name").and_then(Value::as_str).map(str::trim) == Some(name))
        })
        .or_else(|| {
            voice_chars.iter().find(|v| {
                let vn = v.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
                !vn.is_empty() && aliases.iter().any(|a| a.trim() == vn)
            })
        })
}

/// 提取角色音色描述（保留原始 `voice_design_prompt` 精准文本，仅在有非普通话方言或静音锁时补充标注）。
pub fn build_voice_notes(matched_v: Option<&Value>, sanitize: fn(&str) -> String) -> String {
    let base = matched_v.into_iter()
        .flat_map(|v| [v.get("voice_design_prompt"), v.get("voice_notes")])
        .flatten().filter_map(Value::as_str).map(sanitize)
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "吐字清晰贴合角色性格".into());
    let Some(v) = matched_v else { return base };
    let mut parts = vec![base.clone()];
    if v.get("no_dialogue").and_then(Value::as_bool) == Some(true) && !base.contains("无对白") {
        parts.push("【无对白/静音角色】".into());
    }
    let dialect = v
        .get("language_or_dialect")
        .or_else(|| v.get("dialect_tag"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if !dialect.is_empty() && dialect != "中文·普通话" {
        let short = dialect.strip_prefix("中文·").unwrap_or(dialect).trim();
        if !short.is_empty() && !base.contains(short) {
            parts.push(format!("【语种/方言锁：{short}】"));
        }
    }
    sanitize(&parts.join(" "))
}

/// 提取角色锁定参考音对应的真实参考台词（去除动作括号，兜底 `"角色参考干声"`）。
pub fn extract_voice_transcript(matched_v: Option<&Value>, sanitize: fn(&str) -> String) -> String {
    let raw = matched_v
        .and_then(|v| v.pointer("/voice_samples/primary_timbre/transcript"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if raw.is_empty() {
        return "角色参考干声".into();
    }
    let cleaned = Regex::new(r"（[^）]*）|\([^)]*\)|【[^】]*】")
        .map(|re| re.replace_all(raw, "").split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|_| raw.to_string());
    let safe = sanitize(&cleaned);
    if safe.is_empty() { "角色参考干声".into() } else { safe.chars().take(200).collect() }
}

/// 组装包含「同人物多服装变体（共享脸部与音色）」的结构化角色 `visualNotes`。
pub fn format_char_visual_notes(appearance: &str, wardrobe: &str, outfit_variants: Option<&Value>) -> String {
    let mut out = format!("【外观】{appearance} 【默认常服】{wardrobe}");
    let Some(arr) = outfit_variants.and_then(Value::as_array) else { return out };
    let mut items = Vec::new();
    for (i, v) in arr.iter().take(8).enumerate() {
        let nm = v.get("variant_name").or_else(|| v.get("label")).and_then(Value::as_str).unwrap_or("").trim();
        let pr = v.get("outfit_prompt").or_else(|| v.get("wardrobe_desc")).and_then(Value::as_str).unwrap_or("").trim();
        if !nm.is_empty() || !pr.is_empty() {
            items.push(format!("{}.{}：{}", i + 1, if nm.is_empty() { "换装" } else { nm }, pr));
        }
    }
    if !items.is_empty() {
        out.push_str(" 【同人物多服装变体】");
        out.push_str(&items.join("；"));
    }
    out
}

/// 组装包含「四视图母版提示词 + 180°反打提示词 + 空间锚点 + 同场景多状态变化」的完整场景 `visualNotes`。
pub fn format_scene_visual_notes(
    spatial: &str,
    four_view_prompt: &str,
    reverse_angle_prompt: &str,
    state_variants: Option<&Value>,
) -> String {
    let mut parts = Vec::new();
    if !four_view_prompt.trim().is_empty() {
        parts.push(format!("【四视图母版提示词】{}", four_view_prompt.trim()));
    }
    if !reverse_angle_prompt.trim().is_empty() {
        parts.push(format!("【可选180°反打提示词（按需单补）】{}", reverse_angle_prompt.trim()));
    }
    if !spatial.trim().is_empty() {
        parts.push(format!("【正反打空间锚点】{}", spatial.trim()));
    }
    if let Some(arr) = state_variants.and_then(Value::as_array) {
        let mut items = Vec::new();
        for (i, v) in arr.iter().take(8).enumerate() {
            let nm = v.get("variant_name").and_then(Value::as_str).unwrap_or("").trim();
            let tod = v.get("time_of_day").and_then(Value::as_str).unwrap_or("").trim();
            let pr = v.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim();
            if !nm.is_empty() || !pr.is_empty() {
                let t = if tod.is_empty() { String::new() } else { format!("({tod})") };
                items.push(format!("{}.{}{t}：{}", i + 1, if nm.is_empty() { "变体" } else { nm }, pr));
            }
        }
        if !items.is_empty() {
            parts.push(format!("【同场景多状态变化】{}", items.join("；")));
        }
    }
    parts.join("\n")
}

/// 组装包含「道具定妆提示词 + 尺寸背景 + 同道具多状态变化」的完整道具 `visualNotes`。
pub fn format_prop_visual_notes(
    desc: &str,
    scale: &str,
    gray: bool,
    image_prompt: &str,
    state_variants: Option<&Value>,
) -> String {
    let mut parts = Vec::new();
    if !image_prompt.trim().is_empty() {
        parts.push(format!("【道具定妆提示词】{}", image_prompt.trim()));
    }
    parts.push(format!(
        "{desc}。尺寸：{scale}。背景：{}。",
        if gray { "#808080中性灰底" } else { "纯净棚拍底" }
    ));
    if let Some(arr) = state_variants.and_then(Value::as_array) {
        let mut items = Vec::new();
        for (i, v) in arr.iter().take(8).enumerate() {
            let nm = v.get("variant_name").and_then(Value::as_str).unwrap_or("").trim();
            let cond = v.get("condition").and_then(Value::as_str).unwrap_or("").trim();
            let pr = v.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim();
            if !nm.is_empty() || !pr.is_empty() {
                let c = if cond.is_empty() { String::new() } else { format!("({cond})") };
                items.push(format!("{}.{}{c}：{}", i + 1, if nm.is_empty() { "形态" } else { nm }, pr));
            }
        }
        if !items.is_empty() {
            parts.push(format!("【同道具多状态变化】{}", items.join("；")));
        }
    }
    parts.join("\n")
}

/// 追加「旁白」与「纯发声角色（如未露面中介）」的标准化声纹角色卡，确保短剧与有声书 100% 同音色。
#[allow(clippy::too_many_arguments)]
pub fn append_extra_voice_cards(
    proj_dir: &Path,
    voice_chars: &[Value],
    exported_ids: &HashSet<String>,
    exported_names: &HashSet<String>,
    include_voice_media: bool,
    ts: u64,
    chars_out: &mut Vec<Value>,
    media_blobs: &mut Vec<PackedMediaBlob>,
    sanitize: fn(&str) -> String,
    trunc_fn: fn(&str, usize) -> String,
) -> AppResult<()> {
    for v in voice_chars {
        let cid = v.get("character_id").and_then(Value::as_str).unwrap_or("").trim();
        let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if cid.is_empty() || name.is_empty() || exported_ids.contains(cid) || exported_names.contains(name) {
            continue;
        }
        let is_nar = v.get("is_narrator").and_then(Value::as_bool) == Some(true) || name == "旁白";
        let is_vo = v.get("voice_only").and_then(Value::as_bool) == Some(true);
        let has_ref = v.pointer("/local_reference_audio/rel_path").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
        if !is_vo && !has_ref {
            continue;
        }
        let idx = chars_out.len();
        let cname = trunc_fn(name, 100);
        let role = trunc_fn(
            v.get("role").and_then(Value::as_str).unwrap_or(if is_nar { "旁白 / 讲述人" } else { "纯发声配角" }),
            160,
        );
        let v_notes = build_voice_notes(Some(v), sanitize);
        let mut card = json!({
            "id": cid, "libraryOrder": idx, "kind": "character", "name": cname,
            "key": format!("char_{:03}", idx + 1), "aliases": [],
            "summary": trunc_fn(&format!("{role}（声音角色卡，供短剧/有声读物统一配音）"), 480),
            "visualNotes": trunc_fn(&format!("【声音定位】{role}（纯声音/画外音资产，无需强行出镜）"), 600),
            "storyRole": role, "importance": "supporting", "confirmed": true,
            "createdAt": ts, "updatedAt": ts, "source": "ai", "identity": role,
            "ageBand": "青年", "gender": if v_notes.contains('女') { "女" } else { "男" },
            "personality": role, "wardrobeDefault": "画外音/无固定造型",
            "voiceNotes": v_notes, "relationships": [], "referenceImages": [],
            "voiceClips": [], "refmods": [], "actions": []
        });
        if include_voice_media {
            bind_voice_clips(proj_dir, v, &mut card, media_blobs, ts, sanitize)?;
        }
        chars_out.push(card);
    }
    Ok(())
}

/// 桌面定妆声纹优先。兼容 CLI 已生成的试听，限本项目 drama/voices 内的音频。
pub(super) fn bind_voice_clips(
    root: &Path, voice: &Value, card: &mut Value, blobs: &mut Vec<PackedMediaBlob>,
    ts: u64, sanitize: fn(&str) -> String,
) -> AppResult<()> {
    let cid = card["id"].as_str().unwrap_or_default();
    let mut clips = Vec::new();
    let bound = voice.get("local_reference_audio").map(|v| (v, true));
    let samples = voice.pointer("/voice_samples/primary_timbre").into_iter()
        .chain(voice.pointer("/voice_samples/emotion_clips").and_then(Value::as_array).into_iter().flatten());
    for (clip, reference) in bound.into_iter().chain(samples.map(|v| (v, false))) {
        let (id, kind, mid, label, transcript, path) = if reference {
            let label = clip["file_name"].as_str().unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("");
            let label = if label.trim().is_empty() { "参考声纹" } else { label };
            (format!("clip-{cid}-ref"), "timbre", format!("media-voice-{cid}"), label,
             extract_voice_transcript(Some(voice), sanitize), clip.clone())
        } else {
            let Some(file) = clip["prerendered_file"].as_str().filter(|v| !v.trim().is_empty()) else { continue };
            let Some(id) = clip["clip_id"].as_str().filter(|v| !v.is_empty() && v.len() <= 128
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))) else { continue };
            let full = root.join(file);
            let Ok(rel) = full.strip_prefix(root) else { continue };
            if !rel.starts_with("drama/voices") { continue; }
            let kind = clip["kind"].as_str().filter(|v| matches!(*v, "timbre" | "line" | "emotion" | "other")).unwrap_or("timbre");
            let label = clip["label"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("角色试听");
            let hash = crate::drama::shotlist_compiler::sha256_hex(&format!("{cid}/{id}"));
            (id.to_owned(), kind, format!("media-voice-sample-{}", &hash[..32]), label,
             sanitize(clip["transcript"].as_str().unwrap_or("")), json!({"rel_path": rel}))
        };
        if clips.iter().any(|v: &Value| v["id"] == id) { continue; }
        let Some((ext, source)) = read_bound_voice(root, Some(&path))? else { continue };
        let rel_media_path = format!("media/{mid}.{ext}");
        let mut item = json!({
            "id": id, "kind": kind, "label": sanitize(label), "audioUrl": format!("aicasset-media:{mid}"),
            "transcript": transcript, "createdAt": ts, "updatedAt": ts
        });
        if let Some(d) = clip["duration_sec"].as_f64().filter(|d| *d > 0.0) {
            item["durationSec"] = json!(d);
        }
        clips.push(item);
        blobs.push(PackedMediaBlob {
            media_id: mid, archive_rel: format!("assets/{rel_media_path}"), rel_media_path, source,
        });
    }
    if let Some(primary) = clips.first() {
        card["primaryVoiceClipId"] = primary["id"].clone();
        card["voiceClips"] = Value::Array(clips);
    }
    Ok(())
}
