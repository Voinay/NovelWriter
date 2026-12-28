//! IP 独立故事模式的资产预填与周边概念企划（自动锁定人物/招牌场景/标志武器道具/主角商品/参考声纹）。

use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::drama::ip_vault::{
    list_ip_profiles, media_file_path, save_ip_profile, IpHeroProduct, IpMember, IpProfile,
    IpSignatureProp, IpSignatureScene,
};
use crate::novel::llm::LLMClient;
use crate::response::{AppError, AppResult};

fn copy_ip_media(projects_root: &Path, rel: Option<&str>, dst_dir: &Path, stem: &str, rel_prefix: &str) -> Option<(String, String, u64)> {
    let rel_str = rel?;
    let src = media_file_path(projects_root, rel_str)?;
    let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("png").to_ascii_lowercase();
    let _ = fs::create_dir_all(dst_dir);
    let fname = format!("{stem}.{ext}");
    let dst = dst_dir.join(&fname);
    let bytes = fs::copy(&src, &dst).ok()?;
    Some((fname.clone(), format!("{rel_prefix}/{fname}"), bytes))
}

fn is_mouthless_object_member(m: &IpMember) -> bool {
    if !m.is_non_human { return false; }
    let blob = format!("{} {} {}", m.role, m.appearance, m.ability_or_trait);
    ["家具", "器物", "机械", "发条", "黄铜", "水母", "玻璃", "石碑", "终端", "雕像", "无嘴", "物件"]
        .iter()
        .any(|k| blob.contains(k))
}

fn audio_mime(fname: &str) -> &'static str {
    if fname.ends_with(".mp3") { "audio/mpeg" } else if fname.ends_with(".m4a") { "audio/mp4" } else { "audio/wav" }
}

/// 校验所选成员、场景、道具与商品 ID 均存在于当前 IP，拒绝过期编号静默消失；同时检出缺失媒体路径。
pub(crate) fn validate_ip_selection(
    projects_root: &Path,
    ip: &IpProfile,
    member_ids: &[String],
    scene_ids: &[String],
    prop_ids: &[String],
    product_ids: &[String],
) -> AppResult<Vec<String>> {
    for id in member_ids {
        if !ip.members.iter().any(|m| &m.id == id) {
            return Err(AppError::invalid(format!("所选演员编号「{id}」已过期或不存在，请刷新班底")));
        }
    }
    for id in scene_ids {
        if !ip.signature_scenes.iter().any(|s| &s.id == id) {
            return Err(AppError::invalid(format!("所选招牌场景编号「{id}」已过期或不存在，请刷新 IP 素材")));
        }
    }
    for id in prop_ids {
        if !ip.signature_props.iter().any(|p| &p.id == id) {
            return Err(AppError::invalid(format!("所选标志道具编号「{id}」已过期或不存在，请刷新 IP 素材")));
        }
    }
    for id in product_ids {
        if !ip.hero_products.iter().any(|p| &p.id == id) {
            return Err(AppError::invalid(format!("所选商品/周边编号「{id}」已过期或不存在，请刷新 IP 素材")));
        }
    }
    let mut missing = Vec::new();
    let check_ref = |label: &str, rel: Option<&str>, out: &mut Vec<String>| {
        if let Some(r) = rel.map(str::trim).filter(|s| !s.is_empty()) {
            if media_file_path(projects_root, r).is_none() {
                out.push(format!("{label} 缺失媒体文件：{r}"));
            }
        }
    };
    for m in ip.members.iter().filter(|m| member_ids.is_empty() || member_ids.contains(&m.id)) {
        check_ref(&format!("演员「{}」参考图", m.name), m.ref_image_rel.as_deref(), &mut missing);
        check_ref(&format!("演员「{}」声纹", m.name), m.voice_audio_rel.as_deref(), &mut missing);
    }
    for s in ip.signature_scenes.iter().filter(|s| scene_ids.contains(&s.id)) {
        check_ref(&format!("场景「{}」", s.name), s.ref_image_rel.as_deref(), &mut missing);
    }
    for p in ip.signature_props.iter().filter(|p| prop_ids.contains(&p.id)) {
        check_ref(&format!("道具「{}」", p.name), p.ref_image_rel.as_deref(), &mut missing);
    }
    for p in ip.hero_products.iter().filter(|p| product_ids.contains(&p.id)) {
        check_ref(&format!("商品「{}」", p.name), p.ref_image_rel.as_deref(), &mut missing);
    }
    Ok(missing)
}

/// 将所选 IP 成员、招牌场景、标志武器道具、主角商品与锁定参考图/声纹预填至项目资产库。
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_seeded_assets(
    projects_root: &Path,
    proj_dir: &Path,
    ip: &IpProfile,
    members: &[&IpMember],
    scenes: &[&IpSignatureScene],
    sig_props: &[&IpSignatureProp],
    products: &[&IpHeroProduct],
    style_mode: &str,
    switch_trigger: &str,
    roles: &std::collections::BTreeMap<String,String>,
) -> (Value, Value) {
    let ref_dir = proj_dir.join("drama").join("reference_images");
    let voice_dir = proj_dir.join("drama").join("voices");
    let has_alt = !ip.alt_visual_style.trim().is_empty();
    let use_alt_only = style_mode == "alt" && has_alt;
    let is_hybrid = style_mode == "hybrid" && has_alt;
    let active_style = if use_alt_only { ip.alt_visual_style.as_str() } else { ip.visual_style.as_str() };

    let mut char_sheets = Vec::new();
    let mut voice_chars = Vec::new();
    for (idx, m) in members.iter().enumerate() {
        let cid = format!("char-{:03}", idx + 1);
        let chosen_ref = if use_alt_only { m.alt_ref_image_rel.as_deref().or(m.ref_image_rel.as_deref()) } else { m.ref_image_rel.as_deref() };
        let copied = if roles.contains_key(&m.id) { None } else {
            copy_ip_media(projects_root, chosen_ref, &ref_dir, &cid, "drama/reference_images").map(|x| x.1)
        };
        let sheet_prompt = if m.is_non_human {
            format!("1:1 正面与斜侧多角度设定图，#808080 中性灰棚拍背景，{}，{}。视觉风格：{}", m.name, m.appearance, active_style)
        } else {
            format!("整幅4:5竖版画布严格仅由上二下三共5个独立人物格满铺，突出高辨识度商业 IP 主角骨相、优越头身比与高衣品视觉锤：{}，{}。视觉风格：{}", m.name, m.appearance, active_style)
        };
        let mut outfit_variants = Vec::new();
        if is_hybrid {
            let var_id = format!("{cid}__outfit-01");
            let alt_copied = copy_ip_media(projects_root, m.alt_ref_image_rel.as_deref(), &ref_dir, &var_id, "drama/reference_images").map(|x| x.1);
            outfit_variants.push(json!({
                "asset_id": var_id, "variant_name": "二次元3D形态", "label": "二次元3D形态",
                "outfit_prompt": format!("{}；保留角色核心发型、服装与标志性视觉锤：{}", ip.alt_visual_style, m.appearance),
                "locked_ref_rel": alt_copied,
            }));
        }
        char_sheets.push(json!({
            "asset_id": cid, "name": m.name, "role": m.role, "appearance": m.appearance,
            "wardrobe_default": m.appearance, "primary_sheet_prompt": sheet_prompt,
            "is_object_speaker": is_mouthless_object_member(m), "locked_ref_rel": copied,
            "outfit_variants": outfit_variants,
        }));
        let voice_audio = copy_ip_media(projects_root, m.voice_audio_rel.as_deref(), &voice_dir, &format!("{cid}_ref"), "drama/voices");
        let has_voice_ref = m.voice_audio_rel.as_deref().is_some_and(|s| !s.trim().is_empty());
        let voice_file_present = voice_audio.is_some();
        let has_custom_voice = m.voice_id.as_deref().is_some_and(|s| !s.trim().is_empty());
        let voice_lock_state = if voice_file_present || has_custom_voice {
            "locked_audio"
        } else if has_voice_ref {
            "missing_media"
        } else if !m.voice_prompt.trim().is_empty() {
            "prompt_only"
        } else {
            "unlocked"
        };
        let mut vc = json!({
            "character_id": cid, "name": m.name, "role": m.role,
            "ip_locked": voice_file_present || has_custom_voice,
            "voice_file_present": voice_file_present,
            "voice_lock_state": voice_lock_state,
            "dialect_tag": "中文·普通话", "language_or_dialect": "中文·普通话",
            "voice_design_prompt": if m.voice_prompt.trim().is_empty() {
                format!("贴合{}（{}）性格的自然口语声线，{}。", m.name, m.role, m.personality)
            } else { m.voice_prompt.clone() },
            "custom_voice_id": m.voice_id,
        });
        if let Some((fname, rel, size)) = voice_audio {
            vc["local_reference_audio"] = json!({ "file_name": fname, "rel_path": rel, "mime_type": audio_mime(&fname), "size_bytes": size });
        }
        voice_chars.push(vc);
    }

    let mut scene_sheets = Vec::new();
    for (idx, sc) in scenes.iter().enumerate() {
        let sid = format!("scene-{:03}", idx + 1);
        let copied = copy_ip_media(projects_root, sc.ref_image_rel.as_deref(), &ref_dir, &sid, "drama/reference_images").map(|x| x.1);
        scene_sheets.push(json!({
            "asset_id": sid, "name": sc.name, "place_type": sc.place_type, "time_of_day": sc.time_of_day,
            "spatial_notes": sc.spatial_notes, "aspect_ratio": "16:9", "locked_ref_rel": copied,
            "four_view_prompt": format!("16:9四宫格空场场景母版设定图，风格：{active_style}。场景：{}（{}·{}）。空间陈设：{}。", sc.name, sc.place_type, sc.time_of_day, sc.spatial_notes),
            "state_variants": [],
        }));
    }

    let mut prop_sheets = Vec::new();
    for sp in sig_props {
        let pid = format!("prop-{:03}", prop_sheets.len() + 1);
        let copied = copy_ip_media(projects_root, sp.ref_image_rel.as_deref(), &ref_dir, &pid, "drama/reference_images").map(|x| x.1);
        prop_sheets.push(json!({
            "asset_id": pid, "name": sp.name, "owner_name": sp.owner_name, "is_weapon": sp.is_weapon,
            "description": sp.description, "placement": "portable", "is_recurring": true, "importance": "main",
            "image_generation_prompt": format!("1:1 单件独立道具设定图，#808080 中性灰无缝背景，{}：{}。视觉风格：{active_style}", sp.name, sp.description),
            "locked_ref_rel": copied, "state_variants": [],
        }));
    }
    for p in products {
        let pid = format!("prop-{:03}", prop_sheets.len() + 1);
        let copied = copy_ip_media(projects_root, p.ref_image_rel.as_deref(), &ref_dir, &pid, "drama/reference_images").map(|x| x.1);
        let prompt = if p.visual_prompt.trim().is_empty() {
            format!("1:1 商业棚拍三视图，#808080 中性灰无缝背景，{}：{}。材质清晰、轮廓精准防变形。", p.name, p.description)
        } else { p.visual_prompt.clone() };
        prop_sheets.push(json!({
            "asset_id": pid, "name": p.name, "description": p.description, "placement": "portable",
            "is_hero_product": true, "is_recurring": true, "importance": "main",
            "image_generation_prompt": prompt, "locked_ref_rel": copied, "state_variants": [],
        }));
    }

    let styled = json!({
        "schema_version": "nw-styled-assets/2.0",
        "visual_style_anchor": active_style,
        "alt_visual_style": if is_hybrid { ip.alt_visual_style.as_str() } else { "" },
        "style_switch_trigger": if is_hybrid { switch_trigger } else { "" },
        "ip_id": ip.id,
        "visual_style_mode": if is_hybrid { "hybrid" } else if use_alt_only { "alt" } else { "primary" },
        "character_sheets": char_sheets,
        "scene_sheets": scene_sheets,
        "prop_sheets": prop_sheets,
    });
    let voices = json!({ "schema_version": "nw-voice-cast/2.0", "characters": voice_chars });
    (styled, voices)
}

/// 为指定 IP 生成一条轻量周边概念企划（含 `#808080` 三视图参考 Prompt）并自动入库。
pub async fn generate_ip_merch_concept(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    ip_id: &str,
    idea_hint: &str,
) -> AppResult<Vec<IpProfile>> {
    let ips = list_ip_profiles(workspace_root)?;
    let mut ip = ips.into_iter().find(|x| x.id == ip_id).ok_or_else(|| AppError::not_found("未找到该 IP 档案"))?;
    let client = LLMClient::new(workspace_root, None).with_progress(app, ip_id, "ip_merch", 45);
    let sys = "你是资深潮玩与个人 IP 周边企划总监（擅长亚克力立牌、吧唧、挂件、毛绒、小夜灯等低起订量柔性供应链爆品）。严格输出单个 JSON Object：{\"name\": str, \"description\": str, \"emotional_hook\": str, \"visual_prompt\": str, \"source_note\": str}。visual_prompt 必须采用 #808080 中性灰无缝棚拍三视图格式，可直接生图。";
    let user = format!(
        "【IP 档案】：{}（{}）\n【视觉风格】：{}\n【性格反差】：{}\n【成员】：{}\n【企划方向提示】：{}",
        ip.name, ip.english_name, ip.visual_style, ip.personality_contrast,
        ip.members.iter().map(|m| format!("{}({})", m.name, m.role)).collect::<Vec<_>>().join("、"),
        if idea_hint.trim().is_empty() { "结合 IP 最强视觉记忆点设计一款适合 1 件起印代发或毛绒打样的爆款轻周边" } else { idea_hint.trim() }
    );
    let out = client.call_json("fast", "ip_merch_concept", sys, &user, Some(1600)).await?;
    let next_idx = ip.hero_products.len() + 1;
    ip.hero_products.push(IpHeroProduct {
        id: format!("prod-{next_idx:02}"),
        name: out.get("name").and_then(Value::as_str).unwrap_or("IP 精选周边").trim().to_string(),
        kind: "merch_concept".into(),
        description: out.get("description").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        emotional_hook: out.get("emotional_hook").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        visual_prompt: out.get("visual_prompt").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        ref_image_rel: None,
        source_note: out.get("source_note").and_then(Value::as_str).unwrap_or("建议先用故事测款，评论区有需求再走柔性 POD 1件代发").trim().to_string(),
    });
    save_ip_profile(workspace_root, ip)
}
