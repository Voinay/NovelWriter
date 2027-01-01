/**
 * campaignService.ts —— IP 双轨活动工作区、选区局部精修 Diff 与物理请求账本 IPC 服务门面。
 */

import { callIpc } from "./ipcService";

import type {
  AcceptedHunk,
  ApplySelectionResult,
  BriefRevisionRecord,
  CampaignAssetRef,
  CampaignBrief,
  CampaignWorkspaceState,
  DeliveryManifest,
  IpEventEntry,
  PitchApproval,
  PitchPack,
  RequestLedgerEntry,
  SelectionProposalRequest,
  SelectionProposalResult,
} from "../types";

export function fetchCampaignWorkspace(slug: string) {
  return callIpc<CampaignWorkspaceState>("get_campaign_workspace_cmd", { slug });
}

export function saveCampaignBrief(slug: string, brief: CampaignBrief, expectedRev?: number | null) {
  return callIpc<BriefRevisionRecord>("save_campaign_brief_cmd", {
    slug,
    brief,
    expectedRev: expectedRev ?? null,
  });
}

export function uploadCampaignAsset(params: {
  slug: string;
  kind: "brand_logo" | "product_sku" | "legal_proof" | "reference";
  label: string;
  fileName: string;
  base64Data: string;
}) {
  return callIpc<CampaignAssetRef>("save_campaign_asset_cmd", params);
}

export function generateCampaignPitches(slug: string, briefRev?: number | null, independent = false) {
  return callIpc<PitchPack>("generate_campaign_pitches_cmd", {
    slug,
    briefRev: briefRev ?? null, independent,
  });
}

export function importWorkingDraftPitch(params: {
  slug: string;
  briefRev?: number | null;
  workingTitle: string;
  storyDraft: string;
  promoCopy: string;
  sourceNote: string;
  preservedFacts?: string[];
  estimatedSec?: number;
}) {
  return callIpc<PitchPack>("import_working_draft_pitch_cmd", {
    ...params,
    briefRev: params.briefRev ?? null,
    preservedFacts: params.preservedFacts ?? null,
    estimatedSec: params.estimatedSec ?? null,
  });
}

export function updateCampaignPitch(params: {
  slug: string;
  briefRev: number;
  pitchId: string;
  storyDraft: string;
  promoCopy: string;
  expectedBatchId?: string | null;
  expectedCandidateRev?: number | null;
  expectedContentSha256?: string | null;
}) {
  return callIpc<PitchPack>("update_campaign_pitch_cmd", {
    ...params,
    expectedBatchId: params.expectedBatchId ?? null,
    expectedCandidateRev: params.expectedCandidateRev ?? null,
    expectedContentSha256: params.expectedContentSha256 ?? null,
  });
}

export function approveCampaignPitch(params: {
  slug: string;
  briefRev: number;
  pitchId: string;
  approverNote: string;
  confirmReplaceSha256?: string | null;
  expectedBatchId?: string | null;
  expectedCandidateRev?: number | null;
  expectedContentSha256?: string | null;
}) {
  return callIpc<PitchApproval>("approve_campaign_pitch_cmd", {
    ...params,
    confirmReplaceSha256: params.confirmReplaceSha256 ?? null,
    expectedBatchId: params.expectedBatchId ?? null,
    expectedCandidateRev: params.expectedCandidateRev ?? null,
    expectedContentSha256: params.expectedContentSha256 ?? null,
  });
}

export function revokeCampaignApproval(slug: string, reason: string) {
  return callIpc<PitchApproval>("revoke_campaign_approval_cmd", { slug, reason });
}

export function buildCampaignDelivery(
  slug: string,
  channelNote: string,
  exportMode: "internal_review" | "release_export" = "release_export",
) {
  return callIpc<DeliveryManifest>("build_campaign_delivery_cmd", {
    slug,
    exportMode,
    channelNote,
  });
}

export function confirmCampaignPublish(slug: string, deliveryId: string, channelNote?: string | null) {
  return callIpc<DeliveryManifest>("confirm_campaign_publish_cmd", {
    slug,
    deliveryId,
    channelNote: channelNote ?? null,
  });
}

export function listIpCampaignEvents(ipId: string) {
  return callIpc<IpEventEntry[]>("list_ip_campaign_events_cmd", { ipId });
}

export function proposeSelectionEdit(req: SelectionProposalRequest) {
  return callIpc<SelectionProposalResult>("propose_selection_edit_cmd", { req });
}

export function applySelectionHunks(params: {
  slug: string;
  chapterNum: number;
  expectedSha256: string;
  hunks: AcceptedHunk[];
}) {
  return callIpc<ApplySelectionResult>("apply_selection_hunks_cmd", params);
}

export function readRequestLedger(slug: string, limit = 40) {
  return callIpc<RequestLedgerEntry[]>("read_request_ledger_cmd", { slug, limit });
}

export function savePremiseBrief(slug: string, creativeBrief: string) {
  return callIpc<Record<string, unknown>>("save_premise_brief_cmd", { slug, creativeBrief });
}

/** 计算与 Rust 侧 `exact_bytes_sha256` 完全一致的未 trim 精确字节 SHA-256。 */
export async function computeExactBytesSha256(text: string): Promise<string> {
  const encoded = new TextEncoder().encode(text);
  const digest = await crypto.subtle.digest("SHA-256", encoded);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}
