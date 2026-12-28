//! 全局「IP 资产库（IP Vault）」持久化与跨项目资产复用管理。
//!
//! 按「IP 资产库 → 小说/IP宇宙（可自定义名）→ 人物 / 招牌场景 / 标志武器道具 / 主角商品」四层组织：
//! 1. 档案存放于 `projects/.ip_vault.json`，参考图与锁定参考声纹存放于 `projects/.ip_vault_media/`；
//! 2. 支持直接上传主图、二次元 3D 切换图、参考声纹音频（`.wav`/`.mp3`/`.m4a`）与实物商品图；
//! 3. 配合 `ip_vault_ops` 支持从现有小说一键整本收录或单角色晋升。

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::checked_projects_root;

pub use crate::drama::ip_vault_ops::{import_project_to_ip_vault, promote_character_to_ip};

const REGISTRY: &str = ".ip_vault.json";
const MEDIA_DIR: &str = ".ip_vault_media";
const MAX_MEDIA_BYTES: usize = 16 * 1024 * 1024;

/// 常驻 IP 下的单个固定成员（主角 / 家庭成员 / 伴生奇异存在）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct IpMember {
    /// 永久身份只用于选角和署名。本色角色名仍由 name 表示。
    pub actor_id: String,
    pub stage_name: String,
    pub performance: String,
    pub source_slug: String,
    pub source_role_id: String,
    pub id: String,
    pub name: String,
    pub english_name: String,
    pub role: String,
    pub appearance: String,
    pub personality: String,
    pub catchphrase: String,
    pub ability_or_trait: String,
    pub ref_image_rel: Option<String>,
    /// 可选第二画风参考图（如二次元 3D 番剧版）。
    pub alt_ref_image_rel: Option<String>,
    /// 锁定参考声纹音频（`.ip_vault_media/...wav|mp3|m4a`，跨集直挂终结抽卡）。
    pub voice_audio_rel: Option<String>,
    pub voice_id: Option<String>,
    pub voice_prompt: String,
    pub is_non_human: bool,
}

/// 常驻 IP 下的招牌常驻场景（如老港口玻璃木屋、皮可阳光小屋）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct IpSignatureScene {
    pub id: String,
    pub name: String,
    pub place_type: String,
    pub time_of_day: String,
    pub spatial_notes: String,
    pub ref_image_rel: Option<String>,
}

/// 常驻 IP 下的标志武器 / 随身专属道具。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct IpSignatureProp {
    pub id: String,
    pub name: String,
    pub owner_name: String,
    pub is_weapon: bool,
    pub description: String,
    pub ref_image_rel: Option<String>,
}

/// 常驻 IP 下的主角实物商品或衍生周边条目。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct IpHeroProduct {
    pub id: String,
    pub name: String,
    /// `"uploaded_product"`（用户上传真实商品/选品图）| `"merch_concept"`（周边企划概念）
    pub kind: String,
    pub description: String,
    pub emotional_hook: String,
    pub visual_prompt: String,
    pub ref_image_rel: Option<String>,
    pub source_note: String,
}

/// 单个常驻小说/IP 宇宙档案（支持按需勾选人物/场景/道具/商品开 N 个独立故事或商业短片）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct IpProfile {
    /// 用户主动收录的作品。独立演员和使用此 IP 的作品均不自动入库。
    pub source_project: String,
    pub actor_only: bool,
    pub id: String,
    pub name: String,
    pub english_name: String,
    pub tagline: String,
    pub visual_style: String,
    pub alt_visual_style: String,
    pub style_switch_trigger: String,
    pub world_hook: String,
    pub personality_contrast: String,
    pub catchphrase: String,
    pub red_lines: String,
    pub members: Vec<IpMember>,
    pub signature_scenes: Vec<IpSignatureScene>,
    pub signature_props: Vec<IpSignatureProp>,
    pub hero_products: Vec<IpHeroProduct>,
    pub created_at: String,
    pub updated_at: String,
}

fn plain(path: &Path, directory: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    if directory { meta.is_dir() } else { meta.is_file() }
}

pub(crate) fn sanitize_id(raw: &str, prefix: &str) -> String {
    let clean: String = raw.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' }).collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        format!("{prefix}-{ts}")
    } else { trimmed.chars().take(48).collect() }
}

fn detect_media_ext(bytes: &[u8], file_name: &str, audio_only: bool) -> AppResult<(&'static str, &'static str)> {
    let ext = Path::new(file_name).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if audio_only {
        if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" { return Ok(("wav", "audio/wav")); }
        if bytes.starts_with(b"ID3") || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0) { return Ok(("mp3", "audio/mpeg")); }
        return match ext.as_str() {
            "wav" => Ok(("wav", "audio/wav")), "mp3" => Ok(("mp3", "audio/mpeg")), "m4a" => Ok(("m4a", "audio/mp4")),
            _ => Err(AppError::invalid("参考声纹仅支持 WAV / MP3 / M4A 音频文件")),
        };
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { return Ok(("png", "image/png")); }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { return Ok(("jpg", "image/jpeg")); }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { return Ok(("webp", "image/webp")); }
    match ext.as_str() {
        "png" => Ok(("png", "image/png")), "jpg" | "jpeg" => Ok(("jpg", "image/jpeg")), "webp" => Ok(("webp", "image/webp")),
        _ => Err(AppError::invalid("参考图仅支持 PNG / JPG / WEBP 图片文件")),
    }
}

/// 校验并解析 `.ip_vault_media/` 下的安全媒体绝对路径。
pub(crate) fn media_file_path(projects_root: &Path, rel: &str) -> Option<PathBuf> {
    let name = rel.strip_prefix(".ip_vault_media/")?;
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) { return None; }
    let dir = projects_root.join(MEDIA_DIR);
    let file = dir.join(name);
    (plain(&dir, true) && plain(&file, false)).then_some(file)
}

pub(crate) fn read_profiles(projects_root: &Path) -> AppResult<Vec<IpProfile>> {
    let path = projects_root.join(REGISTRY);
    if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) { return Ok(Vec::new()); }
    if !plain(&path, false) { return Err(AppError::io("IP 资产库文件不可读")); }
    #[derive(Deserialize)]
    struct Store { ips: Vec<IpProfile> }
    let raw = fs::read_to_string(&path).map_err(|e| AppError::io(e.to_string()))?;
    serde_json::from_str::<Store>(&raw).map(|mut s| {
        for p in &mut s.ips {
            // 旧版整本导入同时具有固定编号和可核对的角色出处，手建 IP 不靠标题推断。
            if p.source_project.is_empty() && !p.actor_only {
                if let Some(m)=p.members.iter().find(|m| !m.source_slug.is_empty()
                    && p.id == format!("ip-{}", m.source_slug) && !m.source_role_id.is_empty()) {
                    p.source_project=m.source_slug.clone();
                }
            }
        }
        super::casting::ensure_ids(&mut s.ips);
        s.ips
    }).map_err(|_| AppError::io("IP 资产库 JSON 格式损坏，已保留原文件"))
}

pub(crate) fn write_profiles(projects_root: &Path, ips: &[IpProfile]) -> AppResult<()> {
    let mut rows = ips.to_vec();
    super::casting::ensure_ids(&mut rows);
    atomic_write_json(&projects_root.join(REGISTRY), &json!({ "schema_version": "1.2", "ips": rows }))
}

/// 读取全局全部常驻 IP 档案。
pub fn list_ip_profiles(workspace_root: &Path) -> AppResult<Vec<IpProfile>> {
    read_profiles(&checked_projects_root(workspace_root)?)
}

/// 保存（新增或更新）单个常驻 IP 档案。
pub fn save_ip_profile(workspace_root: &Path, mut input: IpProfile) -> AppResult<Vec<IpProfile>> {
    if input.name.trim().is_empty() { return Err(AppError::invalid("请填写 IP / 小说宇宙名称")); }
    let root = checked_projects_root(workspace_root)?;
    let mut ips = read_profiles(&root)?;
    let now = utc_now_iso();
    input.id = if input.id.is_empty() { format!("ip-{}", uuid::Uuid::new_v4()) } else { sanitize_id(&input.id, "ip") };
    if ips.iter().any(|p|p.id==input.id && !input.updated_at.is_empty() && p.updated_at!=input.updated_at){
        return Err(AppError::invalid("IP 档案已更新，请重新打开后再编辑"));
    }
    let old = ips.iter().find(|p| p.id == input.id);
    input.source_project = old.map(|p| p.source_project.clone()).unwrap_or_default();
    if let Some(p) = old { input.actor_only = p.actor_only; }
    super::casting::prepare_save(&mut input, &ips)?;
    for (i, m) in input.members.iter_mut().enumerate() { if m.id.trim().is_empty() { m.id = format!("mem-{:02}", i + 1); } }
    for (i, s) in input.signature_scenes.iter_mut().enumerate() { if s.id.trim().is_empty() { s.id = format!("scn-{:02}", i + 1); } }
    for (i, p) in input.signature_props.iter_mut().enumerate() { if p.id.trim().is_empty() { p.id = format!("sigp-{:02}", i + 1); } }
    for (i, p) in input.hero_products.iter_mut().enumerate() {
        if p.id.trim().is_empty() { p.id = format!("prod-{:02}", i + 1); }
        if p.kind.trim().is_empty() { p.kind = "uploaded_product".into(); }
    }
    input.updated_at = now.clone();
    if let Some(pos) = ips.iter().position(|x| x.id == input.id) {
        if input.created_at.is_empty() { input.created_at = ips[pos].created_at.clone(); }
        ips[pos] = input;
    } else {
        input.created_at = now;
        ips.insert(0, input);
    }
    write_profiles(&root, &ips)?;
    Ok(ips)
}

/// 删除指定常驻 IP 档案。
pub fn delete_ip_profile(workspace_root: &Path, ip_id: &str) -> AppResult<Vec<IpProfile>> {
    let root = checked_projects_root(workspace_root)?;
    let mut ips = read_profiles(&root)?;
    let before = ips.len();
    ips.retain(|x| x.id != ip_id);
    if ips.len() == before { return Err(AppError::not_found("未找到该 IP 档案")); }
    write_profiles(&root, &ips)?;
    Ok(ips)
}

pub(crate) fn store_media_bytes(projects_root: &Path, stem: &str, file_name: &str, bytes: &[u8]) -> AppResult<String> {
    if bytes.is_empty() || bytes.len() > MAX_MEDIA_BYTES { return Err(AppError::invalid("媒体体积需在 1B ~ 16MB 之间")); }
    let audio_only = stem.contains("_voice_") || stem.contains("member_voice");
    let (ext, _) = detect_media_ext(bytes, file_name, audio_only)?;
    let dir = projects_root.join(MEDIA_DIR);
    fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
    if !plain(&dir, true) { return Err(AppError::io("IP 媒体目录无效")); }
    let fname = format!("{}-{}.{ext}", sanitize_id(stem, "media"), uuid::Uuid::new_v4());
    let (dst, tmp) = (dir.join(&fname), dir.join(format!(".{fname}.tmp")));
    let mut f = fs::File::create(&tmp).map_err(|e| AppError::io(e.to_string()))?;
    f.write_all(bytes).map_err(|e| AppError::io(e.to_string()))?;
    f.sync_all().map_err(|e| AppError::io(e.to_string()))?;
    fs::rename(&tmp, &dst).map_err(|e| AppError::io(e.to_string()))?;
    Ok(format!("{MEDIA_DIR}/{fname}"))
}

/// 上传并绑定 IP 成员（主图/3D图/参考声纹）、招牌场景、标志道具或主角商品的本地媒体。
pub fn upload_ip_media(
    workspace_root: &Path,
    ip_id: &str,
    target_kind: &str,
    target_id: &str,
    file_name: &str,
    base64_payload: &str,
) -> AppResult<Vec<IpProfile>> {
    let root = checked_projects_root(workspace_root)?;
    let mut ips = read_profiles(&root)?;
    let ip = ips.iter_mut().find(|x| x.id == ip_id).ok_or_else(|| AppError::not_found("未找到该 IP 档案"))?;
    let payload = base64_payload.split_once(',').map(|(_, b)| b).unwrap_or(base64_payload).trim();
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload).map_err(|_| AppError::invalid("媒体 Base64 编码无效"))?;
    let rel = store_media_bytes(&root, &format!("{ip_id}_{target_kind}_{target_id}"), file_name, &bytes)?;
    match target_kind {
        "member" => ip.members.iter_mut().find(|m| m.id == target_id).ok_or_else(|| AppError::not_found("未找到成员"))?.ref_image_rel = Some(rel),
        "member_alt" => ip.members.iter_mut().find(|m| m.id == target_id).ok_or_else(|| AppError::not_found("未找到成员"))?.alt_ref_image_rel = Some(rel),
        "member_voice" => ip.members.iter_mut().find(|m| m.id == target_id).ok_or_else(|| AppError::not_found("未找到成员"))?.voice_audio_rel = Some(rel),
        "scene" => ip.signature_scenes.iter_mut().find(|s| s.id == target_id).ok_or_else(|| AppError::not_found("未找到场景"))?.ref_image_rel = Some(rel),
        "prop" => ip.signature_props.iter_mut().find(|p| p.id == target_id).ok_or_else(|| AppError::not_found("未找到道具"))?.ref_image_rel = Some(rel),
        "product" => ip.hero_products.iter_mut().find(|p| p.id == target_id).ok_or_else(|| AppError::not_found("未找到商品"))?.ref_image_rel = Some(rel),
        _ => return Err(AppError::invalid("不支持的 target_kind")),
    }
    ip.updated_at = utc_now_iso();
    write_profiles(&root, &ips)?;
    Ok(ips)
}

/// 读取 IP 媒体库中的参考图或参考音频为前端可展示/播放的 data URL。
pub fn read_ip_media_data_url(workspace_root: &Path, rel_path: &str) -> AppResult<String> {
    let root = checked_projects_root(workspace_root)?;
    let file = media_file_path(&root, rel_path).ok_or_else(|| AppError::not_found("找不到该 IP 媒体"))?;
    let bytes = fs::read(&file).map_err(|e| AppError::io(e.to_string()))?;
    let audio_only = rel_path.ends_with(".wav") || rel_path.ends_with(".mp3") || rel_path.ends_with(".m4a");
    let (_, mime) = detect_media_ext(&bytes, rel_path, audio_only)?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ip_vault_crud_and_media_upload() {
        let tmp = std::env::temp_dir().join(format!("nw_ip_vault_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("projects")).unwrap();
        let saved = save_ip_profile(&tmp, IpProfile {
            id: "pico-family".into(), name: "皮可一家".into(), english_name: "Pico Family".into(),
            visual_style: "3D羊毛毡毛绒质感".into(),
            members: vec![IpMember { id: "mem-01".into(), name: "皮可".into(), role: "主角".into(), ..Default::default() }],
            signature_scenes: vec![IpSignatureScene { id: "scn-01".into(), name: "阳光小屋".into(), ..Default::default() }],
            signature_props: vec![IpSignatureProp { id: "sigp-01".into(), name: "小蓝书包".into(), ..Default::default() }],
            hero_products: vec![IpHeroProduct { id: "prod-01".into(), name: "蓝书包挂件".into(), kind: "merch_concept".into(), ..Default::default() }],
            ..Default::default()
        }).unwrap();
        assert_eq!(saved.len(), 1);
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        let b64 = base64::engine::general_purpose::STANDARD.encode(png);
        let updated = upload_ip_media(&tmp, "pico-family", "member", "mem-01", "pico.png", &b64).unwrap();
        let rel = updated[0].members[0].ref_image_rel.as_deref().unwrap();
        assert!(read_ip_media_data_url(&tmp, rel).unwrap().starts_with("data:image/png;base64,"));
        let wav = b"RIFF\x24\x00\x00\x00WAVEfmt ";
        let wb64 = base64::engine::general_purpose::STANDARD.encode(wav);
        let up2 = upload_ip_media(&tmp, "pico-family", "member_voice", "mem-01", "pico.wav", &wb64).unwrap();
        let vrel = up2[0].members[0].voice_audio_rel.as_deref().unwrap();
        assert!(read_ip_media_data_url(&tmp, vrel).unwrap().starts_with("data:audio/wav;base64,"));
        assert!(delete_ip_profile(&tmp, "pico-family").unwrap().is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
