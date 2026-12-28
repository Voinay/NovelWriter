//! 客串按单个未写章节预约。只给该章和对应剧集传递表演要求，保留原作和常驻选角。
use super::*;
use crate::novel::storage::list_chapter_numbers;

/// 单集客串快照。署名与角色身份分开，避免改艺名后旧集串角。
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Guest {
    episode: u32,
    actor_id: String,
    stage_name: String,
    role: String,
    original: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_role: Option<OriginalRole>,
    note: String,
    identity: String,
    performance: String,
}

/// 客串操作只能指定已有演员。原作人物的名字和性格从档案读取。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    episode: u32,
    actor_id: String,
    role: String,
    original: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_role: Option<OriginalRole>,
    note: String,
    cancel: bool,
}

pub(super) fn list(p: &Path) -> AppResult<Vec<Guest>> {
    let d = p.join("drama");
    if d.exists() || d.is_symlink() {
        trusted(&d)?;
    }
    let f = d.join("guest_cast.json");
    if !f.is_symlink() && !f.try_exists().map_err(casting::io)? {
        return Ok(vec![]);
    }
    serde_json::from_value(object(&f)?).map_err(|_| AppError::invalid("客串记录损坏，未覆盖"))
}

fn key(s: &str) -> String {
    s.split_whitespace().collect::<String>().to_lowercase()
}

/// 只约下一章，已写章节仅允许撤回没有出场的安排。
pub fn update(root: &Path, slug: &str, req: Request) -> AppResult<Vec<Guest>> {
    let p = resolve_project_dir(root, slug, true)?;
    trusted(&p)?;
    trusted(&p.join("chapters"))?;
    let next = list_chapter_numbers(&p)
        .last()
        .and_then(|n| n.checked_add(1));
    if next != Some(req.episode) && !req.cancel {
        return Err(AppError::invalid("章节进度已改变，请确认下一集"));
    }
    let mut all = list(&p)?;
    let d = p.join("drama");
    let existing = all
        .iter()
        .position(|g| g.episode == req.episode && g.actor_id == req.actor_id);
    if req.cancel {
        let i = existing.ok_or_else(|| AppError::invalid("预约已变化，请刷新"))?;
        if next != Some(req.episode) {
            let path = p.join("chapters").join(format!("ch_{:03}.md", req.episode));
            if path.is_symlink()
                || std::fs::read_to_string(path)
                    .map_err(casting::io)?
                    .contains(&all[i].role)
            {
                return Err(AppError::invalid("该角色已在本章出现，不能撤销历史客串"));
            }
        }
        all.remove(i);
    } else {
        let profiles = ip_vault::list_ip_profiles(root)?;
        let mut matches = profiles
            .iter()
            .flat_map(|v| &v.members)
            .filter(|m| m.actor_id == req.actor_id);
        let m = matches
            .next()
            .ok_or_else(|| AppError::invalid("演员档案已变化"))?;
        if matches.next().is_some() || m.actor_id.is_empty() {
            return Err(AppError::invalid("演员编号冲突"));
        }
        if m.source_slug == slug.trim() {
            return Err(AppError::invalid("这是本剧原角色，直接安排原角色出场即可"));
        }
        if existing.is_some() {
            return Err(AppError::invalid("该演员本集已预约，请先撤回再调整"));
        }
        if casting::read(&d)?
            .values()
            .any(|b| b.actor_id == m.actor_id)
            || pending(&d)?.is_some_and(|v| v.actors.iter().any(|a| a.actor_id == m.actor_id))
        {
            return Err(AppError::invalid("已有常驻选角或邀约，请先核对本剧演员"));
        }
        let mut origin = req.original_role;
        let role = if let Some(r) = &mut origin {
            if !req.original || r.name != req.role {
                return Err(AppError::invalid("客串身份有误，请重新选择"));
            }
            r.resolve(root, slug.trim(), &profiles, m)?;
            r.name.trim()
        } else if req.original {
            m.name.trim()
        } else {
            req.role.trim()
        };
        if role.is_empty()
            || role.chars().count() > 60
            || role.chars().any(char::is_control)
            || req.note.chars().count() > 240
        {
            return Err(AppError::invalid("角色名需 1–60 字，客串要求最多 240 字"));
        }
        if !req.original && key(role) == key(&m.name) {
            return Err(AppError::invalid("沿用原名请选原作人物出场"));
        }
        let bible = object(&p.join("story_bible.json"))?;
        let styled = assets(&d)?;
        if [&bible["characters"], &styled["character_sheets"]]
            .iter()
            .flat_map(|v| v.as_array().into_iter().flatten())
            .any(|c| c["name"].as_str().is_some_and(|n| key(n) == key(role)))
            || all.iter().any(|g| key(&g.role) == key(role))
        {
            return Err(AppError::invalid(
                "本剧已有同名角色，请核对身份或换名，不会自动合并",
            ));
        }
        let role = role.to_owned();
        let identity = if let Some(r) = &origin {
            r.identity.clone()
        } else if req.original {
            identity::member_identity(m)
        } else {
            String::new()
        };
        all.push(Guest {
            episode: req.episode,
            actor_id: m.actor_id.clone(),
            stage_name: casting::credit(m).into(),
            role,
            original: req.original,
            original_role: origin,
            identity,
            note: req.note.trim().into(),
            performance: m.performance.clone(),
        });
    }
    let d = casting::folder(&p, "drama")?;
    atomic_write_json(&d.join("guest_cast.json"), &json!(all))?;
    Ok(all)
}

/// 只传本集信息。新角色不沿用旧作身份，原作客串也不导入整套世界观。
pub fn brief(p: &Path, episode: u32) -> AppResult<String> {
    let mut text = String::new();
    for g in list(p)?.iter().filter(|g| g.episode == episode) {
        let kind = if g.original {
            "原作人物本人，保留其身份、性格与经历，能力按情节需要使用，不默认触发"
        } else {
            "本剧新角色，不带旧作身份"
        };
        text.push_str(&format!("\n【仅第{episode}章/集客串】{}（{}）{}。{}。表演细节：{}。在本集主线中自然出现并离场，不抢主角决定，不延续为常驻，不提演员或客串。",g.role,kind,g.identity,g.note,g.performance));
    }
    Ok(text)
}

pub(crate) fn for_episode(
    p: &Path,
    episode: u32,
    regular: &str,
    chapter: &str,
) -> AppResult<String> {
    let mut out = regular.to_owned();
    for g in list(p)?.iter().filter(|g| g.episode == episode) {
        if !chapter.contains(&g.role) {
            return Err(AppError::invalid(format!(
                "第{episode}章正文未找到客串角色「{}」，请复核原文或客串预约",
                g.role
            )));
        }
    }
    out.push_str(&brief(p, episode)?);
    Ok(out)
}
