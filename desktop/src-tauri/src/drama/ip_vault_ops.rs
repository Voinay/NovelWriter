//! 全局 IP 资产库扩展操作 —— 从已有小说一键整本导入人物/场景/道具/武器与锁定声纹图，或单角色晋升。

use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::drama::ip_vault::{
    read_profiles, sanitize_id, store_media_bytes, write_profiles, IpMember, IpProfile,
    IpSignatureProp, IpSignatureScene,
};
use crate::novel::storage::{read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{checked_projects_root, resolve_project_dir};

fn copy_ref_image_from_proj(proj_dir: &Path, projects_root: &Path, slug: &str, asset_id: &str) -> Option<String> {
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let cand = proj_dir.join("drama").join("reference_images").join(format!("{asset_id}.{ext}"));
        if safe_source(proj_dir, &cand) {
            if let Ok(bytes) = fs::read(&cand) {
                return store_media_bytes(projects_root, &format!("{slug}_{asset_id}"), &format!("{asset_id}.{ext}"), &bytes).ok();
            }
        }
    }
    None
}

fn copy_voice_from_proj(proj_dir: &Path, projects_root: &Path, slug: &str, cid: &str, voice_cast: Option<&Value>) -> Option<String> {
    if let Some(rel) = voice_cast
        .and_then(|vc| vc.get("characters").and_then(Value::as_array))
        .and_then(|arr| arr.iter().find(|c| c.get("character_id").and_then(Value::as_str) == Some(cid)))
        .and_then(|c| c.pointer("/local_reference_audio/rel_path").and_then(Value::as_str))
    {
        let p = proj_dir.join(rel);
        if safe_source(proj_dir, &p) {
            if let Ok(bytes) = fs::read(&p) {
                let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("voice.wav");
                return store_media_bytes(projects_root, &format!("{slug}_voice_{cid}"), fname, &bytes).ok();
            }
        }
    }
    for fname in [format!("{cid}_ref.wav"), format!("{cid}_ref.mp3"), format!("{cid}_breeze_ref.wav")] {
        let p = proj_dir.join("drama").join("voices").join(&fname);
        if safe_source(proj_dir, &p) {
            if let Ok(bytes) = fs::read(&p) {
                return store_media_bytes(projects_root, &format!("{slug}_voice_{cid}"), &fname, &bytes).ok();
            }
        }
    }
    None
}

/// 将现有小说项目中的单个角色（含锁定图与声纹）一键晋升进全局 IP 资产库。
pub fn promote_character_to_ip(
    workspace_root: &Path,
    slug: &str,
    asset_id: &str,
    target_ip_id: Option<&str>,
) -> AppResult<Vec<IpProfile>> {
    sign(workspace_root, slug, asset_id, target_ip_id, "", "", true, true)
}

/// 以原剧及角色编号去重，保留本色名。署名与手填表演习惯不从剧本推测。
pub fn sign(workspace_root: &Path, slug: &str, asset_id: &str, target_ip_id: Option<&str>,
    stage: &str, performance: &str, image: bool, voice: bool) -> AppResult<Vec<IpProfile>> {
    super::casting::valid_id(asset_id)?;
    let slug = slug.trim();
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    if proj_dir.is_symlink() || proj_dir.join("drama").is_symlink(){return Err(AppError::invalid("不支持链接项目"));}
    let d = proj_dir.join("drama");
    let styled = super::actor_launch::assets(&d)?;
    let has_assets = d.join("styled_assets.json").is_file();
    let (image, voice) = (has_assets && image, has_assets && voice);
    let voices = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let ch = styled.get("character_sheets").and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|c| c.get("asset_id").and_then(Value::as_str) == Some(asset_id)))
        .ok_or_else(|| AppError::not_found("未在当前作品中找到该角色"))?;
    let name = ch.get("name").and_then(Value::as_str).unwrap_or("未命名角色").trim().to_string();
    let appearance = ch.get("appearance").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let role = ch.get("role").and_then(Value::as_str).unwrap_or("主角").trim().to_string();
    let style = styled.get("visual_style_anchor").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let v_prompt = voices.as_ref().and_then(|vc| vc.get("characters").and_then(Value::as_array))
        .and_then(|arr| arr.iter().find(|c| c.get("character_id").and_then(Value::as_str) == Some(asset_id)))
        .and_then(|c| c.get("voice_design_prompt").and_then(Value::as_str)).unwrap_or("").to_string();

    let root = checked_projects_root(workspace_root)?;
    let mut ips = read_profiles(&root)?;
    let now = utc_now_iso();
    if super::casting::read(&d)?.contains_key(asset_id) {
        return Err(AppError::invalid("该角色已有演员，请直接查看演员履历"));
    }
    if let Some(m)=ips.iter().flat_map(|p|&p.members).find(|m| m.source_slug == slug && m.source_role_id == asset_id) {
        if m.name.trim()!=name {return Err(AppError::invalid("原角色编号已改名，请先核对演员档案"));}
        return Ok(ips);
    }
    // 兼容旧版“单角色晋升”同时满足两个旧编号、原名及唯一成员，不能仅按同名合并。
    if let Some(ip)=ips.iter_mut().find(|p|p.id==format!("ip-{slug}-{asset_id}") && p.members.len()==1
        && p.members[0].source_slug.is_empty() && p.members[0].id==format!("mem-{asset_id}") && p.members[0].name==name){
        let m=&mut ip.members[0];
        m.source_slug=slug.into();m.source_role_id=asset_id.into();
        if m.stage_name.is_empty(){m.stage_name=stage.trim().into();}
        if m.performance.is_empty(){m.performance=performance.trim().into();}
        ip.updated_at=now;
        write_profiles(&root,&ips)?;
        return Ok(ips);
    }
    let member = IpMember {
        actor_id: uuid::Uuid::new_v4().to_string(),
        stage_name: stage.trim().to_string(), performance: performance.trim().to_string(),
        source_slug: slug.into(), source_role_id: asset_id.into(),
        id: format!("mem-{}", uuid::Uuid::new_v4()),
        name: name.clone(),
        role,
        appearance,
        ref_image_rel: image.then(|| copy_ref_image_from_proj(&proj_dir, &root, slug, asset_id)).flatten(),
        voice_audio_rel: voice.then(|| copy_voice_from_proj(&proj_dir, &root, slug, asset_id, voices.as_ref())).flatten(),
        voice_prompt: if voice { v_prompt } else { String::new() },
        is_non_human: ch.get("is_object_speaker").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    };
    if let Some(tid) = target_ip_id.map(str::trim).filter(|s| !s.is_empty()) {
        let ip = ips.iter_mut().find(|x| x.id == tid).ok_or_else(|| AppError::not_found("未找到目标 IP"))?;
        ip.members.push(member);
        ip.updated_at = now;
    } else {
        ips.insert(0, IpProfile {
            actor_only: true,
            id: format!("ip-{}", uuid::Uuid::new_v4()),
            name,
            visual_style: style,
            members: vec![member],
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        });
    }
    write_profiles(&root, &ips)?;
    Ok(ips)
}

/// 按整本小说一键沉淀为 IP 资产库档案（可自定义名字，自动收录人物、招牌场景、标志道具/武器、参考图与声纹）。
pub fn import_project_to_ip_vault(
    workspace_root: &Path,
    slug: &str,
    custom_name: Option<&str>,
) -> AppResult<Vec<IpProfile>> {
    let slug = slug.trim();
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| serde_json::json!({}));
    if proj_dir.is_symlink() || proj_dir.join("drama").is_symlink(){return Err(AppError::invalid("不支持链接项目"));}
    let styled = read_json_opt(&proj_dir.join("drama").join("styled_assets.json"))
        .ok_or_else(|| AppError::not_found("当前作品尚未生成角色/场景/道具资产，请先运行场记或编译资产"))?;
    let voices = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let root = checked_projects_root(workspace_root)?;
    let mut ips = read_profiles(&root)?;
    let now = utc_now_iso();

    let name = custom_name.map(str::trim).filter(|s| !s.is_empty())
        .or_else(|| bible.get("series_title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(slug).to_string();
    let style = styled.get("visual_style_anchor").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let world_hook = bible.get("world_rules").or_else(|| bible.get("logline")).and_then(Value::as_str).unwrap_or("").trim().to_string();

    let ip_id = ips.iter().find(|p|p.source_project==slug).map(|p|p.id.clone())
        .unwrap_or_else(||sanitize_id(&format!("ip-{slug}"), "ip"));
    let previous = ips.iter().position(|p|p.id==ip_id);
    if previous.is_some_and(|i| !ips[i].source_project.is_empty() && ips[i].source_project!=slug) {
        return Err(AppError::invalid("其他作品已占用该档案编号，请先从书架收录本作"));
    }
    let cast = super::casting::read(&proj_dir.join("drama"))?;
    let mut members = Vec::new();
    for (idx, ch) in styled.get("character_sheets").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let cid = ch.get("asset_id").and_then(Value::as_str).unwrap_or("").trim();
        let nm = ch.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if nm.is_empty() || cast.contains_key(cid) { continue; }
        // 重收录保留已定妆成员及署名；同一角色已签约到其他班底时不产生第二位演员。
        if let Some(old)=previous.and_then(|i|ips[i].members.iter().find(|m|
            (!cid.is_empty() && m.source_slug==slug && m.source_role_id==cid) ||
            (m.source_slug.is_empty() && m.id==format!("mem-{:02}",idx+1) && m.name==nm))) {
            let mut kept=old.clone();
            kept.source_slug=slug.into();kept.source_role_id=cid.into();
            members.push(kept);
            continue;
        }
        if !cid.is_empty() && ips.iter().any(|p|p.members.iter().any(|m|m.source_slug==slug&&m.source_role_id==cid)){
            continue;
        }
        let v_prompt = voices.as_ref().and_then(|vc| vc.get("characters").and_then(Value::as_array))
            .and_then(|arr| arr.iter().find(|c| c.get("character_id").and_then(Value::as_str) == Some(cid) || c.get("name").and_then(Value::as_str) == Some(nm)))
            .and_then(|c| c.get("voice_design_prompt").and_then(Value::as_str)).unwrap_or("").to_string();
        members.push(IpMember {
            id: format!("mem-{}",uuid::Uuid::new_v4()),
            actor_id: uuid::Uuid::new_v4().to_string(),
            source_slug: slug.into(), source_role_id: cid.into(),
            name: nm.to_string(),
            role: ch.get("role").and_then(Value::as_str).unwrap_or("角色").trim().to_string(),
            appearance: ch.get("appearance").and_then(Value::as_str).unwrap_or("").trim().to_string(),
            ref_image_rel: (!cid.is_empty()).then(|| copy_ref_image_from_proj(&proj_dir, &root, slug, cid)).flatten(),
            alt_ref_image_rel: (!cid.is_empty()).then(|| copy_ref_image_from_proj(&proj_dir, &root, slug, &format!("{cid}__outfit-01"))).flatten(),
            voice_audio_rel: (!cid.is_empty()).then(|| copy_voice_from_proj(&proj_dir, &root, slug, cid, voices.as_ref())).flatten(),
            voice_prompt: v_prompt,
            is_non_human: ch.get("is_object_speaker").and_then(Value::as_bool).unwrap_or(false),
            ..Default::default()
        });
    }
    let mut scenes = Vec::new();
    for (idx, sc) in styled.get("scene_sheets").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let sid = sc.get("asset_id").and_then(Value::as_str).unwrap_or("").trim();
        let nm = sc.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if nm.is_empty() { continue; }
        scenes.push(IpSignatureScene {
            id: format!("scn-{:02}", idx + 1),
            name: nm.to_string(),
            place_type: sc.get("place_type").and_then(Value::as_str).unwrap_or("内景").to_string(),
            time_of_day: sc.get("time_of_day").and_then(Value::as_str).unwrap_or("白天").to_string(),
            spatial_notes: sc.get("spatial_notes").and_then(Value::as_str).unwrap_or("").to_string(),
            ref_image_rel: (!sid.is_empty()).then(|| copy_ref_image_from_proj(&proj_dir, &root, slug, sid)).flatten(),
        });
    }
    let mut props = Vec::new();
    for (idx, pr) in styled.get("prop_sheets").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let pid = pr.get("asset_id").and_then(Value::as_str).unwrap_or("").trim();
        let nm = pr.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if nm.is_empty() { continue; }
        props.push(IpSignatureProp {
            id: format!("sigp-{:02}", idx + 1),
            name: nm.to_string(),
            owner_name: pr.get("owner_name").and_then(Value::as_str).unwrap_or("").to_string(),
            is_weapon: pr.get("is_weapon").and_then(Value::as_bool).unwrap_or(false),
            description: pr.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
            ref_image_rel: (!pid.is_empty()).then(|| copy_ref_image_from_proj(&proj_dir, &root, slug, pid)).flatten(),
        });
    }
    let profile = IpProfile {
        id: ip_id.clone(), source_project: slug.into(),
        name,
        visual_style: style,
        world_hook,
        red_lines: "禁穿越/重生/逆袭/霸总/封建迷信/硬广叫卖".into(),
        members,
        signature_scenes: scenes,
        signature_props: props,
        created_at: now.clone(),
        updated_at: now,
        ..Default::default()
    };
    if let Some(pos)=previous {
        let mut old=ips.remove(pos);
        old.source_project=slug.into();
        for m in profile.members {
            if let Some(existing)=old.members.iter_mut().find(|x|x.actor_id==m.actor_id){*existing=m;}
            else{old.members.push(m);}
        }
        // 原有定妆和班底不被覆盖，补入本次新发现的场景和道具。
        for mut scene in profile.signature_scenes {
            if !old.signature_scenes.iter().any(|s|s.name==scene.name) {
                scene.id=format!("scn-{}",uuid::Uuid::new_v4()); old.signature_scenes.push(scene);
            }
        }
        for mut prop in profile.signature_props {
            if !old.signature_props.iter().any(|p|p.name==prop.name) {
                prop.id=format!("sigp-{}",uuid::Uuid::new_v4()); old.signature_props.push(prop);
            }
        }
        old.updated_at=profile.updated_at;
        ips.insert(0,old);
    } else {ips.insert(0, profile);}
    super::casting::ensure_ids(&mut ips);
    write_profiles(&root, &ips)?;
    Ok(ips)
}

fn safe_source(proj: &Path, file: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(file) else { return false };
    meta.is_file() && meta.len() <= 16*1024*1024 && file.canonicalize().ok().zip(proj.canonicalize().ok())
        .is_some_and(|(f, d)| f.starts_with(d.join("drama/reference_images")) || f.starts_with(d.join("drama/voices")))
}
