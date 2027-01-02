//! 工作区制作来源与可见工作台的单源派生模块。
//!
//! 关键不变量：
//! 1. 前端只消费 `WorkspaceRouting` 派生结果，不再在多个 React 面板各自猜测纯短片或活动模式；
//! 2. 隐藏不适用台（如纯短片的小说连载与有声读物），但保留适用而暂缺前置材料的台；
//! 3. 混合项目或已授权首次建立短片工作稿的商业活动必须把 `short_film` 纳入合法来源，损坏清单绝不静默降级。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 跨前后端共享的路由与来源描述（附着于 `WorkspaceDescriptor`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRouting {
    pub entry_kind: String,
    pub standalone_film: bool,
    pub has_chapters: bool,
    pub available_sources: Vec<String>,
    pub default_source: String,
    pub default_stage: String,
    pub can_switch_source: bool,
    pub visible_stages_by_source: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_film_notice: Option<String>,
}

/// 路由派生输入快照，仅消费 `describe_workspace` 已核验的磁盘状态。
pub(super) struct RoutingInputs<'a> {
    pub project_mode: &'a str,
    pub is_copy_only: bool,
    pub chapter_count: usize,
    pub current_brief_rev: Option<u32>,
    pub short_film_enabled: bool,
    pub can_open_short_film: bool,
    pub standalone_film: bool,
    pub metadata_conflict: bool,
    pub unknown_mode: bool,
    pub sf_manifest_present: bool,
    pub sf_manifest_corrupted: bool,
    pub meta_short_film_flag: bool,
}

fn stages(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

/// 按项目模式、章节与短片清单派生唯一权威的工作台可见性与默认入口。
pub(super) fn derive_routing(i: RoutingInputs<'_>) -> WorkspaceRouting {
    let has_chapters = i.chapter_count > 0;
    let mut visible = BTreeMap::new();

    let chapters_stages = if i.is_copy_only {
        stages(&["setup", "assets", "board", "export"])
    } else {
        stages(&["setup", "novel", "script", "assets", "audiobook", "board", "export"])
    };
    let film_stages = stages(&["setup", "script", "assets", "board", "export"]);
    let campaign_stages = if i.is_copy_only {
        stages(&["setup", "assets", "board", "export"])
    } else if has_chapters {
        stages(&["setup", "novel", "script", "assets", "audiobook", "board", "export"])
    } else {
        stages(&["setup", "script", "assets", "board", "export"])
    };

    if i.metadata_conflict || i.unknown_mode || i.sf_manifest_corrupted {
        let fallback = if has_chapters {
            chapters_stages
        } else {
            stages(&["setup", "assets", "board", "export"])
        };
        visible.insert("chapters".into(), fallback);
        return WorkspaceRouting {
            entry_kind: "readonly".into(),
            standalone_film: false,
            has_chapters,
            available_sources: vec!["chapters".into()],
            default_source: "chapters".into(),
            default_stage: if has_chapters { "novel" } else { "setup" }.into(),
            can_switch_source: false,
            visible_stages_by_source: visible,
            legacy_film_notice: i.sf_manifest_corrupted.then(|| "corrupt_manifest".into()),
        };
    }

    if i.project_mode == "serial_novel" {
        visible.insert("chapters".into(), chapters_stages);
        return WorkspaceRouting {
            entry_kind: "serial_novel".into(),
            standalone_film: false,
            has_chapters,
            available_sources: vec!["chapters".into()],
            default_source: "chapters".into(),
            default_stage: if has_chapters { "novel" } else { "setup" }.into(),
            can_switch_source: false,
            visible_stages_by_source: visible,
            legacy_film_notice: None,
        };
    }

    if i.project_mode == "commercial_campaign" {
        let mut sources = vec!["campaign".to_string()];
        visible.insert("campaign".into(), campaign_stages);
        if (i.short_film_enabled || i.can_open_short_film) && !i.is_copy_only {
            sources.push("short_film".into());
            visible.insert("short_film".into(), film_stages);
        }
        return WorkspaceRouting {
            entry_kind: if i.is_copy_only { "copy_only" } else { "campaign" }.into(),
            standalone_film: false,
            has_chapters,
            can_switch_source: i.short_film_enabled && sources.len() > 1,
            available_sources: sources,
            default_source: "campaign".into(),
            default_stage: "setup".into(),
            visible_stages_by_source: visible,
            legacy_film_notice: None,
        };
    }

    if i.standalone_film {
        visible.insert("short_film".into(), film_stages);
        return WorkspaceRouting {
            entry_kind: "standalone_film".into(),
            standalone_film: true,
            has_chapters: false,
            available_sources: vec!["short_film".into()],
            default_source: "short_film".into(),
            default_stage: "setup".into(),
            can_switch_source: false,
            visible_stages_by_source: visible,
            legacy_film_notice: None,
        };
    }

    let legacy_film_notice = if i.sf_manifest_present
        && i.short_film_enabled
        && !i.meta_short_film_flag
        && !has_chapters
        && i.current_brief_rev.is_none()
    {
        Some("legacy_film_compat".into())
    } else {
        None
    };

    let has_campaign_brief = i.current_brief_rev.is_some();
    let mut sources = Vec::new();
    if has_campaign_brief {
        sources.push("campaign".into());
        visible.insert("campaign".into(), campaign_stages);
    } else if has_chapters || !i.short_film_enabled || i.is_copy_only {
        sources.push("chapters".into());
        visible.insert("chapters".into(), chapters_stages);
    }
    if (i.short_film_enabled || i.can_open_short_film) && !i.is_copy_only {
        sources.push("short_film".into());
        visible.insert("short_film".into(), film_stages);
    }
    if sources.is_empty() {
        sources.push("chapters".into());
        visible.insert("chapters".into(), stages(&["setup", "assets", "board", "export"]));
    }

    let default_source = if has_campaign_brief {
        "campaign"
    } else if has_chapters || i.is_copy_only {
        "chapters"
    } else if i.short_film_enabled {
        "short_film"
    } else {
        "chapters"
    };
    let default_stage = match default_source {
        "short_film" | "campaign" => "setup",
        _ if has_chapters && !i.is_copy_only => "novel",
        _ => "setup",
    };
    let entry_kind = if i.is_copy_only {
        "copy_only"
    } else if legacy_film_notice.is_some() {
        "legacy_film_compat"
    } else if sources.len() > 1 && i.short_film_enabled {
        "mixed_ip"
    } else if has_campaign_brief {
        "campaign"
    } else {
        "serial_novel"
    };

    WorkspaceRouting {
        entry_kind: entry_kind.into(),
        standalone_film: false,
        has_chapters,
        can_switch_source: i.short_film_enabled && sources.len() > 1,
        available_sources: sources,
        default_source: default_source.into(),
        default_stage: default_stage.into(),
        visible_stages_by_source: visible,
        legacy_film_notice,
    }
}

/// 仅拦截元数据冲突与未知只读模式，不把普通资产/配乐编辑错误绑定到商业发布审批。
pub fn ensure_project_writable(proj_dir: &std::path::Path) -> crate::response::AppResult<super::WorkspaceDescriptor> {
    let meta = crate::novel::storage::read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| serde_json::json!({}));
    let bible = crate::novel::storage::read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| serde_json::json!({}));
    let ws = super::describe_workspace(proj_dir, &meta, &bible, crate::novel::storage::list_chapter_numbers(proj_dir).len());
    if ws.metadata_conflict || ws.project_mode == "unknown_readonly" || ws.routing.entry_kind == "readonly" || ws.blocked_reasons.contains_key("write") {
        return Err(crate::response::AppError::invalid(
            ws.blocked_reasons.get("write").cloned().unwrap_or_else(|| "当前项目处于只读或冲突拦截状态".into()),
        ));
    }
    Ok(ws)
}

/// Rust 后端统一动作门禁：拒绝在只读、冲突、批准失效、批准文件缺失或正文被手改未复批时执行下游生产动作。
pub fn ensure_workspace_action(proj_dir: &std::path::Path, action: &str) -> crate::response::AppResult<super::WorkspaceDescriptor> {
    let ws = ensure_project_writable(proj_dir)?;
    if !ws.allowed_actions.iter().any(|a| a == action) {
        let msg = ws.blocked_reasons.get(action).cloned()
            .unwrap_or_else(|| format!("当前工作区状态（{}）不允许执行操作「{action}」", ws.workflow_status));
        return Err(crate::response::AppError::invalid(msg));
    }
    Ok(ws)
}
