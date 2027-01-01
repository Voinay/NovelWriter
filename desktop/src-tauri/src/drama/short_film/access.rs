//! 短片工作流准入校验、商业 Brief 同步/防过期核验与确定性红线检查。
//!
//! 关键不变量：
//! 1. 严禁 `serial_novel`、历史无模式、`unknown_readonly`、`metadata_conflict` 与 `copy_only` 进入短片写操作；
//! 2. 活动项目发请求或采纳前强制核对当前 Brief 未过期；同步 Brief 时真正更新时长、声音、目标、原话与事实，保留独立手写且绝不复活已撤销事实；
//! 3. 素材与原话仅用 `trim` 判空，完整保留原始字节。

use serde_json::json;
use std::collections::HashSet;
use std::path::Path;

use super::store::SaveShortFilmCommissionInput;
use super::{
    BriefSyncState, ShortFilmCommission, ShortFilmConstraints, ShortFilmMaterial,
    ShortFilmMaterialInput, SourceBriefRef,
};
use crate::drama::campaign::brief::{read_brief_revision, read_latest_brief, validate_brief};
use crate::drama::campaign::checks::check_content_against_brief;
use crate::drama::campaign::locks::read_json_object_strict;
use crate::drama::campaign::BriefRevisionRecord;
use crate::novel::storage::list_chapter_numbers;
use crate::novel::workspace_descriptor::{describe_workspace, WorkspaceDescriptor};
use crate::response::{AppError, AppResult};

/// 校验并规范化新建普通短片时的可选 `story_type`（拒绝 `copy_only` 及未知值）。
pub fn normalize_short_film_story_type(raw: Option<&str>) -> AppResult<&'static str> {
    match raw.map(str::trim).unwrap_or("") {
        "" | "unit_story" => Ok("unit_story"),
        "merch_soul" => Ok("merch_soul"),
        "brand_creative" => Ok("brand_creative"),
        "holiday_promo" => Ok("holiday_promo"),
        "copy_only" => Err(AppError::invalid("纯文案（copy_only）不支持启用短片方案，请走原有纯文案草稿")),
        other => Err(AppError::invalid(format!("不支持的短片故事类型：{other}"))),
    }
}

/// 严格读取项目元数据与工作区描述（损坏 JSON 立刻拒绝，绝不按空项目处理）。
pub fn inspect_project_workspace(proj_dir: &Path) -> AppResult<WorkspaceDescriptor> {
    let meta = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?
        .unwrap_or_else(|| json!({}));
    let bible = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?
        .unwrap_or_else(|| json!({}));
    Ok(describe_workspace(proj_dir, &meta, &bible, list_chapter_numbers(proj_dir).len()))
}

/// 校验项目是否合法允许打开/编辑短片工作区，并在有版本化 Brief 时返回当前最新有效 Brief。
pub fn verify_short_film_access(
    proj_dir: &Path,
    require_enabled: bool,
    expected_brief_rev: Option<u32>,
) -> AppResult<(WorkspaceDescriptor, Option<BriefRevisionRecord>)> {
    let ws = inspect_project_workspace(proj_dir)?;
    if ws.metadata_conflict {
        return Err(AppError::invalid(
            ws.blocked_reasons
                .get("write")
                .cloned()
                .unwrap_or_else(|| "项目元数据冲突，禁止进入短片方案".into()),
        ));
    }
    if ws.project_mode == "unknown_readonly" {
        return Err(AppError::invalid("未知只读项目模式，禁止进入短片方案"));
    }
    if ws.project_mode == "serial_novel" {
        return Err(AppError::invalid("长篇连载项目（serial_novel）禁止写入短片方案，请新建独立短片项目"));
    }
    if ws.delivery_kind == "copy_only" || ws.story_type.as_deref() == Some("copy_only") {
        return Err(AppError::invalid("纯文案项目（copy_only）禁止启用短片方案，请先另立短片目标"));
    }
    if !matches!(ws.project_mode.as_str(), "ip_story" | "commercial_campaign") {
        return Err(AppError::invalid(format!("项目模式「{}」不支持短片方案", ws.project_mode)));
    }
    let latest_brief = read_latest_brief(proj_dir);
    if ws.project_mode == "commercial_campaign" && latest_brief.is_none() {
        return Err(AppError::invalid("商业活动项目尚未保存有效 Brief，请先保存 Brief 后再打开短片方案"));
    }
    if let Some(ref rec) = latest_brief {
        let _ = validate_brief(&rec.brief)?;
        if let Some(exp) = expected_brief_rev {
            if rec.revision != exp {
                return Err(AppError::invalid(format!(
                    "活动 Brief 已更新至 rev {}（预期 rev {exp}），请刷新核对最新 Brief 后再操作",
                    rec.revision
                )));
            }
        }
    } else if expected_brief_rev.is_some() {
        return Err(AppError::invalid("当前项目并无版本化 Brief，无法校验 expectedBriefRev"));
    }
    if require_enabled && !ws.short_film_enabled {
        return Err(AppError::invalid("该项目尚未启用短片方案，请先从立项或活动入口显式打开"));
    }
    Ok((ws, latest_brief))
}

/// 发请求或采纳前强校验：若委托关联活动 Brief 或项目存在活动 Brief，必须与最新有效 Brief 一致。
pub fn ensure_commission_brief_current(
    ws: &WorkspaceDescriptor,
    comm: &ShortFilmCommission,
    latest_brief: Option<&BriefRevisionRecord>,
) -> AppResult<()> {
    match (&comm.source_brief_ref, latest_brief) {
        (Some(link), Some(cur)) => {
            if cur.revision != link.brief_rev || cur.brief_hash != link.brief_hash {
                return Err(AppError::invalid(format!(
                    "活动 Brief 已更新至 rev {}（当前短片委托仍基于 rev {}），请先同步最新 Brief 后再继续",
                    cur.revision, link.brief_rev
                )));
            }
            Ok(())
        }
        (Some(link), None) => Err(AppError::invalid(format!(
            "原关联的活动 Brief rev {} 已缺失，无法继续，请核对项目状态",
            link.brief_rev
        ))),
        (None, Some(cur)) if ws.project_mode == "commercial_campaign" => Err(AppError::invalid(format!(
            "商业活动项目已有最新 Brief rev {}，当前短片委托未绑定，请先同步最新 Brief",
            cur.revision
        ))),
        _ => Ok(()),
    }
}

fn dedup_filtered(items: impl IntoIterator<Item = String>, revoked: &HashSet<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let key = item.trim().to_string();
        if key.is_empty() || revoked.contains(&key) || !seen.insert(key) {
            continue;
        }
        out.push(item);
    }
    out
}

/// 按最新有效 Brief 真正同步时长、声音、目标、原话与事实，保留独立手写且绝不复活已撤销事实。
pub fn merge_synced_commission_fields(
    proj_dir: &Path,
    prev: &ShortFilmCommission,
    input: &SaveShortFilmCommissionInput,
    ws_mode: &str,
    latest_brief: &BriefRevisionRecord,
) -> ShortFilmCommission {
    let prev_brief = prev
        .source_brief_ref
        .as_ref()
        .and_then(|r| read_brief_revision(proj_dir, r.brief_rev));
    let b = &latest_brief.brief;
    let base_c = input.constraints.clone().unwrap_or_else(|| prev.constraints.clone());

    let mut revoked_vec = prev.constraints.explicitly_revoked.clone();
    for r in &base_c.explicitly_revoked {
        if !revoked_vec.iter().any(|x| x.trim() == r.trim()) {
            revoked_vec.push(r.clone());
        }
    }
    let revoked_set: HashSet<String> = revoked_vec.iter().map(|s| s.trim().to_string()).collect();

    let old_hard: HashSet<String> = prev_brief
        .as_ref()
        .map(|pb| pb.brief.locked_story_facts.iter().map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();
    let old_cited: HashSet<String> = prev_brief
        .as_ref()
        .map(|pb| pb.brief.lasting_requirements.iter().map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();

    let custom_hard = base_c.hard_keep.into_iter().filter(|s| !old_hard.contains(s.trim()));
    let custom_cited = base_c.accurate_if_cited.into_iter().filter(|s| !old_cited.contains(s.trim()));
    let merged_constraints = ShortFilmConstraints {
        hard_keep: dedup_filtered(b.locked_story_facts.iter().cloned().chain(custom_hard), &revoked_set),
        accurate_if_cited: dedup_filtered(b.lasting_requirements.iter().cloned().chain(custom_cited), &revoked_set),
        explicitly_revoked: revoked_vec,
        creative_freedom: base_c.creative_freedom,
    };

    // 保留用户独立手写原话；仅当此前未改写旧 Brief 原话且本次未手改时，同步新 Brief 原话
    let user_edited_now = input.raw_request != prev.raw_request && !input.raw_request.trim().is_empty();
    let prev_was_custom = prev_brief
        .as_ref()
        .is_some_and(|pb| !prev.raw_request.trim().is_empty() && prev.raw_request != pb.brief.summary_prompt);
    let synced_raw_request = if user_edited_now {
        input.raw_request.clone()
    } else if prev_was_custom {
        prev.raw_request.clone()
    } else {
        b.summary_prompt.clone()
    };

    let synced_title = match input.title.as_deref() {
        Some(t) if !t.trim().is_empty() && t != prev.title => t.to_string(),
        _ if !b.identity.title.trim().is_empty() => b.identity.title.clone(),
        _ => prev.title.clone(),
    };
    let synced_goal = if input.delivery_goal != prev.delivery_goal && input.delivery_goal.is_some() {
        input.delivery_goal
    } else {
        b.adaptation_goal.or(input.delivery_goal)
    };
    let synced_lang = if !b.identity.content_language.trim().is_empty() {
        b.identity.content_language.clone()
    } else {
        prev.content_language.clone()
    };

    ShortFilmCommission {
        revision: prev.revision + 1,
        commission_hash: String::new(),
        saved_at: String::new(),
        title: synced_title,
        story_type: Some(b.identity.story_type.clone()),
        raw_request: synced_raw_request,
        materials: if input.materials.is_empty() { prev.materials.clone() } else { normalize_materials(&input.materials) },
        auth_scope: input.auth_scope,
        delivery_goal: synced_goal,
        target_duration_sec: b.duration_budget.delivery_target_sec,
        duration_mode: b.duration_budget.duration_mode,
        sound: Some(b.sound.clone()),
        enabled_skill_ids: input.enabled_skill_ids.clone(),
        content_language: synced_lang,
        constraints: merged_constraints,
        ip_binding: prev.ip_binding.clone(),
        source_brief_ref: Some(SourceBriefRef {
            brief_rev: latest_brief.revision,
            brief_hash: latest_brief.brief_hash.clone(),
            project_mode: ws_mode.to_string(),
        }),
    }
}

/// 构造活动 Brief 只读同步状态（绝不修改任何文件）。
pub fn build_brief_sync_state(
    proj_dir: &Path,
    commission: Option<&ShortFilmCommission>,
) -> BriefSyncState {
    let linked_ref: Option<&SourceBriefRef> = commission.and_then(|c| c.source_brief_ref.as_ref());
    let latest = read_latest_brief(proj_dir);
    match (linked_ref, latest) {
        (Some(link), Some(cur)) => {
            let valid = validate_brief(&cur.brief).is_ok();
            let outdated = cur.revision != link.brief_rev || cur.brief_hash != link.brief_hash;
            let msg = if !valid {
                Some(format!("当前最新 Brief rev {} 存在校验冲突，请先在活动面板修复", cur.revision))
            } else if outdated {
                Some(format!(
                    "活动 Brief 已更新至 rev {}（当前短片委托引用 rev {}），请先同步最新 Brief 后再继续",
                    cur.revision, link.brief_rev
                ))
            } else {
                None
            };
            BriefSyncState {
                linked: true,
                linked_brief_rev: Some(link.brief_rev),
                latest_brief_rev: Some(cur.revision),
                outdated,
                latest_brief_valid: valid,
                message: msg,
            }
        }
        (Some(link), None) => BriefSyncState {
            linked: true,
            linked_brief_rev: Some(link.brief_rev),
            latest_brief_rev: None,
            outdated: true,
            latest_brief_valid: false,
            message: Some("找不到原引用的活动 Brief 快照，请核对项目目录".into()),
        },
        (None, Some(cur)) => BriefSyncState {
            linked: false,
            linked_brief_rev: None,
            latest_brief_rev: Some(cur.revision),
            outdated: false,
            latest_brief_valid: validate_brief(&cur.brief).is_ok(),
            message: None,
        },
        (None, None) => BriefSyncState::default(),
    }
}

/// 仅用 `trim` 判空，完整保留每条参考资料的原始字节并计算原始字节 SHA-256。
pub fn normalize_materials(items: &[ShortFilmMaterialInput]) -> Vec<ShortFilmMaterial> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.content.trim().is_empty())
        .map(|(idx, item)| {
            let label = if item.label.trim().is_empty() {
                format!("资料 {}", idx + 1)
            } else {
                item.label.clone()
            };
            ShortFilmMaterial {
                material_id: format!("mat-{:02}", idx + 1),
                label,
                kind: item
                    .kind
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("source_text")
                    .to_string(),
                content_sha256: super::text_sha256(&item.content),
                content: item.content.clone(),
            }
        })
        .collect()
}

/// 对单份候选执行确定性核查（商业 Brief 红线/禁词/逐字卖点 + 短片声画与撤销词提醒）。
pub fn check_candidate_deterministic(
    working_title: Option<&str>,
    idea_line: Option<&str>,
    synopsis: &str,
    commission: &ShortFilmCommission,
    linked_brief: Option<&BriefRevisionRecord>,
) -> Vec<String> {
    let mut findings = Vec::new();
    let combined = format!("{}\n{}\n{}", working_title.unwrap_or(""), idea_line.unwrap_or(""), synopsis);
    if let Some(rec) = linked_brief {
        let (hard, warn) = check_content_against_brief(working_title.unwrap_or(""), &combined, "", 0, &rec.brief);
        findings.extend(hard.into_iter().map(|h| format!("[阻断] {h}")));
        findings.extend(warn);
    } else if let Some(sound) = &commission.sound {
        if sound.no_dialogue && (combined.contains('“') || combined.contains('「') || combined.contains('"')) {
            findings.push("委托要求无对白，正文中出现引号语句，请确认非角色出声台词".into());
        }
        if sound.no_character_voice {
            for cue in ["笑道", "笑声", "鸣叫", "喊道", "欢呼", "哼唱", "开口说"] {
                if combined.contains(cue) {
                    findings.push(format!("委托要求无角色发声，正文含发声描写「{cue}」，请核对"));
                    break;
                }
            }
        }
    }
    for revoked in &commission.constraints.explicitly_revoked {
        let r = revoked.trim();
        if !r.is_empty() && combined.contains(r) {
            findings.push(format!("[注意] 出现已明确撤销的要求词：「{r}」"));
        }
    }
    findings
}
