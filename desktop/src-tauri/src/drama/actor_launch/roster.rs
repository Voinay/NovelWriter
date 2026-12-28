//! 一份邀约可以容纳多个 IP 的演员。来源、沿用的背景和本剧戏路互相独立。
use super::*;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Actor {
    pub(super) actor_id: String,
    pub(super) stage_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_role: Option<OriginalRole>,
    write_for_actor: bool,
    pub(super) direction: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Background {
    ip_id: String,
    name: String,
    hook: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    Group {
        actors: Vec<Actor>,
        world: Option<Background>,
    },
    Legacy(Actor),
}

/// 兼容旧的单人邀约。用户选中的背景按立项时的文本保留。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(from = "Saved")]
pub struct Invitation {
    pub(super) actors: Vec<Actor>,
    world: Option<Background>,
}

impl From<Saved> for Invitation {
    fn from(s: Saved) -> Self {
        match s {
            Saved::Group { actors, world } => Self { actors, world },
            Saved::Legacy(a) => Self {
                actors: vec![a],
                world: None,
            },
        }
    }
}

impl Invitation {
    pub(super) fn world_id(&self) -> Option<&str> {
        self.world.as_ref().map(|w| w.ip_id.as_str())
    }

    fn brief(&self) -> String {
        let mut text = String::new();
        if let Some(w) = &self.world {
            text.push_str(&format!("\n【本作背景】{}\n", w.hook.trim()));
        }
        for role in self.actors.iter().filter_map(|a| a.original_role.as_ref()) {
            text.push_str(&format!("\n【原作角色本人】{}。{}。保留姓名、身份、关系和已有经历，按本场动机决定是否使用能力，不自行引入整套世界或演员信息。", role.name, role.identity));
        }
        for (idx, a) in self.actors.iter().filter(|a| a.write_for_actor).enumerate() {
            text.push_str(&format!("\n【本作戏路 {}】{}", idx + 1, a.direction.trim()));
        }
        if self.actors.iter().any(|a| a.write_for_actor) {
            text.push_str("\n各条戏路分别交给不同角色，随剧情用选择、动作与后果表现。沿用本作人物关系，不提编号或选角，不强求所有人同场。");
        }
        text
    }
}

/// 仅传选定的角色身份、戏路与背景，不传演员档案、艺名或声纹。
pub fn prepare(root: &Path, slug: &str, invite: &mut Option<Invitation>) -> AppResult<String> {
    let Some(plan) = invite else {
        return Ok(String::new());
    };
    if plan.actors.is_empty() && plan.world.is_none() {
        *invite = None;
        return Ok(String::new());
    }
    let target = resolve_project_dir(root, slug, false)?;
    if target.is_symlink()
        || target.join("chapters").is_symlink()
        || !crate::novel::storage::list_chapter_numbers(&target).is_empty()
    {
        return Err(AppError::invalid(
            "作品已有正文，请从选角与定妆安排角色，或从演员履历预约客串",
        ));
    }
    let profiles = ip_vault::list_ip_profiles(root)?;
    if let Some(w) = &plan.world {
        if w.hook.trim().is_empty()
            || !profiles
                .iter()
                .any(|p| p.id == w.ip_id && p.world_hook == w.hook && p.name == w.name)
        {
            return Err(AppError::invalid("原背景已变更，请重新确认故事背景"));
        }
    }
    let mut by_id = HashMap::new();
    for m in profiles.iter().flat_map(|p| &p.members) {
        by_id
            .entry(&m.actor_id)
            .and_modify(|v| *v = None)
            .or_insert(Some(m));
    }
    let mut seen = std::collections::HashSet::new();
    let mut roles = std::collections::HashSet::new();
    for a in &mut plan.actors {
        if a.actor_id.is_empty() || !seen.insert(&a.actor_id) {
            return Err(AppError::invalid("邀约编号为空或重复，请重新选人"));
        }
        let m = by_id
            .get(&a.actor_id)
            .copied()
            .flatten()
            .ok_or_else(|| AppError::invalid("演员不存在或编号冲突，请重新选择"))?;
        if !m.source_slug.is_empty() && m.source_slug == slug.trim() {
            return Err(AppError::invalid(
                "该演员来自本作，请使用原角色或为新书换一个项目编号",
            ));
        }
        a.stage_name = casting::credit(m).into();
        if let Some(role) = &mut a.original_role {
            if a.write_for_actor
                || !roles.insert(
                    role.name
                        .split_whitespace()
                        .collect::<String>()
                        .to_lowercase(),
                )
            {
                return Err(AppError::invalid(
                    "原角色重名或同时设置了新角色戏路，请核对班底",
                ));
            }
            role.resolve(root, slug.trim(), &profiles, m)?;
        }
        if !a.write_for_actor {
            a.direction.clear();
            continue;
        }
        a.direction = a.direction.trim().into();
        if a.direction.is_empty() || a.direction.chars().count() > 240 {
            return Err(AppError::invalid(format!(
                "请用 1–240 字写出 {} 在本作中的戏路",
                a.stage_name
            )));
        }
    }
    Ok(plan.brief())
}

fn decode(v: &Value) -> AppResult<Option<Invitation>> {
    serde_json::from_value(v.clone()).map_err(|_| AppError::invalid("立项邀约损坏，请重新选人"))
}

pub(super) fn read_invite(session: &Value) -> AppResult<Option<Invitation>> {
    decode(session.get("draftCast").unwrap_or(&session["launchCast"]))
}

/// 旧试读可沿用新的纯选角名单。背景或戏路发生变化时需重新生成方案。
pub fn restore(session: &Value) -> AppResult<Option<Invitation>> {
    let before = decode(&session["launchCast"])?;
    let after = read_invite(session)?;
    let brief = |v: &Option<Invitation>| v.as_ref().map(Invitation::brief).unwrap_or_default();
    let roles = |v: &Option<Invitation>| {
        v.iter()
            .flat_map(|p| &p.actors)
            .filter_map(|a| a.original_role.clone())
            .collect::<Vec<_>>()
    };
    if brief(&before) != brief(&after) || roles(&before) != roles(&after) {
        return Err(AppError::invalid(
            "本作戏路或背景已变化，请更新试读或恢复原设定",
        ));
    }
    Ok(after)
}

/// 只修改最近一次立项会话的本地名单，保留生成时的设定、试读和问答。
pub fn save_draft(
    root: &Path,
    slug: &str,
    kind: &str,
    expected: Option<Invitation>,
    mut next: Option<Invitation>,
) -> AppResult<Option<Invitation>> {
    let p = resolve_project_dir(root, slug, true)?;
    if latest_draft(&p) != Some(kind) || !crate::novel::storage::list_chapter_numbers(&p).is_empty()
    {
        return Err(AppError::invalid("草案已变化，请重新打开作品"));
    }
    let file = p.join(kind);
    let mut session = object(&file)?;
    if !session.is_object() || read_invite(&session)? != expected {
        return Err(AppError::invalid("邀约已变化，请重新打开作品"));
    }
    prepare(root, slug, &mut next)?;
    session["draftCast"] = json!(next);
    atomic_write_json(&file, &session)?;
    Ok(next)
}
