//! Rust 侧统一工作区描述器 —— 按项目元信息、圣经、Brief 与实时来源完整性派生双轨路由与操作许可。
//!
//! 关键不变量：
//! 1. 历史长篇小说无 `project_mode` 字段时默认走 `serial_novel`，绝不展示商业表单；
//! 2. 拥有版本化 Brief 的正式活动项目仅信任 `approval_current.json`，并实时校验批准来源文件的字节摘要；
//! 3. 批准后手改 `ch_001.md` 或缺失独立批准文件时，保留编辑能力，但严禁按旧批准身份送入分镜/有声书/导出。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::novel::storage::read_json_opt;

#[path = "workspace_routing.rs"]
pub mod routing;
pub use routing::{ensure_project_writable, ensure_workspace_action, WorkspaceRouting};

/// 跨前后端共享的项目工作区能力描述（由 Rust 单源派生）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDescriptor {
    pub project_id: String,
    pub project_mode: String,
    pub story_type: Option<String>,
    pub source_kind: String,
    pub delivery_kind: String,
    pub workflow_status: String,
    pub ip_id: Option<String>,
    pub ip_name: Option<String>,
    pub co_ip_ids: Vec<String>,
    pub current_brief_rev: Option<u32>,
    pub approved_brief_rev: Option<u32>,
    pub approved_pitch_id: Option<String>,
    pub approved_delivery_id: Option<String>,
    pub approval_stale: bool,
    pub has_readable_script: bool,
    pub is_legacy_compat: bool,
    pub metadata_conflict: bool,
    pub missing_fields: Vec<String>,
    pub allowed_actions: Vec<String>,
    pub blocked_reasons: BTreeMap<String, String>,
    #[serde(default)]
    pub short_film_enabled: bool,
    #[serde(default)]
    pub has_short_film_draft: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_film_selected_id: Option<String>,
    #[serde(default)]
    pub routing: WorkspaceRouting,
}

fn non_empty_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn str_any<'a>(v: &'a Value, camel: &str, snake: &str) -> Option<&'a str> {
    non_empty_str(v, camel).or_else(|| non_empty_str(v, snake))
}

fn u32_any(v: &Value, camel: &str, snake: &str) -> Option<u32> {
    v.get(camel).or_else(|| v.get(snake)).and_then(Value::as_u64).map(|n| n as u32)
}

fn str_vec(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

fn latest_rev_in(dir: &Path, prefix: &str) -> Option<u32> {
    fs::read_dir(dir).ok()?.flatten().filter_map(|e| {
        let name = e.file_name().to_str()?.to_string();
        name.strip_prefix(prefix)?.strip_suffix(".json")?.parse::<u32>().ok()
    }).max()
}

fn is_known_mode(mode: &str) -> bool {
    matches!(mode, "serial_novel" | "ip_story" | "commercial_campaign")
}

/// 校验正式批准记录与其磁盘来源文件的字节完整性，区分“当前批准稿”与“批准后手改未批稿”。
fn verify_live_approval_source(proj_dir: &Path, approval_doc: &Value) -> Result<(), String> {
    let batch_id = str_any(approval_doc, "batchId", "batch_id").unwrap_or("");
    let src_rel = str_any(approval_doc, "sourceRelPath", "source_rel_path").unwrap_or("");
    let src_sha = str_any(approval_doc, "sourceSha256", "source_sha256").unwrap_or("");
    if batch_id.is_empty() || src_rel.is_empty() || src_sha.is_empty() {
        return Err("旧版批准记录缺少批次号或来源摘要，请针对最新 Brief 重新复核批准后再送下游生产".into());
    }
    let bytes = fs::read(proj_dir.join(src_rel))
        .map_err(|_| format!("找不到已批准来源文件 {src_rel}，请重新确认批准后再送下游生产"))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != src_sha {
        return Err("已批准正文在批准后被手改，当前为未批工作稿；可继续编辑修订，但禁止按旧批准身份送入分镜、有声书或对外导出，请重新确认批准".into());
    }
    Ok(())
}

/// 从磁盘项目目录只读构建权威工作区描述（绝不触发写入或模型调用）。
pub fn describe_workspace(
    proj_dir: &Path,
    meta: &Value,
    bible: &Value,
    chapter_count: usize,
) -> WorkspaceDescriptor {
    let slug = proj_dir.file_name().and_then(|s| s.to_str()).unwrap_or("project");
    let project_id = non_empty_str(meta, "project_id").unwrap_or(slug).to_string();
    let meta_mode = non_empty_str(meta, "project_mode");
    let bible_mode = non_empty_str(bible, "project_mode");
    let meta_ip = non_empty_str(meta, "ip_id");
    let bible_ip = non_empty_str(bible, "ip_id");

    let mut missing_fields = Vec::new();
    let mut blocked_reasons = BTreeMap::new();

    let mode_conflict = meta_mode.is_some() && bible_mode.is_some() && meta_mode != bible_mode;
    let ip_conflict = meta_ip.is_some() && bible_ip.is_some() && meta_ip != bible_ip;
    let metadata_conflict = mode_conflict || ip_conflict;

    let raw_mode = meta_mode.or(bible_mode).unwrap_or("serial_novel");
    let unknown_mode = !is_known_mode(raw_mode);
    let project_mode = if unknown_mode { "unknown_readonly".to_string() } else { raw_mode.to_string() };

    let story_type = non_empty_str(meta, "story_type").or_else(|| non_empty_str(bible, "story_type")).map(String::from);
    let ip_id = meta_ip.or(bible_ip).map(String::from);
    let ip_name = non_empty_str(meta, "ip_name").or_else(|| non_empty_str(bible, "ip_name")).map(String::from);
    let co_ip_ids = str_vec(meta, "co_ip_ids");

    let current_brief_rev = latest_rev_in(&proj_dir.join("state").join("brief"), "rev_");
    let latest_pitch_rev = latest_rev_in(&proj_dir.join("state").join("pitches"), "rev_");
    let has_versioned_brief = current_brief_rev.is_some();
    let approval_doc = read_json_opt(&proj_dir.join("state").join("pitches").join("approval_current.json"));

    let meta_claims_approval = non_empty_str(meta, "approved_pitch_id").is_some()
        || meta.get("approved_brief_rev").and_then(Value::as_u64).is_some();
    let approval_missing_with_meta = has_versioned_brief && approval_doc.is_none() && meta_claims_approval;

    let approved_brief_rev = approval_doc
        .as_ref()
        .and_then(|d| u32_any(d, "briefRev", "brief_rev"))
        .or_else(|| if has_versioned_brief { None } else { meta.get("approved_brief_rev").and_then(Value::as_u64).map(|v| v as u32) });
    let approved_pitch_id = approval_doc
        .as_ref()
        .and_then(|d| str_any(d, "pitchId", "pitch_id"))
        .or_else(|| if has_versioned_brief { None } else { non_empty_str(meta, "approved_pitch_id") })
        .map(String::from);
    let approved_delivery_id = approval_doc
        .as_ref()
        .and_then(|d| str_any(d, "deliveryId", "delivery_id"))
        .or_else(|| if has_versioned_brief { None } else { non_empty_str(meta, "approved_delivery_id") })
        .map(String::from);

    let approval_revoked = approval_doc.as_ref().and_then(|d| d["revoked"].as_bool()).unwrap_or(false);
    let brief_outdated = match (current_brief_rev, approved_brief_rev) {
        (Some(cur), Some(app)) => cur > app,
        _ => false,
    };
    let source_integrity_err = if has_versioned_brief && !approval_revoked && !brief_outdated {
        approval_doc.as_ref().and_then(|doc| verify_live_approval_source(proj_dir, doc).err())
    } else {
        None
    };
    let source_edited_unapproved = source_integrity_err.is_some();
    let approval_stale = approval_revoked || brief_outdated || approval_missing_with_meta || source_edited_unapproved;

    let brief_delivery_kind = current_brief_rev.and_then(|r| {
        read_json_opt(&proj_dir.join("state").join("brief").join(format!("rev_{r:04}.json"))).and_then(|b| {
            b.pointer("/brief/durationBudget/deliveryKind")
                .or_else(|| b.pointer("/durationBudget/deliveryKind"))
                .or_else(|| b.pointer("/duration_budget/delivery_kind"))
                .and_then(Value::as_str)
                .map(String::from)
        })
    });
    let approval_delivery_kind = approval_doc.as_ref().and_then(|d| str_any(d, "deliveryKind", "delivery_kind")).map(String::from);
    let delivery_kind = if project_mode == "serial_novel" {
        "serial_chapters".to_string()
    } else if let Some(dk) = brief_delivery_kind.or_else(|| non_empty_str(meta, "delivery_kind").map(String::from)).or(approval_delivery_kind) {
        dk
    } else if story_type.as_deref() == Some("copy_only") {
        "copy_only".to_string()
    } else {
        "short_story_and_copy".to_string()
    };

    let has_approved_copy = approval_doc
        .as_ref()
        .and_then(|d| str_any(d, "promoCopySnapshotRel", "promo_copy_snapshot_rel"))
        .is_some_and(|rel| proj_dir.join(rel).is_file())
        || approved_delivery_id.as_ref().is_some_and(|id| proj_dir.join("state").join("deliveries").join(id).join("approved_copy.md").is_file());

    let is_copy_only = delivery_kind == "copy_only" || story_type.as_deref() == Some("copy_only");
    let sf_eligible = matches!(project_mode.as_str(), "ip_story" | "commercial_campaign")
        && !metadata_conflict && !unknown_mode && !is_copy_only;
    let (sf_manifest_present, sf_manifest_corrupted, short_film_enabled, sf_comm_rev) = if sf_eligible {
        use crate::drama::short_film::store::{inspect_manifest_status, ManifestStatus as MS};
        match inspect_manifest_status(proj_dir) {
            MS::Missing => (false, false, false, 0),
            MS::Corrupted => (false, true, false, 0),
            MS::Valid { enabled, current_commission_rev } => (true, false, enabled, current_commission_rev),
        }
    } else { (false, false, false, 0) };
    let sf_sel = short_film_enabled.then(|| read_json_opt(&proj_dir.join("state/short_film/selections/current.json"))).flatten();
    let has_short_film_draft = short_film_enabled && sf_comm_rev > 0;
    let short_film_selected_id = short_film_enabled.then(|| sf_sel.as_ref().filter(|s| s["revoked"] != true).and_then(|s| s["selectionId"].as_str()).map(String::from)).flatten();
    let only_bible_ip = meta_mode.is_none() && bible_mode.is_some_and(|m| m != "serial_novel");
    let is_ip_track = matches!(project_mode.as_str(), "ip_story" | "commercial_campaign");
    let standalone_film = short_film_enabled && !sf_manifest_corrupted && !is_copy_only
        && chapter_count == 0 && current_brief_rev.is_none()
        && project_mode == "ip_story" && meta["short_film_enabled"] == true;
    let is_legacy_compat = is_ip_track && (current_brief_rev.is_none() || only_bible_ip) && !standalone_film;

    if is_ip_track && !standalone_film {
        if only_bible_ip { missing_fields.push("project.json 缺少 project_mode（仅故事圣经标注为 IP 模式，需人工核对）".into()); }
        if current_brief_rev.is_none() { missing_fields.push("缺少版本化 Brief（state/brief/rev_0001.json）".into()); }
        if approval_missing_with_meta { missing_fields.push("缺少独立批准记录 state/pitches/approval_current.json（元数据存在旧批准残留）".into()); }
        if non_empty_str(meta, "episode_idea").is_none() && non_empty_str(bible, "creative_intent").is_none() {
            missing_fields.push("缺少原始创作 Brief / episode_idea".into());
        }
    }

    let source_kind = if project_mode == "serial_novel" {
        if chapter_count > 0 { "chapters" } else { "draft_only" }
    } else if is_legacy_compat && chapter_count > 0 {
        "legacy_ip_compat"
    } else if source_edited_unapproved && chapter_count > 0 {
        "edited_unapproved"
    } else if delivery_kind == "copy_only" && has_approved_copy && !approval_stale {
        "approved_copy"
    } else if chapter_count > 0 && approved_pitch_id.is_some() && !approval_stale {
        "approved_story"
    } else if chapter_count > 0 {
        "chapters"
    } else {
        "draft_only"
    }
    .to_string();

    let meta_wf = non_empty_str(meta, "workflow_state");
    let workflow_status = if metadata_conflict {
        "conflict_readonly"
    } else if unknown_mode {
        "unknown_readonly"
    } else if sf_manifest_corrupted {
        "corrupt_readonly"
    } else if project_mode == "serial_novel" {
        if chapter_count > 0 { "active_serial" } else { "draft" }
    } else if approval_revoked {
        "revoked"
    } else if approval_missing_with_meta {
        "approval_missing"
    } else if source_edited_unapproved {
        "source_edited_unapproved"
    } else if brief_outdated && approved_pitch_id.is_some() {
        "approval_stale"
    } else if meta_wf == Some("published") && !approval_stale && approved_pitch_id.is_some() {
        "published"
    } else if meta_wf == Some("exported") && !approval_stale && approved_pitch_id.is_some() {
        "exported"
    } else if is_legacy_compat && chapter_count > 0 {
        "legacy_compat"
    } else if approved_pitch_id.is_some() && !approval_stale {
        "approved"
    } else if latest_pitch_rev.is_some() {
        "pitches_ready"
    } else {
        "draft"
    }
    .to_string();

    let has_readable_script = chapter_count > 0 && !is_copy_only && !approval_stale;
    let mut allowed_actions = Vec::new();
    let mut can_open_short_film = false;

    if metadata_conflict {
        blocked_reasons.insert("write".into(), "project.json 与 story_bible.json 的模式或 IP 标识冲突，已禁止自动覆盖，请先人工核对".into());
        blocked_reasons.insert("short_film".into(), "项目元数据冲突，已禁止启用短片方案".into());
    } else if unknown_mode {
        blocked_reasons.insert("write".into(), format!("当前版本不识别项目模式「{raw_mode}」，仅允许只读查看"));
        blocked_reasons.insert("short_film".into(), "未知只读项目模式，禁止启用短片方案".into());
    } else if sf_manifest_corrupted {
        blocked_reasons.insert("write".into(), "短片清单 state/short_film/manifest.json 已损坏，已切入只读保护模式，请核对或修复后再继续".into());
        blocked_reasons.insert("short_film".into(), "短片清单已损坏，请核对或恢复 state/short_film/manifest.json".into());
    } else if project_mode == "serial_novel" {
        allowed_actions.extend(["edit_chapters", "continue_serial", "polish_selection", "compile_drama", "audiobook", "export"].map(String::from));
        blocked_reasons.insert("short_film".into(), "长篇连载项目（serial_novel）走原有连载路径，不支持直接启用短片方案".into());
    } else {
        allowed_actions.extend(["save_brief", "generate_pitches", "approve_pitch", "polish_selection"].map(String::from));
        if is_copy_only {
            blocked_reasons.insert("short_film".into(), "纯文案项目（copy_only）不支持启用短片方案，请先另立短片目标".into());
        } else if sf_manifest_corrupted {
            blocked_reasons.insert("short_film".into(), "短片清单已损坏，请核对或恢复 state/short_film/manifest.json".into());
        } else if project_mode == "commercial_campaign" && current_brief_rev.is_none() {
            blocked_reasons.insert("short_film".into(), "商业活动项目需先保存有效 Brief 后再启用短片方案".into());
        } else {
            can_open_short_film = true;
            allowed_actions.push("short_film_open".into());
            if short_film_enabled {
                allowed_actions.extend(["short_film_edit", "short_film_generate", "short_film_select"].map(String::from));
            }
        }
        if chapter_count > 0 && !is_copy_only {
            allowed_actions.push("edit_chapters".into());
        }
        if approval_stale {
            let reason = if let Some(err) = source_integrity_err {
                err
            } else if approval_missing_with_meta {
                "缺少独立批准文件 state/pitches/approval_current.json，禁止仅凭 project.json 元数据残留送入下游生产，请重新确认批准".to_string()
            } else if approval_revoked {
                "当前批准已撤销，请针对最新 Brief 重新审阅并批准提案后再执行交付、分镜或有声书".to_string()
            } else {
                "Brief 已更新，旧批准已失效，请针对最新 Brief 重新审阅并批准提案后再执行交付、分镜或有声书".to_string()
            };
            for act in ["deliver", "compile_drama", "audiobook", "export"] {
                blocked_reasons.insert(act.into(), reason.clone());
            }
        } else {
            if approved_pitch_id.is_some() || (is_legacy_compat && chapter_count > 0) {
                allowed_actions.push("deliver".into());
            } else {
                blocked_reasons.insert("deliver".into(), "需先批准一份提案后才可生成正式交付包".into());
            }
            if has_readable_script && (approved_pitch_id.is_some() || is_legacy_compat) {
                allowed_actions.extend(["compile_drama", "audiobook", "export"].map(String::from));
            } else {
                blocked_reasons.insert("audiobook".into(), "纯文案或尚未批准可朗读正文，已阻断有声书生成".into());
                blocked_reasons.insert("compile_drama".into(), "尚无已批准的故事来源，请先批准短故事提案后再转分镜".into());
                blocked_reasons.insert("export".into(), "尚无已批准的故事来源，暂不可导出分镜工程包".into());
            }
        }
    }

    let routing = routing::derive_routing(routing::RoutingInputs {
        project_mode: &project_mode, is_copy_only, chapter_count, current_brief_rev, short_film_enabled, can_open_short_film,
        standalone_film, metadata_conflict, unknown_mode, sf_manifest_present, sf_manifest_corrupted, meta_short_film_flag: meta["short_film_enabled"] == true,
    });

    WorkspaceDescriptor {
        project_id, project_mode, story_type, source_kind, delivery_kind, workflow_status,
        ip_id, ip_name, co_ip_ids, current_brief_rev, approved_brief_rev, approved_pitch_id,
        approved_delivery_id, approval_stale, has_readable_script, is_legacy_compat,
        metadata_conflict, missing_fields, allowed_actions, blocked_reasons,
        short_film_enabled, has_short_film_draft, short_film_selected_id, routing,
    }
}
