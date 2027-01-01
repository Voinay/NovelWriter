//! IP 双轨活动（Brief/三案/工作稿导入/批准/交付/发布确认）、局部选区精修与物理请求账本 IPC 命令集 —— 100% 返回 `IpcResponse<T>`。

use tauri::{AppHandle, State, WebviewWindow};

use crate::drama::campaign::brief::{save_brief_revision, save_campaign_asset};
use crate::drama::campaign::delivery::{
    build_traceable_delivery, confirm_campaign_publish, get_campaign_workspace_state,
    list_ip_campaign_events,
};
use crate::drama::campaign::pitches::{
    approve_pitch, generate_with_reader, revoke_approval, seed_working_draft_pitch,
    update_pitch_draft,
};
use crate::drama::campaign::{
    BriefRevisionRecord, CampaignAssetRef, CampaignBrief, CampaignWorkspaceState, DeliveryManifest,
    IpEventEntry, PitchApproval, PitchMatchGuard, PitchPack,
};
use crate::novel::llm_errors::{read_recent_request_ledger, RequestLedgerEntry};
use crate::novel::selection_edit::{
    apply_selection_hunks, propose_selection_edit, AcceptedHunk, ApplySelectionResult,
    SelectionProposalRequest, SelectionProposalResult,
};
use crate::response::IpcResponse;
use crate::security::path_policy::{ensure_trusted_window, resolve_project_dir};
use crate::StudioAppState;

/// 读取指定项目的活动工作区全量状态（Brief / 三案 / 批准 / 核查 / 交付）。
#[tauri::command]
pub async fn get_campaign_workspace_cmd(
    window: WebviewWindow,
    slug: String,
) -> IpcResponse<CampaignWorkspaceState> {
    super::file_worker::READ
        .tracked(window, "read", move |root, _| get_campaign_workspace_state(root, &slug))
        .await
}

/// 不可变保存新一版结构化活动 Brief（含硬冲突校验与预期版本并发检查）。
#[tauri::command]
pub async fn save_campaign_brief_cmd(
    window: WebviewWindow,
    slug: String,
    brief: CampaignBrief,
    expected_rev: Option<u32>,
) -> IpcResponse<BriefRevisionRecord> {
    super::file_worker::project_write(window, move |root, _| {
        save_brief_revision(root, &slug, brief, expected_rev)
    })
    .await
}

/// 将一次性品牌 Logo/SKU/证明文件安全存入项目内 `state/campaign_assets/`（严禁入全局 IP 库）。
#[tauri::command]
pub async fn save_campaign_asset_cmd(
    window: WebviewWindow,
    slug: String,
    kind: String,
    label: String,
    file_name: String,
    base64_data: String,
) -> IpcResponse<CampaignAssetRef> {
    super::file_worker::project_write(window, move |root, _| {
        save_campaign_asset(root, &slug, &kind, &label, &file_name, &base64_data)
    })
    .await
}

/// 按最新版（或指定版）Brief 一次生成三份差异化候选提案。
#[tauri::command]
pub async fn generate_campaign_pitches_cmd(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    slug: String,
    brief_rev: Option<u32>,
    independent: Option<bool>,
) -> Result<IpcResponse<PitchPack>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(
        generate_with_reader(Some(&app), &root, &slug, brief_rev, independent.unwrap_or(false)).await,
    ))
}

/// 零费用沿用已有选稿或历史试读卡作为可编辑工作稿（无需重抽三案，不自动批准）。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn import_working_draft_pitch_cmd(
    window: WebviewWindow,
    slug: String,
    brief_rev: Option<u32>,
    working_title: String,
    story_draft: String,
    promo_copy: String,
    source_note: String,
    preserved_facts: Option<Vec<String>>,
    estimated_sec: Option<u32>,
) -> IpcResponse<PitchPack> {
    super::file_worker::project_write(window, move |root, _| {
        seed_working_draft_pitch(
            root,
            &slug,
            brief_rev,
            working_title,
            story_draft,
            promo_copy,
            source_note,
            preserved_facts.unwrap_or_default(),
            estimated_sec.unwrap_or(0),
        )
    })
    .await
}

/// 批准前修订某份候选提案的正文或宣发文案（在项目写锁内校验可见批次、修订号与摘要）。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_campaign_pitch_cmd(
    window: WebviewWindow,
    slug: String,
    brief_rev: u32,
    pitch_id: String,
    story_draft: String,
    promo_copy: String,
    expected_batch_id: Option<String>,
    expected_candidate_rev: Option<u32>,
    expected_content_sha256: Option<String>,
) -> IpcResponse<PitchPack> {
    let guard = PitchMatchGuard { expected_batch_id, expected_candidate_rev, expected_content_sha256 };
    super::file_worker::project_write(window, move |root, _| {
        update_pitch_draft(root, &slug, brief_rev, &pitch_id, story_draft, promo_copy, &guard)
    })
    .await
}

/// 显式批准某版最新 Brief 下的唯一提案，在项目写锁内校验所见批次/修订号/摘要后冻结精确字节快照。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn approve_campaign_pitch_cmd(
    window: WebviewWindow,
    slug: String,
    brief_rev: u32,
    pitch_id: String,
    approver_note: String,
    confirm_replace_sha256: Option<String>,
    expected_batch_id: Option<String>,
    expected_candidate_rev: Option<u32>,
    expected_content_sha256: Option<String>,
) -> IpcResponse<PitchApproval> {
    let guard = PitchMatchGuard { expected_batch_id, expected_candidate_rev, expected_content_sha256 };
    super::file_worker::project_write(window, move |root, _| {
        approve_pitch(root, &slug, brief_rev, &pitch_id, &approver_note, confirm_replace_sha256.as_deref(), &guard)
    })
    .await
}

/// 撤销当前批准记录（保留历史审计并立即拦截新的导出与发布动作）。
#[tauri::command]
pub async fn revoke_campaign_approval_cmd(
    window: WebviewWindow,
    slug: String,
    reason: String,
) -> IpcResponse<PitchApproval> {
    super::file_worker::project_write(window, move |root, _| revoke_approval(root, &slug, &reason)).await
}

/// 生成独立可追溯交付包清单（`internal_review` 内部审阅样稿 / `release_export` 进入 `exported`）。
#[tauri::command]
pub async fn build_campaign_delivery_cmd(
    window: WebviewWindow,
    slug: String,
    export_mode: Option<String>,
    channel_note: String,
) -> IpcResponse<DeliveryManifest> {
    super::file_worker::project_write(window, move |root, _| {
        build_traceable_delivery(root, &slug, export_mode.as_deref().unwrap_or("release_export"), &channel_note)
    })
    .await
}

/// 显式确认已导出的对外交付包正式发布（重新校验实时授权，推进至 `published` 并幂等记录 IP 事记）。
#[tauri::command]
pub async fn confirm_campaign_publish_cmd(
    window: WebviewWindow,
    slug: String,
    delivery_id: String,
    channel_note: Option<String>,
) -> IpcResponse<DeliveryManifest> {
    super::file_worker::project_write(window, move |root, _| {
        confirm_campaign_publish(root, &slug, &delivery_id, channel_note.as_deref())
    })
    .await
}

/// 按主 IP 或联名 IP 检索跨项目最小发布事记（不含客户私密 Brief 或原件）。
#[tauri::command]
pub async fn list_ip_campaign_events_cmd(
    window: WebviewWindow,
    ip_id: String,
) -> IpcResponse<Vec<IpEventEntry>> {
    super::file_worker::READ
        .tracked(window, "scan", move |root, _| list_ip_campaign_events(root, &ip_id))
        .await
}

/// 生成单章局部选区精修建议（只返回候选 Diff，绝不覆盖磁盘文件）。
#[tauri::command]
pub async fn propose_selection_edit_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    req: SelectionProposalRequest,
) -> Result<IpcResponse<SelectionProposalResult>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let root = state.root();
    Ok(IpcResponse::from_result(propose_selection_edit(&root, &req).await))
}

/// 原子采纳作者勾选的局部改动（验证精确字节摘要与 Brief 约束 → 一次备份 → 逆序替换 → 一次下游同步）。
#[tauri::command]
pub async fn apply_selection_hunks_cmd(
    window: WebviewWindow,
    slug: String,
    chapter_num: u32,
    expected_sha256: String,
    hunks: Vec<AcceptedHunk>,
) -> IpcResponse<ApplySelectionResult> {
    super::file_worker::project_write(window, move |root, _| {
        apply_selection_hunks(root, &slug, chapter_num, &expected_sha256, &hunks)
    })
    .await
}

/// 读取指定项目最近的脱敏物理模型请求账本（含模型、重试、参数变更与计费风险标记）。
#[tauri::command]
pub async fn read_request_ledger_cmd(
    window: WebviewWindow,
    slug: String,
    limit: Option<usize>,
) -> IpcResponse<Vec<RequestLedgerEntry>> {
    super::file_worker::READ
        .tracked(window, "read", move |root, _| {
            let proj = resolve_project_dir(root, &slug, true)?;
            Ok(read_recent_request_ledger(&proj.join("logs"), limit.unwrap_or(40)))
        })
        .await
}
