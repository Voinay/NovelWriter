/**
 * campaignDraftSeed.ts —— 零章建活动草稿的 Brief 构造辅助（纯本地 0 费用，绝不默认授予未验证授权）。
 */

import { saveCampaignBrief } from "../../services/campaignService";

import type { CampaignBrief, IpProfile, IpStoryType, SoundConstraint, StudioStage } from "../../types";

export const IP_STORY_TYPES: Array<{ id: IpStoryType; zh: string; en: string; hint: string }> = [
  { id: "unit_story", zh: "📖 单元独立故事", en: "Unit Episode", hint: "按创意选择一场戏、叙事或非剧情表达" },
  { id: "holiday_promo", zh: "🎊 节日 / 节点宣传", en: "Holiday Promo", hint: "节日/活动情绪短片，零硬广" },
  { id: "merch_soul", zh: "🧸 周边赋魂迷你番", en: "Merch Soul Short", hint: "从物件、角色或使用体验出发" },
  { id: "brand_creative", zh: "🎬 商业合作 / 品牌创意", en: "Brand Campaign", hint: "可加客户必露卖点、禁令与授权核验" },
  { id: "copy_only", zh: "📝 纯宣发文案（零章）", en: "Copy Only", hint: "只出平台配文，不生假章节" },
];

export type AssetPresetId = "golden4" | "full_world" | "duo_only" | "solo_promo";

export const IP_ASSET_PRESETS: Array<{ id: AssetPresetId; label: string; tip: string }> = [
  { id: "golden4", label: "🎯 黄金4件套（带货主力）", tip: "前2主角 + 第1招牌场景 + 第1标志道具 + 第1商品" },
  { id: "full_world", label: "🎬 世界观全开（大场面）", tip: "全人物 + 全招牌场景 + 全标志道具/武器 + 全商品" },
  { id: "duo_only", label: "✨ 轻同人双主角（仅人物）", tip: "仅选核心前2位主角，不锁旧场景，去全新地图活动" },
  { id: "solo_promo", label: "📸 单人种草/打卡", tip: "单主角 + 第1招牌场景 + 第1商品，极简高转化" },
];

export interface ZeroChapterBriefSeedParams {
  slug: string;
  activeIp: IpProfile | null;
  storyType: IpStoryType;
  idea: string;
  adaptationGoal?: CampaignBrief["adaptationGoal"];
  memberIds: string[];
  roles: Record<string, string>;
  targetChars: number;
  targetSec: number;
  durationMode?: CampaignBrief["durationBudget"]["durationMode"];
  /** 用户显式确认的故事预算秒数；未填写时默认与成片总目标一致（不硬编码减法）。 */
  storyBudgetSec?: number | null;
  /** 用户显式勾选的声音约束（不静默覆盖为全 false）。 */
  sound?: Partial<SoundConstraint>;
  /** 可选的非人角色人工覆写（默认读取 IP 档案 `m.isNonHuman`）。 */
  nonHumanOverrides?: Record<string, boolean>;
  contentLanguage: string;
}

export function buildZeroChapterCampaignBrief(params: ZeroChapterBriefSeedParams): CampaignBrief {
  const {
    slug,
    activeIp,
    storyType,
    idea,
    memberIds,
    roles,
    targetChars,
    targetSec,
    storyBudgetSec,
    sound,
    nonHumanOverrides,
    contentLanguage,
  } = params;
  const ipId = activeIp?.id ?? "";
  const selectedMembers = activeIp ? activeIp.members.filter((m) => memberIds.includes(m.id)) : [];
  const effectiveStorySec =
    typeof storyBudgetSec === "number" && Number.isFinite(storyBudgetSec) && storyBudgetSec > 0
      ? storyBudgetSec
      : 0;

  return {
    identity: {
      title: activeIp ? `${activeIp.name} · 新活动` : slug,
      projectMode: storyType === "brand_creative" ? "commercial_campaign" : "ip_story",
      storyType,
      primaryIpId: activeIp?.id ?? null,
      primaryIpName: activeIp?.name ?? null,
      coIpIds: [],
      audience: "",
      channels: [],
      contentLanguage,
      ownerReviewer: "",
    },
    summaryPrompt: idea.trim(),
    adaptationGoal: params.adaptationGoal,
    lockedStoryFacts: [],
    lastingRequirements: [],
    castAndRights: selectedMembers.map((m) => ({
      actorId: m.actorId?.trim() || null,
      memberId: m.id,
      roleName: roles[ipId + "/" + m.id]?.trim() || m.name,
      castMode: roles[ipId + "/" + m.id]?.trim() ? "role" : "self",
      nonHuman: nonHumanOverrides?.[m.id] ?? Boolean(m.isNonHuman),
      // 缺少可验证授权证据时一律保留待确认（false）：允许内审，正式外发前须人工核验确认
      portraitAuthorized: false,
      voiceAuthorized: false,
      channelAuthorized: false,
      exclusivityNote: "",
      validUntil: null,
      revoked: false,
    })),
    sound: {
      noDialogue: Boolean(sound?.noDialogue),
      noCharacterVoice: Boolean(sound?.noCharacterVoice),
      noNarration: Boolean(sound?.noNarration),
      noSfx: Boolean(sound?.noSfx),
      requireSpokenPitch: Boolean(sound?.requireSpokenPitch),
    },
    commercial: storyType === "brand_creative"
      ? {
          campaignName: slug,
          clientName: "",
          productSku: "",
          mandatoryClaims: [],
          forbiddenClaims: [],
          excludedCompetitors: [],
          commercialIntensity: "soft_story",
          ctaText: "",
          requireAdDisclosure: true,
          requireAiLabel: true,
        }
      : null,
    durationBudget: {
      durationMode: params.durationMode,
      deliveryTargetSec: targetSec,
      storyBudgetSec: effectiveStorySec,
      targetStoryChars: targetChars,
      deliveryKind: storyType === "copy_only" ? "copy_only" : "short_story_and_copy",
      aspectRatios: ["9:16"],
    },
    acceptanceCriteria: [],
    campaignAssets: [],
  };
}

export async function createZeroChapterCampaignDraft(
  slug: string,
  brief: CampaignBrief,
  refreshProjects: () => Promise<unknown>,
  selectProject: (slug: string, force?: boolean) => Promise<unknown>,
  setActiveStage: (stage: StudioStage) => void,
  pushToast: (kind: "success" | "error" | "info", msg: string) => void,
) {
  try {
    await saveCampaignBrief(slug, brief, null);
    await refreshProjects();
    await selectProject(slug, true);
    setActiveStage("novel");
    pushToast("success", "已建立零章活动草稿（0 费用，授权默认待确认），进入 Brief 与选稿台！");
  } catch (err) {
    pushToast("error", err instanceof Error ? err.message : String(err));
  }
}
