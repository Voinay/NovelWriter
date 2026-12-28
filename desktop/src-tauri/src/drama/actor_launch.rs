//! 立项邀约和剧集选角索引。出处、拟邀和确认选角分开。
use super::{
    casting,
    fitting::{object, trusted},
    ip_vault,
    normalizer::normalize_styled_assets,
};
use crate::{
    novel::storage::atomic_write_json,
    response::{AppError, AppResult},
    security::path_policy::resolve_project_dir,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

mod roster;
mod identity;
use identity::OriginalRole;
pub mod collection;
pub mod guest;
use roster::read_invite;
pub use roster::{prepare, restore, save_draft, Invitation};

fn pending(d: &Path) -> AppResult<Option<Invitation>> {
    let f = d.join("launch_cast.json");
    if !f.exists() {
        return Ok(None);
    }
    serde_json::from_value(object(&f)?).map_err(|_| AppError::invalid("邀约文件无效"))
}

/// 开篇时落盘，普通立项不创建额外文件。
pub fn save(project: &Path, invite: &Option<Invitation>) -> AppResult<()> {
    let d = project.join("drama");
    let f = d.join("launch_cast.json");
    if invite.is_none() && !f.exists() {
        return Ok(());
    }
    trusted(project)?;
    trusted(&d)?;
    if f.is_symlink() {
        return Err(AppError::invalid("非法邀约文件"));
    }
    atomic_write_json(&f, &json!(invite))
}

/// 无正式资产时按小说台规则从总纲读取角色，损坏资产不降级。
pub(super) fn assets(d: &Path) -> AppResult<Value> {
    let f = d.join("styled_assets.json");
    if f.exists() || f.is_symlink() {
        return object(&f);
    }
    let bible = d.with_file_name("story_bible.json");
    if !bible.exists() {
        return Ok(json!({}));
    }
    Ok(normalize_styled_assets(None, &object(&bible)?, None))
}

/// 试读与问答可能共用一份草案。读取最后保存的那一份，旧会话不覆盖新决策。
pub fn latest_draft(p: &Path) -> Option<&'static str> {
    if p.join("story_bible.json").exists() {
        return None;
    }
    trusted(p).ok()?;
    ["premise_session.json", "greenlight_session.json"]
        .into_iter()
        .filter_map(|name| {
            let meta = std::fs::symlink_metadata(p.join(name)).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((meta.modified().ok()?, name))
        })
        .max()
        .map(|(_, name)| name)
}

fn show(root: &Path, slug: &str) -> AppResult<Value> {
    let p = resolve_project_dir(root, slug, true)?;
    trusted(&p)?;
    let d = p.join("drama");
    if d.exists() || d.is_symlink() {
        trusted(&d)?;
    }
    let mut cast = casting::read(&d)?;
    let mut roles = vec![];
    let styled = assets(&d)?;
    let mut seen = std::collections::HashSet::new();
    for row in styled["character_sheets"].as_array().into_iter().flatten() {
        let key = row["asset_id"].as_str().unwrap_or_default();
        let name = row["name"].as_str().unwrap_or_default();
        if key.is_empty() || name.is_empty() || !seen.insert(key) {
            return Err(AppError::invalid("角色卡缺少名称或编号冲突"));
        }
        let b = cast.remove(key);
        roles.push(json!({
            "asset_id": key,
            "name": name,
            "description": row["role"].as_str().unwrap_or_default().chars().take(240).collect::<String>(),
            "actorId": b.as_ref().map(|v| &v.actor_id),
            "memberId": b.as_ref().and_then(|v| v.member_id.as_deref()),
            "stageName": b.as_ref().map(|v| &v.stage_name),
            "nonHuman": b.as_ref().map(|v| v.non_human).unwrap_or_else(|| row["non_human"].as_bool().unwrap_or(false)),
            "castMode": b.as_ref().map(|v| v.mode.as_str()),
            "portraitAuthorized": b.as_ref().and_then(|v| v.portrait_authorized),
            "voiceAuthorized": b.as_ref().and_then(|v| v.voice_authorized),
            "channelAuthorized": b.as_ref().and_then(|v| v.channel_authorized),
            "validUntil": b.as_ref().and_then(|v| v.valid_until.as_deref()),
            "revoked": b.as_ref().map(|v| v.revoked).unwrap_or(false),
            "review": b.is_some_and(|v| v.role_name != name)
        }));
    }
    for (key, b) in cast {
        roles.push(
            json!({"asset_id":key,"name":b.role_name,"actorId":b.actor_id,
            "stageName":b.stage_name,"review":true,"missing":true}),
        );
    }
    let guests = guest::list(&p)?;
    let next = crate::novel::storage::list_chapter_numbers(&p).last().and_then(|n|n.checked_add(1));
    let draft = latest_draft(&p);
    let invite = match draft {
        Some(file) => read_invite(&object(&p.join(file))?)?,
        None => pending(&d)?,
    };
    let meta = p.join("project.json");
    let ip_id = object(&meta)
        .ok()
        .and_then(|v| v["ip_id"].as_str().map(str::to_owned))
        .or_else(|| styled["ip_id"].as_str().map(str::to_owned));
    let styled = d.join("styled_assets.json").is_file();
    Ok(
        json!({"slug":slug,"roles":roles,"guests":guests,"nextEpisode":next,"pending":invite,"styled":styled,"draft":draft.is_some(),"ipId":ip_id,
        "production":ip_id.is_some() || styled || d.join("drama_pack.json").is_file() || d.join("casting.json").is_file() || invite.is_some()}),
    )
}

/// 按书架项目派生索引。坏项目不影响其余剧集。
pub fn directory(root: &Path, slugs: &[String]) -> Vec<Value> {
    slugs
        .iter()
        .map(|s| {
            show(root, s).unwrap_or_else(|e| {
                json!({
                    "slug":s,"roles":[],"production":true,"error":e.message
                })
            })
        })
        .collect()
}

/// 小说台提示，缺失旧版记录时不显示。
pub fn current(project: &Path) -> Option<Invitation> {
    let d = project.join("drama");
    trusted(project).ok()?;
    trusted(&d).ok()?;
    pending(&d).ok().flatten()
}

/// 仅清除本次演员的意向，保留已确认的选角。
pub fn dismiss(root: &Path, slug: &str, id: &str, after_cast: bool) -> AppResult<()> {
    let p = resolve_project_dir(root, slug, true)?;
    if let Some(mut plan) = current(&p) {
        let len = plan.actors.len();
        plan.actors.retain(|a| a.actor_id != id);
        if plan.actors.len() != len {
            let keep = !plan.actors.is_empty() || plan.world_id().is_some();
            return save(&p, &keep.then_some(plan));
        }
    }
    if after_cast {
        return Ok(());
    }
    Err(AppError::invalid("邀约已变化，请刷新"))
}

#[cfg(test)]
mod tests;
