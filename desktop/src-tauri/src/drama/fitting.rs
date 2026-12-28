//! 定妆室的两个入口。服务端解析目标、版本和引用，客户端不得指定磁盘路径。
use super::{
    casting::{self, folder, io, valid_id},
    ip_vault::{self, media_file_path, IpProfile},
};
use crate::{
    render_core,
    response::{AppError, AppResult},
    security::{
        model_registry::load_stored_registry,
        path_policy::{checked_projects_root, resolve_project_dir},
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
mod history;
mod providers;
#[cfg(test)]
mod tests;

/// 两个入口共享一份操作合同。所有变更必须绑定打开时的修订号。
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Action {
    pub slug: String,
    pub ip_id: String,
    pub key: String,
    pub op: String,
    pub version: String,
    pub actor: String,
    pub double_role: bool,
    pub voice: String,
    pub candidate: String,
    pub data: String,
    pub prompt: String,
    pub size: String,
    pub model: String,
    pub provider: String,
    pub refs: Vec<String>,
}
#[derive(Serialize, Default)]
struct Card {
    key: String,
    name: String,
    kind: String,
    prompt: String,
    #[serde(skip)]
    pin: Option<PathBuf>,
    #[serde(skip)]
    parent: String,
    #[serde(skip)]
    target: String,
}
struct Room {
    root: PathBuf,
    drama: Option<PathBuf>,
    cards: Vec<Card>,
    current: usize,
    actors: Vec<IpProfile>,
    booking: Option<casting::Booking>,
    version: String,
    sources: Vec<(String, PathBuf)>,
    history: PathBuf,
}
pub(super) fn trusted(p: &Path) -> AppResult<()> {
    if !fs::symlink_metadata(p).map_err(io)?.is_dir() {
        return Err(AppError::invalid("不支持链接目录"));
    }
    Ok(())
}
fn bytes(path: &Path) -> AppResult<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(io)?;
    if !meta.is_file() || meta.len() > 16 << 20 {
        return Err(AppError::invalid("无效素材或超过16 MB"));
    }
    fs::read(path).map_err(io)
}
pub(super) fn object(path: &Path) -> AppResult<Value> {
    serde_json::from_slice(&bytes(path)?).map_err(|_| AppError::invalid("无法解析资产文件"))
}
fn digest(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data.as_ref()))
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn ip_cards(root: &Path, p: &IpProfile) -> AppResult<Vec<Card>> {
    let mut cards = vec![];
    let mut add = |kind: &str, key: &str, name: &str, detail: String, rel: &Option<String>| -> AppResult<()> {
        valid_id(key)?;
        let pin = rel.as_ref().and_then(|r| media_file_path(root, r));
        cards.push(Card {
            key: format!("{kind}-{key}"),
            kind: kind.into(),
            name: name.into(),
            target: key.into(),
            prompt: format!("{}，{}。{}", name, detail, if kind == "member_alt" { &p.alt_visual_style } else { &p.visual_style }),
            pin,
            ..Default::default()
        });
        Ok(())
    };
    for m in &p.members {
        let desc = format!(
            "{}。{}，轮廓清晰，保持同一身份与体态",
            m.appearance,
            if m.is_non_human { "角色原型设定，保持物种特征" } else { "人物定妆，正面和侧面" }
        );
        add("member", &m.id, &m.name, desc.clone(), &m.ref_image_rel)?;
        if !p.alt_visual_style.is_empty() || m.alt_ref_image_rel.is_some() {
            add("member_alt", &m.id, &format!("{} · 第二形态", m.name), desc, &m.alt_ref_image_rel)?;
        }
    }
    for m in &p.signature_scenes {
        add("scene", &m.id, &m.name, m.spatial_notes.clone(), &m.ref_image_rel)?;
    }
    for m in &p.signature_props {
        add("prop", &m.id, &m.name, m.description.clone(), &m.ref_image_rel)?;
    }
    for m in &p.hero_products {
        add("product", &m.id, &m.name, m.visual_prompt.clone(), &m.ref_image_rel)?;
    }
    for c in &mut cards {
        if c.kind == "member_alt" {
            c.parent = format!("member-{}", c.target);
        }
    }
    Ok(cards)
}
fn project_cards(d: &Path) -> AppResult<Vec<Card>> {
    let styled = super::actor_launch::assets(d)?;
    let mut cards = vec![];
    for (list, kind, variants) in [
        ("character_sheets", "character", "outfit_variants"),
        ("scene_sheets", "scene", "state_variants"),
        ("prop_sheets", "prop", "state_variants"),
    ] {
        for row in styled[list].as_array().into_iter().flatten() {
            let name = row["name"].as_str().unwrap_or_default();
            for (idx, item) in std::iter::once(row).chain(row[variants].as_array().into_iter().flatten()).enumerate() {
                let stem = row["asset_id"].as_str().unwrap_or_default();
                let fallback = format!("{}__{}-{:02}", stem, if kind == "character" { "outfit" } else { "state" }, idx);
                let key = item["asset_id"].as_str().filter(|s| !s.is_empty()).unwrap_or(if idx > 0 { &fallback } else { "" });
                if key.is_empty() {
                    continue;
                }
                valid_id(key)?;
                let is_base = std::ptr::eq(item, row);
                let label = ["variant_name", "label", "name", "state_name"].iter().find_map(|k| item[k].as_str()).unwrap_or(key);
                let prompt = [
                    "primary_sheet_prompt",
                    "outfit_prompt",
                    "four_view_prompt",
                    "image_generation_prompt",
                    "scene_prompt",
                    "state_prompt",
                    "prompt",
                    "appearance",
                    "spatial_notes",
                    "description",
                ]
                .iter()
                .find_map(|k| item[k].as_str().filter(|s| !s.is_empty()))
                .unwrap_or(label);
                let pin = history::published(d, key)?.into_iter().next();
                cards.push(Card {
                    key: key.into(),
                    target: key.into(),
                    name: if is_base { name.into() } else { format!("{name} · {label}") },
                    kind: if is_base { kind.into() } else { "variant".into() },
                    prompt: prompt.into(),
                    pin,
                    parent: if is_base { String::new() } else { row["asset_id"].as_str().unwrap_or_default().into() },
                });
            }
        }
    }
    Ok(cards)
}
impl Room {
    fn open(work: &Path, a: &Action) -> AppResult<Self> {
        let root = checked_projects_root(work)?;
        let actors = match ip_vault::read_profiles(&root) {
            Err(_) if !a.slug.is_empty() => vec![],
            r => r?,
        };
        let (cards, drama, scope) = match (a.ip_id.is_empty(), a.slug.is_empty()) {
            (false, true) => {
                let ip = actors.iter().find(|p| p.id == a.ip_id).ok_or_else(|| AppError::not_found("请先保存 IP"))?;
                (ip_cards(&root, ip)?, None, format!("ip-{}-{}", ip.id, ip.created_at))
            }
            (true, false) => {
                let p = resolve_project_dir(work, &a.slug, true)?;
                trusted(&p)?;
                let d = p.join("drama");
                trusted(&d)?;
                (project_cards(&d)?, Some(d), format!("project-{}", a.slug))
            }
            _ => return Err(AppError::invalid("请选择一部作品或一个 IP")),
        };
        let current = if a.key.is_empty() {
            0
        } else {
            cards.iter().position(|c| c.key == a.key).ok_or_else(|| AppError::invalid("资产已变更"))?
        };
        let card = cards.get(current).ok_or_else(|| AppError::invalid("请先添加演员或制作资产卡"))?;
        if cards.iter().filter(|c| c.key == card.key).count() != 1 {
            return Err(AppError::invalid("资产编号重复"));
        }
        let mut sources = vec![];
        if let Some(p) = &card.pin {
            sources.push(("locked".into(), p.clone()));
        }
        if let Some(p) = cards.iter().find(|c| c.key == card.parent).and_then(|c| c.pin.clone()) {
            sources.push(("parent".into(), p));
        }
        let mut booking = None;
        if let Some(d) = &drama {
            booking = casting::read(d)?.remove(if card.parent.is_empty() { &card.key } else { &card.parent });
            if let Some(name) = booking.as_ref().and_then(|b| b.portrait.as_ref()) {
                let dir = d.join("casting_refs");
                trusted(&dir)?;
                if name.contains(['/', '\\', ':']) || name.starts_with('.') {
                    return Err(AppError::invalid("引用路径无效"));
                }
                sources.push(("actor".into(), dir.join(name)));
            }
        }
        let history = match &drama {
            Some(d) => d.join(".fitting_history").join(&card.key),
            None => root.join(".fitting").join(digest(format!("{scope}/{}", card.key))),
        };
        let mut sig = json!([scope, card, booking, root]).to_string();
        if drama.is_none() {
            if let Some(p) = actors.iter().find(|p| p.id == a.ip_id) {
                sig.push_str(&p.updated_at);
            }
        }
        if let Some(d) = &drama {
            for path in history::published(d, &card.key)? {
                sig.push_str(&digest(bytes(&path)?));
            }
        }
        for (_, f) in &sources {
            sig.push_str(&digest(bytes(f)?));
        }
        let version = digest(sig);
        if a.op != "view" && (a.version != version || a.key != card.key) {
            return Err(AppError::invalid("素材或选角已改变，请刷新对比后再确认"));
        }
        Ok(Self { root, drama, cards, current, actors, booking, version, sources, history })
    }
    fn card(&self) -> &Card {
        &self.cards[self.current]
    }
    fn view(&self, work: &Path) -> AppResult<Value> {
        let cast = &self.drama.as_ref().map(|d|casting::read(d)).transpose()?.unwrap_or_default();
        let actors=self.actors.iter().flat_map(|p|p.members.iter().map(move|m|json!({"id":m.actor_id,"name":casting::credit(m),"source":m.source_slug,"sourceRole":m.source_role_id,"booked":cast.iter().find(|(_,b)|b.actor_id==m.actor_id).map(|(k,_)|k),"ip":p.name,"voice":m.voice_audio_rel.is_some(),"role":m.name,"nonHuman":m.is_non_human}))).collect::<Vec<_>>();
        let providers = providers::options(work);
        let mut images = vec![];
        for (key, f) in &self.sources {
            images.push(json!({"id":key,"src":history::url(f)?}));
        }
        Ok(json!({"cards":self.cards,"key":self.card().key,"version":self.version,"actors":actors,"booking":self.booking,
            "images":images,"candidates":self.candidates()?,"providers":providers}))
    }
}
fn ccc(s: &str) -> bool {
    matches!(s.trim_end_matches('/'), "https://api.cccapi.cn" | "https://api.cccapi.cn/v1")
}

/// 仅处理本地读写。生成单独走异步命令，不能在文件写队列中等待外部请求。
pub fn operate(work: &Path, a: Action) -> AppResult<Value> {
    let r = Room::open(work, &a)?;
    match a.op.as_str() {
        "view" => r.view(work),
        "preview" => Ok(json!(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(render_core::png(&r.image(&a.candidate)?).map_err(AppError::invalid)?)
        ))),
        "export" => r.export(&a),
        "upload" => r.store(&STANDARD.decode(&a.data).map_err(|_| AppError::invalid("图片编码错误"))?, "上传", &a.prompt),
        "lock" => r.publish(work, &a),
        "release" if r.card().kind == "character" => {
            let d = r.drama.as_ref().unwrap();
            let mut cast = casting::read(d)?;
            cast.remove(&a.key);
            crate::novel::storage::atomic_write_json(&d.join("casting.json"), &json!(cast))?;
            Ok(json!(true))
        }
        "cast" if r.card().kind == "character" => {
            let m = r
                .actors
                .iter()
                .flat_map(|p| p.members.iter())
                .find(|m| m.actor_id == a.actor)
                .ok_or_else(|| AppError::invalid("演员不存在"))?;
            casting::assign(
                &r.root,
                r.drama.as_ref().unwrap(),
                &a.key,
                &r.card().name,
                m,
                &a.voice, a.double_role,
                r.booking.as_ref().map_or("", |b| &b.revision),
            )?;
            super::actor_launch::dismiss(work, &a.slug, &a.actor, true)
                .map_err(|_| AppError::io("选角已保存，邀约未能清除，请刷新后手动取消"))?;
            Ok(json!(true))
        }
        _ => Err(AppError::invalid("操作不可用")),
    }
}

/// 单次生成，提交前冻结输入。即使离开页面也只入候选区，失败不重发。
pub async fn generate(work: PathBuf, a: Action) -> AppResult<Value> {
    static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _permit = GATE.try_acquire().map_err(|_| AppError::invalid("已有生成任务，请稍后再试"))?;
    if a.op != "generate" {
        return Err(AppError::invalid("请求类型错误"));
    }
    let (room, refs, key, a) = tokio::task::spawn_blocking(move || {
        let r = Room::open(&work, &a)?;
        let key = providers::key(&work, &a.provider)?;
        let refs = a.refs.iter().map(|k| r.image(k)).collect::<AppResult<Vec<_>>>()?;
        Ok::<_, AppError>((r, refs, key, a))
    })
    .await
    .map_err(|_| AppError::io("准备任务失败"))??;
    let result = render_core::generate(&key, &a.model, &a.prompt, &a.size, refs).await.map_err(AppError::invalid)?;
    tokio::task::spawn_blocking(move || room.store(&result, &a.model, &a.prompt))
        .await
        .map_err(|_| AppError::io("保存候选图失败"))?
}
