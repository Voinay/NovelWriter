/** 立项与写入分别携带服务端版本号，正式制作命令不接受这里的载荷。 */
import type { AdaptationGoal } from "./adaptation";
import type { DurationMode } from "./cutLength";
import type { SoundConstraint } from "./campaign";
import type { ShortFilmAuthScope, ShortFilmConstraints, ShortFilmPitchMode, ShortFilmRecommendMode, ShortFilmMatchGuard } from "./shortFilm";

export interface ShortFilmMaterialInput {
  label: string;
  kind?: "source_text" | "brand_brief" | "personal_story" | "reference_note" | string;
  content: string;
}

export interface InitShortFilmProjectInput {
  storyType?: import("./ipVault").IpStoryType;
  slug: string;
  title?: string;
  rawRequest: string;
  materials?: ShortFilmMaterialInput[];
  authScope: ShortFilmAuthScope;
  deliveryGoal?: AdaptationGoal | null;
  targetDurationSec?: number; // 0 = 自动
  durationMode?: DurationMode | null;
  sound?: SoundConstraint | null;
  constraints?: Partial<ShortFilmConstraints>;
  enabledSkillIds?: string[];
  contentLanguage?: string; // 默认 "zh-CN"
  /** 可选 IP 绑定；不选 IP 时传 null/undefined 或空 ipId */
  ipId?: string | null;
  selectedMemberIds?: string[];
  roleNames?: Record<string, string>;
  selectedSceneIds?: string[];
  selectedPropIds?: string[];
  selectedProductIds?: string[];
  visualStyleMode?: "primary" | "alt" | "hybrid" | string;
  styleSwitchTrigger?: string;
}

export interface OpenShortFilmProjectInput {
  slug: string;
  /** 仅首次启用时生效（若已启用则直接幂等返回当前工作区，不覆盖现有委托） */
  authScope?: ShortFilmAuthScope;
  expectedBriefRev?: number | null;
  rawRequestOverride?: string | null;
  materials?: ShortFilmMaterialInput[];
  deliveryGoal?: AdaptationGoal | null;
}

export interface SaveShortFilmCommissionInput {
  slug: string;
  expectedRev: number;
  title?: string;
  rawRequest: string;
  materials?: ShortFilmMaterialInput[];
  authScope: ShortFilmAuthScope;
  deliveryGoal?: AdaptationGoal | null;
  targetDurationSec?: number;
  durationMode?: DurationMode | null;
  sound?: SoundConstraint | null;
  constraints?: Partial<ShortFilmConstraints>;
  enabledSkillIds?: string[];
  contentLanguage?: string;
  /** 活动项目设为 true 时重新对齐当前最新有效 Brief */
  expectedBriefRev?: number | null;
  syncLatestBrief?: boolean;
}

export interface ImportShortFilmSourceInput {
  expectedCommissionRev: number;
  slug: string;
  workingTitle?: string | null;
  ideaLine?: string | null;
  synopsis: string;
  sourceNote?: string | null;
  /** 若为 true，导入后立即登记为当前工作来源（仍非商业批准） */
  selectImmediately?: boolean;
}

export interface GenerateShortFilmPitchesInput {
  slug: string;
  mode: ShortFilmPitchMode;
  expectedCommissionRev?: number | null;
  /** 可选方向补充（例如全不选后用户给的一句新方向） */
  userNote?: string | null;
}

export interface RecommendShortFilmPitchesInput {
  slug: string;
  batchId: string;
  mode: ShortFilmRecommendMode;
}

export interface UpdateShortFilmCandidateInput {
  slug: string;
  batchId: string;
  candidateId: string;
  workingTitle?: string | null;
  ideaLine?: string | null;
  synopsis: string;
  guard: ShortFilmMatchGuard;
  editNote?: string | null;
}

export interface SelectShortFilmSourceInput {
  slug: string;
  batchId: string;
  candidateId: string;
  guard: ShortFilmMatchGuard;
  note?: string;
}

export interface RestoreShortFilmVersionInput {
  slug: string;
  /** "batch": 切换活动批次到历史 batchId（可切换 staleBranch）；"candidate_rev": 恢复某候选的指定历史修订为新版本 */
  targetKind: "batch" | "candidate_rev";
  batchId: string;
  candidateId?: string | null;
  targetCandidateRev?: number | null;
  /** targetKind === "candidate_rev" 时必填，防覆盖他人或未刷新手改 */
  guard?: ShortFilmMatchGuard | null;
}
