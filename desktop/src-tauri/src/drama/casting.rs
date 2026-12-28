//! 演员身份与本剧角色分离。冻结署名只供制片人使用，编译端仅消费本剧角色与表演提示。
use super::ip_vault::{media_file_path, IpMember, IpProfile};
use crate::{
    novel::storage::atomic_write_json,
    response::{AppError, AppResult},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub(super) fn valid_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.len() > 150 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
        return Err(AppError::invalid("无效的资产编号"));
    }
    Ok(())
}

pub(super) fn ensure_ids(ips: &mut [IpProfile]) {
    for ip in ips {
        for m in &mut ip.members {
            if m.actor_id.is_empty() {
                m.actor_id = format!("legacy-{:x}", Sha256::digest(format!("{}\0{}\0{}", ip.id, ip.created_at, m.id)));
            }
        }
    }
}

pub(super) fn prepare_save(ip: &mut IpProfile, ips: &[IpProfile]) -> AppResult<()> {
    let old = ips.iter().find(|x| x.id == ip.id);
    let mut keys = HashSet::new();
    for m in &mut ip.members {
        if m.id.is_empty() {
            m.id = format!("mem-{}", uuid::Uuid::new_v4());
        }
        valid_id(&m.id)?;
        if !keys.insert(m.id.clone()) {
            return Err(AppError::invalid("成员编号重复，请重新添加成员"));
        }
        if let Some(prev) = old.and_then(|p| p.members.iter().find(|p| p.id == m.id)) {
            if !m.actor_id.is_empty() && prev.actor_id != m.actor_id {
                return Err(AppError::invalid("演员已变更，请刷新"));
            }
            m.actor_id = prev.actor_id.clone();
            m.source_slug = prev.source_slug.clone();
            m.source_role_id = prev.source_role_id.clone();
        } else {
            m.actor_id = uuid::Uuid::new_v4().to_string();
            m.source_slug.clear();
            m.source_role_id.clear();
        }
        m.stage_name = m.stage_name.trim().to_string();
    }
    Ok(())
}

pub(super) fn credit(m: &IpMember) -> &str {
    if m.stage_name.trim().is_empty() {
        &m.name
    } else {
        m.stage_name.trim()
    }
}

/// 仅作为制作信息存储在 casting.json，禁止整体传给生成模型。
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Booking {
    pub actor_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_id: Option<String>,
    pub stage_name: String,
    pub role_name: String,
    pub performance: String,
    pub non_human: bool,
    pub mode: String,
    pub portrait: Option<String>,
    pub voice: String,
    pub revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait_authorized: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_authorized: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_authorized: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub revoked: bool,
}
pub(super) type Cast = BTreeMap<String, Booking>;

fn booking(m: &IpMember, name: &str, mode: &str) -> Booking {
    Booking {
        actor_id: m.actor_id.clone(),
        stage_name: credit(m).to_string(),
        role_name: name.into(),
        performance: m.performance.clone(),
        non_human: m.is_non_human,
        mode: mode.into(),
        revision: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    }
}

pub(crate) fn read(d: &Path) -> AppResult<Cast> {
    let f = d.join("casting.json");
    if !f.try_exists().map_err(io)? {
        return Ok(Cast::new());
    }
    if !fs::symlink_metadata(&f).map_err(io)?.is_file() {
        return Err(AppError::invalid("选角文件无效"));
    }
    serde_json::from_slice(&fs::read(f).map_err(io)?).map_err(|_| AppError::invalid("选角表损坏，已保留原文件"))
}
pub(super) fn io(e: std::io::Error) -> AppError {
    AppError::io(e.to_string())
}
pub(super) fn folder(base: &Path, name: &str) -> AppResult<PathBuf> {
    let p = base.join(name);
    if !p.exists() {
        fs::create_dir(&p).map_err(io)?;
    }
    if !fs::symlink_metadata(&p).map_err(io)?.is_dir() {
        return Err(AppError::invalid("非法素材目录"));
    }
    Ok(p)
}
pub(super) fn save_initial(
    root: &Path,
    d: &Path,
    members: &[&IpMember],
    styled: &Value,
    roles: &BTreeMap<String, String>,
) -> AppResult<()> {
    let mut cast = Cast::new();
    for (i, m) in members.iter().enumerate() {
        let row = &styled["character_sheets"][i];
        let mode = if roles.contains_key(&m.id) { "role" } else { "self" };
        let mut b = booking(m, row["name"].as_str().unwrap_or_default(), mode);
        if mode == "role" {
            freeze_portrait(root, d, m, &mut b)?;
        }
        cast.insert(row["asset_id"].as_str().unwrap_or_default().to_string(), b);
    }
    atomic_write_json(&d.join("casting.json"), &json!(cast))
}

/// 在新戏中按出演者逐人投影：仅清除改演新角成员的旧戏生平与特征；
/// 仅当全部参演成员均改演新角且未保留原世界场景/道具时，才剥离原 IP 世界设定。
pub(crate) fn project_cast_for_selection(
    ip: &mut IpProfile,
    selected_member_ids: &[String],
    roles: &BTreeMap<String, String>,
    keep_world: bool,
) -> AppResult<()> {
    if roles.is_empty() {
        return Ok(());
    }
    for (id, name) in roles {
        let m = ip.members.iter_mut().find(|m| &m.id == id).ok_or_else(|| AppError::invalid("所选演员不存在"))?;
        if name.trim().is_empty() {
            return Err(AppError::invalid("请填写本剧角色名"));
        }
        m.name = name.trim().into();
        m.english_name.clear();
        m.role = "按本剧设定出演".into();
        m.personality.clear();
        m.catchphrase.clear();
        m.ability_or_trait.clear();
        m.appearance.clear();
        m.voice_prompt.clear();
        m.alt_ref_image_rel = None;
    }
    let active_ids: Vec<&str> = if selected_member_ids.is_empty() {
        ip.members.iter().map(|m| m.id.as_str()).collect()
    } else {
        selected_member_ids.iter().map(String::as_str).collect()
    };
    let all_recast = !active_ids.is_empty() && active_ids.iter().all(|id| roles.contains_key(*id));
    if all_recast && !keep_world {
        ip.name = "新剧".into();
        ip.english_name.clear();
        ip.tagline.clear();
        ip.world_hook.clear();
        ip.personality_contrast.clear();
        ip.catchphrase.clear();
        ip.red_lines.clear();
        ip.signature_props.clear();
        ip.signature_scenes.clear();
        ip.style_switch_trigger.clear();
        ip.alt_visual_style.clear();
    }
    Ok(())
}

/// 兼容旧测试调用入口：按 `ip.members` 全体成员判定是否全员改演新角。
#[cfg(test)]
pub(super) fn project_cast(ip: &mut IpProfile, roles: &BTreeMap<String, String>) -> AppResult<()> {
    project_cast_for_selection(ip, &[], roles, false)
}

/// 编剧、导演使用同一份表演提示，按角色校验，避免资产重新编号后串人。
pub(super) fn directions(proj: &Path, styled: &Value) -> AppResult<String> {
    let mut out = String::new();
    for (id, b) in read(&proj.join("drama"))? {
        if b.performance.trim().is_empty() {
            continue;
        }
        let ok = styled["character_sheets"]
            .as_array()
            .is_some_and(|a| a.iter().any(|r| r["asset_id"] == id && r["name"] == b.role_name));
        if !ok {
            return Err(AppError::invalid(format!("{} 的角色卡已变，请复核选角", b.role_name)));
        }
        out.push_str(&format!("\n{}可选表演细节（仅在符合本场动机时采用一次）：{}", b.role_name, b.performance));
    }
    Ok(out)
}

/// 明确选择沿用本剧或采用演员声纹。母版图只封存为参考，不直接替换本剧锁图。
pub(super) fn assign(root: &Path, d: &Path, cid: &str, role: &str, m: &IpMember, voice: &str, double_role:bool, expected: &str) -> AppResult<()> {
    valid_id(cid)?;
    let mut cast = read(d)?;
    if cast.get(cid).map_or("", |b| b.revision.as_str()) != expected {
        return Err(AppError::invalid("选角已改变，请刷新"));
    }
    let slug = d.parent().and_then(Path::file_name).and_then(|v|v.to_str()).unwrap_or("");
    if !m.source_slug.is_empty() && m.source_slug == slug && m.source_role_id != cid {
        return Err(AppError::invalid("这是本剧原有演员，请回到原角色，不能重复分配"));
    }
    if !double_role && cast.iter().any(|(key,b)| key != cid && b.actor_id == m.actor_id) {
        return Err(AppError::invalid("演员已在本剧饰演其他角色，请先核对选角"));
    }
    let mut b = booking(m, role, "role");
    let mut media = None;
    freeze_portrait(root, d, m, &mut b)?;
    let file = d.join("voice_casting.json");
    if voice == "actor" {
        let src = m
            .voice_audio_rel
            .as_ref()
            .and_then(|r| media_file_path(root, r))
            .ok_or_else(|| AppError::invalid("该演员未锁声纹，请选择沿用本剧声音"))?;
        let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("");
        let mime = match ext {
            "wav" => "audio/wav",
            "mp3" => "audio/mpeg",
            "m4a" => "audio/mp4",
            _ => return Err(AppError::invalid("声纹文件格式错误")),
        };
        if !fs::symlink_metadata(&file).map_err(io)?.is_file() {
            return Err(AppError::invalid("本剧声音文件无效"));
        }
        let mut v: Value = serde_json::from_slice(&fs::read(&file).map_err(io)?).map_err(|_| AppError::invalid("声音表损坏"))?;
        let c = v["characters"]
            .as_array_mut()
            .and_then(|a| a.iter_mut().find(|c| c["character_id"] == cid && c["name"] == role))
            .ok_or_else(|| AppError::invalid("请先建立对应的声音卡"))?;
        let name = format!("{cid}_cast_{}.{ext}", b.revision);
        let size = fs::copy(src, folder(d, "voices")?.join(&name)).map_err(io)?;
        c["local_reference_audio"] =
            json!({"file_name":name,"rel_path":format!("drama/voices/{name}"),"mime_type":mime,"size_bytes":size});
        c["custom_voice_id"] = json!(m.voice_id);
        c["ip_locked"] = json!(true);
        media = Some(v);
    } else if voice != "keep" {
        return Err(AppError::invalid("请确认声音选择"));
    }
    b.voice = voice.into();
    let prev = json!(cast);
    cast.insert(cid.into(), b);
    atomic_write_json(&d.join("casting.json"), &json!(cast))?;
    if let Some(v) = media.as_ref() {
        if let Err(e) = atomic_write_json(&file, v) {
            atomic_write_json(&d.join("casting.json"), &prev)?;
            return Err(e);
        }
    }
    Ok(())
}

fn freeze_portrait(root: &Path, d: &Path, m: &IpMember, b: &mut Booking) -> AppResult<()> {
    if let Some(rel) = &m.ref_image_rel {
        let src = media_file_path(root, rel).ok_or_else(|| AppError::invalid("演员参考图缺失"))?;
        let dir = folder(d, "casting_refs")?;
        let file = format!("{}.{}", b.revision, src.extension().unwrap_or_default().to_string_lossy());
        fs::copy(src, dir.join(&file)).map_err(io)?;
        b.portrait = Some(file);
    }
    Ok(())
}
