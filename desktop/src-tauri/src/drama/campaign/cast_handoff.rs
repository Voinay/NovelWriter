//! 活动 Brief 固定演员 → 作品选角与定妆卡交接规划器（纯内存预演、统一 `char-NNN` 编号、保护既有手工设定）。
//!
//! 关键安全不变量：
//! 1. 新建角色卡统一分配标准 `char-001`、`char-002`… 编号以兼容 Rust/RenderLab 双端守卫，同时稳定复用既有绑定（含历史 `char_cast_` / `char_new_`）；
//! 2. 严格校验 `character_sheets` 与 `story_bible.characters` 结构完整，无映射同名旧卡或不同演员冲突一律在写盘前阻断；
//! 3. 更新 `story_bible.characters` 仅合并系统管理字段，完整保留 `history`、`aliases` 等手工资料；绝不自动锁图或授权。

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use super::locks::read_json_object_strict;
use super::{CampaignBrief, CastRightEntry};
use crate::drama::casting::{self, Booking};
use crate::drama::ip_vault::{list_ip_profiles, IpMember, IpProfile};
use crate::response::{AppError, AppResult};

/// 预校验并完整构造好的作品选角交接文档（零磁盘写入，供审批事务统一提交）。
pub struct PreparedCastHandoff {
    pub styled_assets: Value,
    pub casting_json: Value,
    pub bible_characters: Value,
}

struct ResolvedCast {
    asset_id: String,
    actor_id: String,
    member_id: Option<String>,
    stage_name: String,
    role_name: String,
    non_human: bool,
    cast_mode: String,
    appearance: String,
    performance: String,
    role_desc: String,
    portrait_authorized: bool,
    voice_authorized: bool,
    channel_authorized: bool,
    valid_until: Option<String>,
    revoked: bool,
}

fn find_member_strict<'a>(
    ips: &'a [IpProfile],
    primary_ip: Option<&'a IpProfile>,
    entry: &CastRightEntry,
) -> AppResult<&'a IpMember> {
    let role_lbl = entry.role_name.trim();
    let ent_actor = entry.actor_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let ent_member = entry.member_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if ent_actor.is_none() && ent_member.is_none() {
        return Err(AppError::invalid(format!(
            "出演者「{role_lbl}」缺少可核对的 actorId 或 memberId，禁止按姓名静默匹配演员"
        )));
    }
    let by_member = ent_member.and_then(|mid| {
        primary_ip
            .and_then(|ip| ip.members.iter().find(|m| m.id == mid))
            .or_else(|| ips.iter().flat_map(|ip| ip.members.iter()).find(|m| m.id == mid))
    });
    let by_actor = ent_actor.and_then(|aid| {
        primary_ip
            .and_then(|ip| ip.members.iter().find(|m| m.actor_id == aid))
            .or_else(|| ips.iter().flat_map(|ip| ip.members.iter()).find(|m| m.actor_id == aid))
    });
    match (ent_member, ent_actor) {
        (Some(mid), Some(aid)) => {
            let m = by_member.ok_or_else(|| {
                AppError::invalid(format!("找不到成员编号「{mid}」（出演者「{role_lbl}」），请先刷新核对班底"))
            })?;
            if m.actor_id != aid {
                return Err(AppError::invalid(format!(
                    "出演者「{role_lbl}」的成员编号「{mid}」对应演员「{}」，与提交的 actorId「{aid}」冲突，请刷新核对",
                    m.actor_id
                )));
            }
            Ok(m)
        }
        (Some(mid), None) => by_member.ok_or_else(|| {
            AppError::invalid(format!("找不到成员编号「{mid}」（出演者「{role_lbl}」），请先刷新核对班底"))
        }),
        (None, Some(aid)) => by_actor.ok_or_else(|| {
            AppError::invalid(format!("找不到演员编号「{aid}」（出演者「{role_lbl}」），禁止按姓名静默匹配"))
        }),
        (None, None) => unreachable!(),
    }
}

fn next_char_id(used_ids: &mut HashSet<String>) -> String {
    for n in 1u32..10000 {
        let candidate = format!("char-{n:03}");
        if used_ids.insert(candidate.clone()) {
            return candidate;
        }
    }
    let fallback = format!("char-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    used_ids.insert(fallback.clone());
    fallback
}

fn strict_array_or_empty(doc: &Value, key: &str, label: &str) -> AppResult<Vec<Value>> {
    match doc.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => Ok(arr.clone()),
        Some(_) => Err(AppError::invalid(format!("{label} 的 {key} 格式无效（须为 JSON 数组）"))),
    }
}

/// 纯内存严格校验并构造完整交接产物（零磁盘写入，发生任何冲突或格式损坏均提前阻断）。
pub fn prepare_cast_handoff(
    workspace_root: &Path,
    proj_dir: &Path,
    brief: &CampaignBrief,
    existing_bible: &Value,
) -> AppResult<Option<PreparedCastHandoff>> {
    if brief.cast_and_rights.is_empty() {
        return Ok(None);
    }
    let drama_dir = proj_dir.join("drama");
    let styled_path = drama_dir.join("styled_assets.json");
    let mut styled = read_json_object_strict(&styled_path, "drama/styled_assets.json")?
        .unwrap_or_else(|| json!({"character_sheets": [], "scene_sheets": [], "prop_sheets": []}));
    let mut sheets = strict_array_or_empty(&styled, "character_sheets", "drama/styled_assets.json")?;
    let mut bible_chars = strict_array_or_empty(existing_bible, "characters", "story_bible.json")?;
    let mut cast: BTreeMap<String, Booking> = if drama_dir.exists() { casting::read(&drama_dir)? } else { BTreeMap::new() };

    let mut used_ids: HashSet<String> = sheets
        .iter()
        .filter_map(|r| r.get("asset_id").and_then(Value::as_str).map(String::from))
        .chain(cast.keys().cloned())
        .chain(bible_chars.iter().filter_map(|c| c.get("asset_id").and_then(Value::as_str).map(String::from)))
        .collect();

    let ips = list_ip_profiles(workspace_root)?;
    let primary_ip = brief.identity.primary_ip_id.as_deref().and_then(|id| ips.iter().find(|p| p.id == id));

    let mut resolved = Vec::with_capacity(brief.cast_and_rights.len());
    let mut seen_roles = HashSet::new();
    let mut seen_assets = HashSet::new();

    for entry in &brief.cast_and_rights {
        let role_name = entry.role_name.trim().to_string();
        if role_name.is_empty() {
            return Err(AppError::invalid("Brief 班底中存在空角色名，请先补充本剧角色名"));
        }
        if !seen_roles.insert(role_name.clone()) {
            return Err(AppError::invalid(format!("Brief 班底存在重复角色名「{role_name}」，请核对后重试")));
        }
        let is_new_only = entry.cast_mode == "new_character"
            && entry.actor_id.as_deref().map(str::trim).unwrap_or("").is_empty()
            && entry.member_id.as_deref().map(str::trim).unwrap_or("").is_empty();

        let item = if is_new_only {
            let existing_new_id = sheets.iter().find_map(|r| {
                let rid = r.get("asset_id").and_then(Value::as_str)?;
                let same_name = r.get("name").and_then(Value::as_str) == Some(role_name.as_str());
                let is_orig = r.get("cast_mode").and_then(Value::as_str) == Some("new_character");
                (same_name && is_orig && !cast.contains_key(rid)).then(|| rid.to_string())
            });
            let asset_id = existing_new_id.unwrap_or_else(|| next_char_id(&mut used_ids));
            ResolvedCast {
                asset_id, actor_id: String::new(), member_id: None, stage_name: String::new(),
                role_name, non_human: entry.non_human, cast_mode: "new_character".into(),
                appearance: String::new(), performance: String::new(), role_desc: "本剧原创角色".into(),
                portrait_authorized: entry.portrait_authorized, voice_authorized: entry.voice_authorized,
                channel_authorized: entry.channel_authorized, valid_until: entry.valid_until.clone(), revoked: entry.revoked,
            }
        } else {
            let m = find_member_strict(&ips, primary_ip, entry)?;
            let stage_name = if m.stage_name.trim().is_empty() { m.name.clone() } else { m.stage_name.trim().to_string() };
            let mode = if entry.cast_mode.trim().is_empty() { "self".to_string() } else { entry.cast_mode.trim().to_string() };
            let existing_bound_id = cast.iter().find_map(|(aid, b)| {
                let actor_ok = b.actor_id == m.actor_id;
                let member_ok = b.member_id.as_deref().is_none_or(|mid| mid == m.id);
                (actor_ok && member_ok).then(|| aid.clone())
            });
            let asset_id = existing_bound_id.unwrap_or_else(|| next_char_id(&mut used_ids));
            let role_desc = if mode == "role" {
                format!("由固定演员「{stage_name}」饰演「{role_name}」")
            } else if !m.role.trim().is_empty() {
                m.role.clone()
            } else {
                "固定班底角色".into()
            };
            ResolvedCast {
                asset_id, actor_id: m.actor_id.clone(), member_id: Some(m.id.clone()), stage_name,
                role_name, non_human: entry.non_human || m.is_non_human, cast_mode: mode,
                appearance: m.appearance.clone(), performance: m.performance.clone(), role_desc,
                portrait_authorized: entry.portrait_authorized, voice_authorized: entry.voice_authorized,
                channel_authorized: entry.channel_authorized, valid_until: entry.valid_until.clone(), revoked: entry.revoked,
            }
        };
        if !seen_assets.insert(item.asset_id.clone()) {
            return Err(AppError::invalid(format!("Brief 班底中同一演员/成员「{}」被重复登记", item.role_name)));
        }
        resolved.push(item);
    }

    // 严格冲突检测：同名旧卡（含未绑定选角的旧卡与绑定他人的旧卡）及总纲同名无映射手工角色，一律在写盘前阻断
    for item in &resolved {
        for row in &sheets {
            let row_id = row.get("asset_id").and_then(Value::as_str).unwrap_or("");
            let row_name = row.get("name").and_then(Value::as_str).unwrap_or("");
            if row_name == item.role_name && row_id != item.asset_id {
                let reason = match cast.get(row_id) {
                    Some(other) => format!(
                        "作品中角色名「{}」（编号 {row_id}）已绑定另一位演员（{}），请先修改角色名或解除旧绑定",
                        item.role_name, other.stage_name
                    ),
                    None => format!(
                        "作品中已存在未绑定的同名旧角色卡「{}」（编号 {row_id}），为避免重复建卡或覆盖手工设定，请先在定妆室复用该卡、改名或取消",
                        item.role_name
                    ),
                };
                return Err(AppError::invalid(reason));
            }
        }
        for c in &bible_chars {
            let c_id = c.get("asset_id").and_then(Value::as_str).unwrap_or("");
            let c_name = c.get("name").and_then(Value::as_str).unwrap_or("");
            if c_name == item.role_name && c_id != item.asset_id {
                return Err(AppError::invalid(format!(
                    "故事总纲中已存在未映射的同名手工角色「{}」，为保护其手工设定（如履历/别名），请先显式关联、改名或取消",
                    item.role_name
                )));
            }
        }
    }

    for item in &resolved {
        let prompt = format!(
            "{}（{}）。{}，禁止自动套用未授权合拍参考图为单人锁图",
            item.role_name,
            if item.non_human { "非人角色原型设定" } else { "角色定妆设定" },
            if item.appearance.trim().is_empty() { "按本剧 Brief 视觉设定生成" } else { item.appearance.trim() }
        );
        if let Some(existing) = sheets.iter_mut().find(|r| r.get("asset_id").and_then(Value::as_str) == Some(item.asset_id.as_str())) {
            if let Some(obj) = existing.as_object_mut() {
                obj.insert("name".into(), json!(item.role_name));
                obj.insert("role".into(), json!(item.role_desc));
                obj.insert("non_human".into(), json!(item.non_human));
                obj.insert("cast_mode".into(), json!(item.cast_mode));
                if !item.appearance.trim().is_empty() && obj.get("appearance").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                    obj.insert("appearance".into(), json!(item.appearance));
                }
            }
        } else {
            sheets.push(json!({
                "asset_id": item.asset_id, "name": item.role_name, "role": item.role_desc,
                "appearance": item.appearance, "non_human": item.non_human,
                "cast_mode": item.cast_mode, "primary_sheet_prompt": prompt, "outfit_variants": [],
            }));
        }

        if !item.actor_id.is_empty() {
            let prev = cast.get(&item.asset_id);
            let same_actor = prev.is_some_and(|p| p.actor_id == item.actor_id);
            let keep_rev = same_actor
                && prev.is_some_and(|p| {
                    p.role_name == item.role_name
                        && p.stage_name == item.stage_name
                        && p.non_human == item.non_human
                        && p.mode == item.cast_mode
                        && p.portrait_authorized == Some(item.portrait_authorized)
                        && p.voice_authorized == Some(item.voice_authorized)
                        && p.channel_authorized == Some(item.channel_authorized)
                        && p.valid_until == item.valid_until
                        && p.revoked == item.revoked
                });
            cast.insert(item.asset_id.clone(), Booking {
                actor_id: item.actor_id.clone(), member_id: item.member_id.clone(),
                stage_name: item.stage_name.clone(), role_name: item.role_name.clone(),
                performance: item.performance.clone(), non_human: item.non_human, mode: item.cast_mode.clone(),
                portrait: if same_actor { prev.and_then(|p| p.portrait.clone()) } else { None },
                voice: if same_actor { prev.map(|p| p.voice.clone()).unwrap_or_default() } else { String::new() },
                revision: if keep_rev {
                    prev.map(|p| p.revision.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
                } else {
                    uuid::Uuid::new_v4().to_string()
                },
                portrait_authorized: Some(item.portrait_authorized),
                voice_authorized: Some(item.voice_authorized),
                channel_authorized: Some(item.channel_authorized),
                valid_until: item.valid_until.clone(), revoked: item.revoked,
            });
        }

        // 仅按 asset_id 合并受系统管理字段，完整保留手工编写的 history / aliases 等字段
        if let Some(existing_c) = bible_chars.iter_mut().find(|c| c.get("asset_id").and_then(Value::as_str) == Some(item.asset_id.as_str())) {
            if let Some(obj) = existing_c.as_object_mut() {
                obj.insert("name".into(), json!(item.role_name));
                obj.insert("role".into(), json!(item.role_desc));
                obj.insert("non_human".into(), json!(item.non_human));
                if !item.appearance.trim().is_empty() && obj.get("appearance").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                    obj.insert("appearance".into(), json!(item.appearance));
                }
            }
        } else {
            bible_chars.push(json!({
                "asset_id": item.asset_id, "name": item.role_name, "role": item.role_desc,
                "non_human": item.non_human, "appearance": item.appearance,
            }));
        }
    }

    if let Some(obj) = styled.as_object_mut() {
        if let Some(ip_id) = &brief.identity.primary_ip_id {
            obj.entry("ip_id".to_string()).or_insert_with(|| json!(ip_id));
        }
        obj.insert("character_sheets".into(), Value::Array(sheets));
        obj.entry("scene_sheets".to_string()).or_insert_with(|| json!([]));
        obj.entry("prop_sheets".to_string()).or_insert_with(|| json!([]));
    }
    Ok(Some(PreparedCastHandoff {
        styled_assets: styled,
        casting_json: json!(cast),
        bible_characters: Value::Array(bible_chars),
    }))
}
