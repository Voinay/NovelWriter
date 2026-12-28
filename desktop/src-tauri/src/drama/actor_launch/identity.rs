//! 本人出演按来源角色核对，拒绝用艺名、同名角色或客户端提供的描述替代身份。
use super::*;
use ip_vault::{IpMember, IpProfile};

/// 原始设定按档案成员定位，其他演出按作品和角色卡定位。保存时冻结实际角色资料。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OriginalRole {
    pub(super) name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ip_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    member_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    slug: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    asset_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) identity: String,
}

fn combine<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("，")
        .chars()
        .take(900)
        .collect()
}

pub(super) fn member_identity(m: &IpMember) -> String {
    combine(
        [&m.role, &m.personality, &m.catchphrase, &m.ability_or_trait]
            .into_iter()
            .map(String::as_str),
    )
}

fn facts(row: &Value) -> String {
    combine(
        [
            "role",
            "identity",
            "personality",
            "origin_and_backstory",
            "background",
            "surface_persona",
            "speech_style",
            "vivid_traits",
            "want_vs_need",
            "motivation",
            "catchphrase",
            "ability_or_trait",
            "relationships",
        ]
        .into_iter()
        .filter_map(|k| row[k].as_str()),
    )
}

impl OriginalRole {
    pub(super) fn resolve(
        &mut self,
        root: &Path,
        target: &str,
        ips: &[IpProfile],
        m: &IpMember,
    ) -> AppResult<()> {
        let changed = || AppError::invalid("原角色与演员的关联已变化，请重新选择角色");
        if self.name.trim().is_empty()
            || self.name.chars().count() > 60
            || self.name.chars().any(char::is_control)
        {
            return Err(changed());
        }
        let mut inherited = String::new();
        let (slug, key) = if !self.ip_id.is_empty() {
            let ip = ips
                .iter()
                .find(|p| {
                    p.id == self.ip_id
                        && p.members
                            .iter()
                            .any(|x| x.id == self.member_id && x.actor_id == m.actor_id)
                })
                .ok_or_else(changed)?;
            if !self.slug.is_empty()
                || !self.asset_id.is_empty()
                || self.name != m.name
                || (ip.actor_only && m.source_slug.is_empty())
            {
                return Err(changed());
            }
            if !ip.source_project.is_empty() && ip.source_project == target {
                return Err(changed());
            }
            inherited = member_identity(m);
            if m.source_slug.is_empty() {
                self.identity = inherited;
                return Ok(());
            }
            (&m.source_slug, &m.source_role_id)
        } else {
            if !self.member_id.is_empty() || self.slug.is_empty() || self.asset_id.is_empty() {
                return Err(changed());
            }
            (&self.slug, &self.asset_id)
        };
        if slug == target {
            return Err(changed());
        }
        let p = resolve_project_dir(root, slug, true)?;
        trusted(&p)?;
        let d = p.join("drama");
        if d.exists() || d.is_symlink() {
            trusted(&d)?;
        }
        let cast = casting::read(&d)?;
        if let Some(b) = cast.get(key) {
            if b.actor_id != m.actor_id || b.role_name != self.name {
                return Err(changed());
            }
        } else if self.ip_id.is_empty() {
            return Err(changed());
        }
        let styled = assets(&d)?;
        let mut matches = styled["character_sheets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["asset_id"] == key.as_str());
        let sheet = matches.next().ok_or_else(changed)?;
        if matches.next().is_some() || sheet["name"] != self.name {
            return Err(changed());
        }
        let mut parts = vec![inherited, facts(sheet)];
        if p.join("story_bible.json").exists() {
            let bible = object(&p.join("story_bible.json"))?;
            let mut rows = bible["characters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["name"] == self.name);
            if let Some(r) = rows.next() {
                if rows.next().is_none() {
                    parts.push(facts(r));
                }
            }
        }
        parts.dedup();
        self.identity = combine(parts.iter().map(String::as_str));
        Ok(())
    }
}
