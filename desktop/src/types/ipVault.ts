/**
 * ipVault.ts —— 全局常驻小说/IP 资产库与「IP 独立故事 / 商业种草」领域类型定义。
 */

/** 单剧邀约，直到制片人确认角色前都不计入已选角。 */
export type OriginalRole = { name: string; identity?: string } & (
  { ipId: string; memberId: string } | { slug: string; assetId: string }
);

/** 邀请演员默认不带原作人物。本人由后端按来源核验并填充身份。 */
export interface LaunchCast {
  originalRole?: OriginalRole;
  actorId: string;
  stageName: string;
  writeForActor: boolean;
  direction: string;
}
/** 邀约可跨多个班底。背景单独选择，缺省不继承。 */
export interface CastPlan {
  actors: LaunchCast[];
  world?: { ipId: string; name: string; hook: string } | null;
}
export type SavedCast = LaunchCast | CastPlan | null;
/** 客串与常驻选角分开记录。 */
export interface GuestCast {
  originalRole?: OriginalRole;
  episode: number;
  actorId: string;
  role: string;
  original: boolean;
  note: string;
  stageName: string;
}
export interface CastShow {
  nextEpisode?: number;
  guests?: GuestCast[];
  slug: string;
  production: boolean;
  ipId?: string;
  draft?: boolean;
  styled?: boolean;
  error?: string;
  pending?: CastPlan | null;
  roles: { asset_id: string; name: string; description?: string; actorId?: string; stageName?: string; review?: boolean; missing?: boolean }[];
}

export type IpStoryType = "unit_story" | "merch_soul" | "brand_creative" | "holiday_promo" | "copy_only";
export type IpMediaKind = "member" | "member_alt" | "member_voice" | "scene" | "prop" | "product";

export interface IpMember {
  actorId?: string;
  stageName?: string;
  performance?: string;
  sourceSlug?: string;
  sourceRoleId?: string;
  id: string;
  name: string;
  englishName: string;
  role: string;
  appearance: string;
  personality: string;
  catchphrase: string;
  abilityOrTrait: string;
  refImageRel?: string | null;
  altRefImageRel?: string | null;
  voiceAudioRel?: string | null;
  voiceId?: string | null;
  voicePrompt: string;
  isNonHuman: boolean;
}

export interface IpSignatureScene {
  id: string;
  name: string;
  placeType: string;
  timeOfDay: string;
  spatialNotes: string;
  refImageRel?: string | null;
}

export interface IpSignatureProp {
  id: string;
  name: string;
  ownerName: string;
  isWeapon: boolean;
  description: string;
  refImageRel?: string | null;
}

export interface IpHeroProduct {
  id: string;
  name: string;
  kind: "uploaded_product" | "merch_concept" | string;
  description: string;
  emotionalHook: string;
  visualPrompt: string;
  refImageRel?: string | null;
  sourceNote: string;
}

export interface IpProfile {
  sourceProject?: string;
  actorOnly?: boolean;
  id: string;
  name: string;
  englishName: string;
  tagline: string;
  visualStyle: string;
  altVisualStyle?: string;
  styleSwitchTrigger?: string;
  worldHook: string;
  personalityContrast: string;
  catchphrase: string;
  redLines: string;
  members: IpMember[];
  signatureScenes?: IpSignatureScene[];
  signatureProps?: IpSignatureProp[];
  heroProducts: IpHeroProduct[];
  createdAt: string;
  updatedAt: string;
}

export interface LaunchIpStoryInput {
  creativeMode?: "quick" | "standard" | "deep";
  sound?: import("./campaign").SoundConstraint;
  durationMode?: import("./cutLength").DurationMode;
  adaptationGoal?: import("./adaptation").AdaptationGoal;
  slug: string;
  ipId: string;
  storyType: IpStoryType;
  episodeIdea: string;
  roleNames?: Record<string, string>;
  selectedMemberIds: string[];
  selectedSceneIds?: string[];
  selectedPropIds?: string[];
  selectedProductIds: string[];
  targetStoryChars: number;
  targetDurationSec: number;
  enabledSkillIds: string[];
  contentLanguage: string;
  visualStyleMode?: "primary" | "alt" | "hybrid";
  styleSwitchTrigger?: string;
}
