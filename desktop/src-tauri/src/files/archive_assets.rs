//! AI-Canvas 白名单资产库（`DramaAssetLibrary`）与参考音频提取器。
//!
//! 严格对齐 `AI-Canvas-tauri` 的 `dramaAssetTransferFormat.ts` 字段白名单：
//! 1. 为 `project.json` 输出 `{"version": 2, "lastExtract": ..., "characters": [...], "scenes": [...], "props": [...]}`；
//! 2. 为 `.aicassets` 输出武器优先排序的扁平白名单 `assets` 数组与带 SHA-256 的 `media` 清单。

use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path};
use std::time::{SystemTime, UNIX_EPOCH};
use flate2::write::GzEncoder;
use flate2::Compression;
use tar::{Builder, Header};

use crate::drama::voice_actions::MAX_AUDIO_UPLOAD_BYTES;
use crate::files::archive_assets_ext::{
    append_extra_voice_cards, build_voice_notes, extract_voice_transcript, find_matching_voice,
    format_char_visual_notes, format_prop_visual_notes, format_scene_visual_notes,
};
use crate::files::archive_ref_images::{append_locked_variant_cards, bind_reference_images_to_assets, media_kind_for_path};
use crate::response::{AppError, AppResult};

/// 待封入归档 `assets/media/` 的角色参考音频二进制块。
pub struct PackedMediaBlob {
    pub media_id: String,
    pub rel_media_path: String,
    pub archive_rel: String,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// 组装完成的双形态资产结构（供 `project.json` 与 `.aicassets` 分别使用）。
pub struct BuiltDramaAssets {
    pub drama_library: Value,
    pub flat_transfer_assets: Vec<Value>,
    pub media_blobs: Vec<PackedMediaBlob>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn detach_mentions(text: &str) -> String {
    let re = Regex::new(r"@(?:drama)?\{[^:}]*:([^}]*)\}").unwrap();
    let step1 = re.replace_all(text, "$1");
    step1.replace("@drama{", "＠drama{").replace("@asset{", "＠asset{")
}

fn trunc(s: &str, max_c: usize) -> String {
    let trimmed: String = detach_mentions(s).trim().chars().take(max_c).collect();
    trimmed.trim().to_string()
}

fn voice_text(value: &str) -> String {
    let text = detach_mentions(value).replace('\0', "");
    text[..text.floor_char_boundary(64 * 1024)].trim().to_owned()
}

fn read_bound_voice(proj_dir: &Path, reference: &Value) -> Option<(String, Vec<u8>)> {
    let relative = Path::new(reference.get("rel_path")?.as_str()?.trim());
    if !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let ext = relative.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp3" | "wav" | "m4a") {
        return None;
    }
    let project = proj_dir.canonicalize().ok()?;
    let path = project.join(relative).canonicalize().ok()?;
    if !path.starts_with(&project) || !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(MAX_AUDIO_UPLOAD_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() <= MAX_AUDIO_UPLOAD_BYTES).then_some((ext, bytes))
}

/// 构建严格通过 `AI-Canvas` 校验的 `DramaAssetLibrary` 与 `.aicassets` 白名单数组。
pub fn build_whitelisted_assets_and_media(
    proj_dir: &Path,
    series_title: &str,
    styled_assets: &Value,
    voice_cast: &Value,
    include_voice_media: bool,
) -> BuiltDramaAssets {
    let ts = now_ms();
    let mut media_blobs = Vec::new();
    let mut owner_weapons: HashMap<String, Vec<String>> = HashMap::new();
    let mut valid_weapon_ids = std::collections::HashSet::new();

    let mut props_out = Vec::new();
    if let Some(props) = styled_assets.get("prop_sheets").and_then(Value::as_array) {
        for (idx, p) in props.iter().enumerate() {
            let pid = p.get("asset_id").and_then(Value::as_str).unwrap_or("prop-001").to_string();
            let pname = trunc(p.get("name").and_then(Value::as_str).unwrap_or("道具"), 100);
            let desc = trunc(p.get("description").and_then(Value::as_str).unwrap_or(&pname), 400);
            let scale = trunc(p.get("scale_cm_note").and_then(Value::as_str).unwrap_or("标准手持尺寸"), 160);
            let owner = p.get("owner_name").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let is_weapon = p.get("is_weapon").and_then(Value::as_bool) == Some(true);
            let gray = p.get("neutral_gray_808080_required").and_then(Value::as_bool) == Some(true);

            let img_prompt = p.get("image_generation_prompt").or_else(|| p.get("prompt")).and_then(Value::as_str).unwrap_or("");
            let prop_vnotes = format_prop_visual_notes(&desc, &scale, gray, img_prompt, p.get("state_variants"));
            let mut card = json!({
                "id": pid,
                "kind": "prop",
                "name": pname,
                "key": format!("prop_{:03}", idx + 1),
                "summary": trunc(&format!("{desc}（{scale}）"), 480),
                "visualNotes": trunc(&prop_vnotes, 2800),
                "importance": if idx < 8 || is_weapon { "main" } else { "supporting" },
                "confirmed": true,
                "createdAt": ts,
                "updatedAt": ts,
                "source": "ai",
                "ownerName": if owner.is_empty() { "公共场景/多角色交互" } else { &owner },
                "category": if is_weapon { "随身法器/工具" } else { "剧情关键物" },
                "significance": "关键剧情触发与动作外化道具",
                "referenceImages": []
            });
            if is_weapon {
                card["propType"] = json!("weapon");
                valid_weapon_ids.insert(pid.clone());
                if !owner.is_empty() {
                    owner_weapons.entry(owner).or_default().push(pid);
                }
            }
            props_out.push(card);
        }
    }

    let mut scenes_out = Vec::new();
    if let Some(scenes) = styled_assets.get("scene_sheets").and_then(Value::as_array) {
        for (idx, s) in scenes.iter().enumerate() {
            let sid = s.get("asset_id").and_then(Value::as_str).unwrap_or("scene-001");
            let sname = trunc(s.get("name").and_then(Value::as_str).unwrap_or("场景"), 100);
            let ptype = trunc(s.get("place_type").and_then(Value::as_str).unwrap_or("内景"), 40);
            let tod = trunc(s.get("time_of_day").and_then(Value::as_str).unwrap_or("夜晚"), 40);
            let spatial = trunc(s.get("spatial_notes").and_then(Value::as_str).unwrap_or(""), 500);
            let four_view = s.get("four_view_prompt").or_else(|| s.get("prompt")).and_then(Value::as_str).unwrap_or("");
            let reverse = s.get("reverse_angle_prompt").and_then(Value::as_str).unwrap_or("");
            let scene_vnotes = format_scene_visual_notes(&spatial, four_view, reverse, s.get("state_variants"));
            scenes_out.push(json!({
                "id": sid, "kind": "scene", "name": sname, "key": format!("scene_{:03}", idx + 1),
                "summary": trunc(&format!("{sname}（{ptype}·{tod}）"), 400),
                "visualNotes": trunc(&scene_vnotes, 2800),
                "importance": if idx < 6 { "main" } else { "supporting" },
                "confirmed": true, "createdAt": ts, "updatedAt": ts, "source": "ai",
                "placeType": ptype, "timeOfDay": tod, "atmosphere": "电影级戏剧光影层次",
                "spatialNotes": spatial, "referenceImages": []
            }));
        }
    }

    let voice_chars = voice_cast.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut chars_out = Vec::new();
    let mut exported_ids = std::collections::HashSet::new();
    let mut exported_names = std::collections::HashSet::new();
    if let Some(chars) = styled_assets.get("character_sheets").and_then(Value::as_array) {
        for (idx, c) in chars.iter().enumerate() {
            let cid = c.get("asset_id").and_then(Value::as_str).unwrap_or("char-001").to_string();
            let name = c.get("name").and_then(Value::as_str).unwrap_or("角色").trim();
            let cname = trunc(name, 100);
            let role = trunc(c.get("role").and_then(Value::as_str).unwrap_or("核心角色"), 160);
            let appearance = trunc(c.get("appearance").and_then(Value::as_str).unwrap_or(""), 400);
            let wardrobe = trunc(c.get("wardrobe_default").and_then(Value::as_str).unwrap_or("日常常服"), 240);
            let aliases: Vec<String> = c
                .get("aliases")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).take(8).map(|x| trunc(x, 80)).collect())
                .unwrap_or_default();

            let matched_v = find_matching_voice(&voice_chars, &cid, name, &aliases);
            let v_notes = build_voice_notes(matched_v, voice_text);
            let char_vnotes = format_char_visual_notes(&appearance, &wardrobe, c.get("outfit_variants"));
            exported_ids.insert(cid.clone());
            exported_names.insert(name.to_string());

            let mut card = json!({
                "id": cid, "libraryOrder": idx, "kind": "character", "name": cname,
                "key": format!("char_{:03}", idx + 1), "aliases": aliases,
                "summary": trunc(&format!("{role}。{appearance}"), 480),
                "visualNotes": trunc(&char_vnotes, 1600),
                "storyRole": role, "importance": if idx < 4 { "main" } else { "supporting" },
                "confirmed": true, "createdAt": ts, "updatedAt": ts, "source": "ai",
                "identity": role, "ageBand": "青年",
                "gender": if v_notes.contains("女") || role.contains("女主") { "女" } else { "男" },
                "personality": appearance, "wardrobeDefault": wardrobe, "voiceNotes": v_notes,
                "relationships": [], "referenceImages": [], "voiceClips": [], "refmods": [],
                "actions": [{
                    "id": format!("act-{cid}-sig"), "category": "interacting",
                    "name": format!("{cname}·招牌动作").trim(),
                    "prompt": trunc(&format!("{cname}（{wardrobe}）展现标志性动作神态"), 200),
                    "media": [], "createdAt": ts, "updatedAt": ts
                }]
            });

            let mut w_ids: Vec<String> = c
                .get("weapon_ids")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|wid| valid_weapon_ids.contains(*wid))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(extra) = owner_weapons.get(&cname) {
                for wid in extra {
                    if valid_weapon_ids.contains(wid) && !w_ids.contains(wid) {
                        w_ids.push(wid.clone());
                    }
                }
            }
            w_ids.truncate(64);
            if !w_ids.is_empty() {
                card["weaponIds"] = json!(w_ids);
            }

            let reference = matched_v.filter(|_| include_voice_media).and_then(|v| v.get("local_reference_audio"));
            if let Some((reference, (ext, bytes))) = reference.and_then(|entry| read_bound_voice(proj_dir, entry).map(|media| (entry, media))) {
                let mid = format!("media-voice-{cid}");
                let rel_media_path = format!("media/{mid}.{ext}");
                let clip_id = format!("clip-{cid}-ref");
                let transcript = extract_voice_transcript(matched_v, voice_text);
                let mut clip = json!({
                    "id": clip_id, "kind": "timbre", "label": format!("{cname}·参考声纹"),
                    "audioUrl": format!("aicasset-media:{mid}"), "transcript": transcript,
                    "createdAt": ts, "updatedAt": ts
                });
                if let Some(duration) = reference.get("duration_sec").and_then(Value::as_f64).filter(|duration| *duration > 0.0) {
                    clip["durationSec"] = json!(duration);
                }
                card["voiceClips"] = json!([clip]);
                card["primaryVoiceClipId"] = json!(clip_id);
                media_blobs.push(PackedMediaBlob {
                    media_id: mid,
                    rel_media_path: rel_media_path.clone(),
                    archive_rel: format!("assets/{rel_media_path}"),
                    sha256: format!("{:x}", Sha256::digest(&bytes)),
                    bytes,
                });
            }
            chars_out.push(card);
        }
    }
    append_extra_voice_cards(
        proj_dir, &voice_chars, &exported_ids, &exported_names, include_voice_media, ts,
        &mut chars_out, &mut media_blobs, read_bound_voice, voice_text, trunc,
    );
    append_locked_variant_cards(proj_dir, styled_assets, &mut chars_out, &mut scenes_out, ts);
    bind_reference_images_to_assets(proj_dir, &mut chars_out, &mut scenes_out, &mut props_out, &mut media_blobs, ts);

    let mut flat_transfer_assets = Vec::with_capacity(props_out.len() + scenes_out.len() + chars_out.len());
    flat_transfer_assets.extend(props_out.iter().cloned());
    flat_transfer_assets.extend(scenes_out.iter().cloned());
    for ch in &chars_out {
        let mut transfer_ch = ch.clone();
        if let Some(obj) = transfer_ch.as_object_mut() {
            obj.remove("refmods");
        }
        flat_transfer_assets.push(transfer_ch);
    }

    let drama_library = json!({
        "version": 2,
        "lastExtract": {
            "at": ts,
            "scopeNote": format!("NovelWriter Studio 前置制片编译：《{series_title}》"),
            "kinds": ["character", "scene", "prop"]
        },
        "characters": chars_out,
        "scenes": scenes_out,
        "props": props_out
    });

    BuiltDramaAssets {
        drama_library,
        flat_transfer_assets,
        media_blobs,
    }
}

/// 向 `tar` 流写入单个内存条目（设置标准 0644 权限与时间戳）。
pub fn append_tar_bytes<W: std::io::Write>(
    builder: &mut Builder<W>,
    rel_path: &str,
    bytes: &[u8],
) -> AppResult<()> {
    let mut header = Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(now_ms() / 1000);
    header.set_cksum();
    builder
        .append_data(&mut header, rel_path, bytes)
        .map_err(|e| AppError::archive(format!("写入归档条目 '{rel_path}' 失败: {e}")))
}

/// 原子生成 `<slug>.aicassets` 独立创作资产归档包。
pub fn write_aicassets_archive(
    aicassets_path: &Path,
    series_title: &str,
    built: &BuiltDramaAssets,
) -> AppResult<()> {
    let media_manifest: Vec<Value> = built
        .media_blobs
        .iter()
        .map(|m| json!({"id": m.media_id, "kind": media_kind_for_path(&m.rel_media_path), "path": m.rel_media_path, "bytes": m.bytes.len(), "sha256": m.sha256}))
        .collect();
    let tmp = aicassets_path.with_extension("aicassets.tmp");
    {
        let f = File::create(&tmp).map_err(|e| AppError::archive(e.to_string()))?;
        let mut tar_b = Builder::new(GzEncoder::new(f, Compression::default()));
        let manifest = serde_json::to_string_pretty(&json!({
            "format": "ai-canvas-creative-assets",
            "version": 1,
            "exportedAt": now_ms(),
            "name": format!("{series_title}·短剧资产包"),
            "assets": built.flat_transfer_assets,
            "media": media_manifest
        }))
        .map_err(|e| AppError::archive(e.to_string()))?;
        append_tar_bytes(&mut tar_b, "manifest.json", manifest.as_bytes())?;
        for m in &built.media_blobs {
            append_tar_bytes(&mut tar_b, &m.archive_rel, &m.bytes)?;
        }
        tar_b.into_inner().map_err(|e| AppError::archive(e.to_string()))?.finish().map_err(|e| AppError::archive(e.to_string()))?;
    }
    fs::rename(&tmp, aicassets_path).map_err(|e| AppError::io(e.to_string()))
}
