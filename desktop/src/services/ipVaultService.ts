/**
 * ipVaultService.ts —— 全局 IP 资产库与 IP 独立微故事 Tauri IPC 薄封装。
 */

import { callIpc } from "./ipcService";

import type { GuestCast, CastPlan, CastShow, IpMediaKind, IpProfile, LaunchIpStoryInput, ProjectDetail } from "../types";

/** 开书时按作品来源聚合演员，禁止将派生名单写回档案。 */
export function storyProfiles(profiles: IpProfile[]) {
  const solo = profiles.filter(p => p.actorOnly).flatMap(p => p.members);
  return profiles.map(p => p.sourceProject ? {
    ...p, members: [...p.members, ...solo.filter(m => m.sourceSlug === p.sourceProject)],
  } : p);
}

export const ipVaultService = {
  collectWork: (slug: string, title: string) =>
    callIpc<IpProfile[]>("collect_work_cmd", { slug, title }).then(r => r.data),
  guestCast: (slug: string, request: Omit<GuestCast, "stageName"> & { cancel: boolean }) =>
    callIpc<GuestCast[]>("guest_cast_cmd", { slug, request }).then(r => r.data),
  saveDraftCast: (slug: string, kind: string, expected: CastPlan | null, next: CastPlan | null) =>
    callIpc<CastPlan | null>("save_draft_cast_cmd", { slug, kind, expected, next }).then(r => r.data),
  directory: (slugs: string[]) => callIpc<CastShow[]>("cast_directory_cmd", { slugs }).then(r => r.data),
  dismiss: (slug: string, actorId: string) => callIpc<null>("dismiss_invite_cmd", { slug, actorId }),
  listProfiles: () =>
    callIpc<IpProfile[]>("list_ip_profiles_cmd").then((r) => r.data),

  saveProfile: (profile: IpProfile) =>
    callIpc<IpProfile[]>("save_ip_profile_cmd", { profile }).then((r) => r.data),

  deleteProfile: (ipId: string) =>
    callIpc<IpProfile[]>("delete_ip_profile_cmd", { ipId }).then((r) => r.data),

  uploadMedia: (
    ipId: string,
    targetKind: IpMediaKind,
    targetId: string,
    fileName: string,
    base64Image: string,
  ) =>
    callIpc<IpProfile[]>("upload_ip_media_cmd", {
      ipId,
      targetKind,
      targetId,
      fileName,
      base64Image,
    }).then((r) => r.data),

  readMediaDataUrl: (relPath: string) =>
    callIpc<string>("read_ip_media_cmd", { relPath }).then((r) => r.data),

  promoteCharacter: (slug: string, assetId: string, targetIpId?: string | null) =>
    callIpc<IpProfile[]>("promote_character_to_ip_cmd", {
      slug,
      assetId,
      targetIpId: targetIpId || null,
    }).then((r) => r.data),

  importProjectToVault: (slug: string, customName?: string | null) =>
    callIpc<IpProfile[]>("import_project_to_ip_vault_cmd", {
      slug,
      customName: customName?.trim() || null,
    }).then((r) => r.data),

  generateMerchConcept: (ipId: string, ideaHint: string) =>
    callIpc<IpProfile[]>("generate_ip_merch_concept_cmd", { ipId, ideaHint }).then((r) => r.data),

  launchIpStory: (input: LaunchIpStoryInput) =>
    callIpc<ProjectDetail>("launch_ip_story_project_cmd", { input }),
};

/** 读取浏览器选择的文件（图片或音频）为 Base64 data URL。 */
export const readFileAsDataUrl = (file: File): Promise<string> =>
  new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(new Error("读取媒体文件失败"));
    reader.readAsDataURL(file);
  });
