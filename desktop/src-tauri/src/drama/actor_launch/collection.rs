//! 作品收录只创建可独立编辑的档案，既不导入全员，也不写回原作。
use super::*;
use crate::novel::storage::utc_now_iso;
use crate::security::path_policy::checked_projects_root;
use ip_vault::IpProfile;

/// 开书时将单独签约的原作演员按出处加入班底，始终保留唯一演员档案。
pub fn for_story(mut ips: Vec<IpProfile>, id: &str) -> AppResult<IpProfile> {
    let pos = ips
        .iter()
        .position(|ip| ip.id == id)
        .ok_or_else(|| AppError::not_found("未找到所选 IP 档案"))?;
    let mut ip = ips.remove(pos);
    if !ip.source_project.is_empty() {
        for m in ips
            .into_iter()
            .filter(|p| p.actor_only)
            .flat_map(|p| p.members)
        {
            if m.source_slug != ip.source_project {
                continue;
            }
            if ip
                .members
                .iter()
                .any(|old| old.id == m.id || old.actor_id == m.actor_id)
            {
                return Err(AppError::invalid("演员档案编号冲突，请先复核班底"));
            }
            ip.members.push(m);
        }
    }
    Ok(ip)
}

/// 仅凭目录标识识别来源，重名作品不合并。重复点击返回已有档案。
pub fn collect(root: &Path, slug: &str, title: &str) -> AppResult<Vec<IpProfile>> {
    let slug = slug.trim();
    let p = resolve_project_dir(root, slug, true)?;
    trusted(&p)?;
    let bible = object(&p.join("story_bible.json"))?;
    let projects = checked_projects_root(root)?;
    let mut ips = ip_vault::read_profiles(&projects)?;
    if ips.iter().any(|v| v.source_project == slug) {
        return Ok(ips);
    }
    let now = utc_now_iso();
    let read = |k: &str| bible[k].as_str().unwrap_or("").trim().to_owned();
    let name = [title.trim(), &read("series_title"), slug]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or(slug)
        .to_owned();
    let hook = [read("world_rules"), read("logline")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    ips.insert(
        0,
        IpProfile {
            name,
            source_project: slug.into(),
            id: format!("ip-{}", uuid::Uuid::new_v4()),
            world_hook: hook,
            created_at: now.clone(),
            updated_at: now,
            ..Default::default()
        },
    );
    ip_vault::write_profiles(&projects, &ips)?;
    Ok(ips)
}
