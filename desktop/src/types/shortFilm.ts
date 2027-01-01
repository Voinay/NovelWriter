/** 短片方案的不可变委托、候选快照和独立选稿记录。只在试用工作区使用。 */
import type { AdaptationGoal } from "./adaptation";
import type { DurationMode } from "./cutLength";
import type { SoundConstraint, WorkspaceDescriptor } from "./campaign";

/** 创作授权范围（显式声明，绝不从字数、时长、标题或有无 IP 推断） */
export type ShortFilmAuthScope = "open" | "limited" | "fidelity";

/** 创意生成模式（显式由用户触发） */
export type ShortFilmPitchMode =
  | "single_fast"   // 赶时间：单次直出一案
  | "dual_compare"  // 标准对比：单次并行出两案
  | "triple_deep"   // 深度比稿：单次并行出三案
  | "fidelity_only"; // 保真整理：单案忠实整理

/** 匿名选稿模式 */
export type ShortFilmRecommendMode =
  | "standard_single" // 先随机乱序，单次匿名推荐
  | "deep_rotated";   // 2 案正反 2 轮（甲乙/乙甲），3 案循环 3 轮（甲乙丙/乙丙甲/丙甲乙）

/** 选稿聚合裁决（tie / reject / split 严禁程序代选首案） */
export type ShortFilmVerdictKind = "pick" | "tie" | "reject" | "split";

/** 附加参考资料条目（原件直存，绝不用模型摘要顶替） */
export interface ShortFilmMaterial {
  materialId: string;
  label: string;
  kind: "source_text" | "brand_brief" | "personal_story" | "reference_note" | string;
  content: string;
  contentSha256: string;
}

/** 委托中的可选 IP 与演员选择快照（仅引用与校验，不污染全局 IP 库） */
export interface ShortFilmIpBinding {
  ipId: string;
  ipName: string;
  selectedMemberIds: string[];
  roleNames: Record<string, string>;
  selectedSceneIds: string[];
  selectedPropIds: string[];
  selectedProductIds: string[];
  visualStyleMode: "primary" | "alt" | "hybrid" | string;
  styleSwitchTrigger: string;
  missingMediaWarnings: string[];
}

/** 事实与边界分层（事实与故事草案分离） */
export interface ShortFilmConstraints {
  hardKeep: string[];
  accurateIfCited: string[];
  explicitlyRevoked: string[];
  creativeFreedom: string[];
}

/** 商业活动 Brief 只读引用锚点（仅在从活动工作区打开时存在） */
export interface SourceBriefRef {
  briefRev: number;
  briefHash: string;
  projectMode: string;
}

/** 不可变委托版本快照（`state/short_film/commission/rev_NNNN.json`） */
export interface ShortFilmCommission {
  revision: number;
  commissionHash: string;
  storyType?: string | null;
  savedAt: string;
  title: string;
  rawRequest: string;
  materials: ShortFilmMaterial[];
  authScope: ShortFilmAuthScope;
  deliveryGoal?: AdaptationGoal | null;
  targetDurationSec: number;
  durationMode?: DurationMode | null;
  sound?: SoundConstraint | null;
  enabledSkillIds: string[];
  contentLanguage: string;
  constraints: ShortFilmConstraints;
  ipBinding?: ShortFilmIpBinding | null;
  sourceBriefRef?: SourceBriefRef | null;
}

/** 单次模型调用脱敏遥测（实发档位与回报用量分开记，不推断真实思考档位） */
export interface ShortFilmCallTelemetry {
  skillManifest?: {
    injectedIds: string[];
    truncatedIds: string[];
    skipped: { id: string; reason: string }[];
  } | null;
  step: string;
  slot: string;
  model: string;
  provider: string;
  protocol: string;
  requestedThinking: string;
  reportedReasoningTokens?: number | null;
  reasoningTierVerified: boolean;
  elapsedSec: number;
  usagePresent: boolean;
  promptTokens?: number | null;
  completionTokens?: number | null;
  totalTokens?: number | null;
}

/** 候选修订历史条目（手改或恢复后完整留痕，支持回看与恢复） */
export interface CandidateRevisionSnapshot {
  candidateRev: number;
  workingTitle?: string | null;
  ideaLine?: string | null;
  synopsis: string;
  contentSha256: string;
  editedByUser: boolean;
  savedAt: string;
  note?: string | null;
}

/** 单个短片梗概候选 */
export interface ShortFilmCandidate {
  candidateId: string;
  slotLabel: string; // 例如 "方案一" / "方案二" / "导入原稿"
  workingTitle?: string | null; // 允许为空
  ideaLine?: string | null; // 保真整理/非剧情单案可为空
  synopsis: string;
  rawText: string;
  candidateRev: number;
  contentSha256: string;
  editedByUser: boolean;
  checkFindings: string[]; // 确定性红线/禁词/逐字卖点提醒
  revisions: CandidateRevisionSnapshot[];
}

/** 不可变候选批次（`state/short_film/pitches/batches/<batchId>.json`） */
export interface ShortFilmBatch {
  batchId: string;
  commissionRev: number;
  commissionHash: string;
  origin: "llm_generate" | "user_import";
  pitchMode?: ShortFilmPitchMode | null;
  sourceNote?: string | null;
  createdAt: string;
  updatedAt: string;
  /** 异步模型返回时若上游委托已更新，标为 true，仅存档为分支不覆盖主指针 */
  staleBranch: boolean;
  staleReason?: string | null;
  parseWarnings: string[];
  candidates: ShortFilmCandidate[];
  telemetry?: ShortFilmCallTelemetry | null;
}

/** 批次列表轻量摘要（供历史回看与切换） */
export interface ShortFilmBatchSummary {
  batchId: string;
  commissionRev: number;
  origin: "llm_generate" | "user_import";
  pitchMode?: ShortFilmPitchMode | null;
  candidateCount: number;
  createdAt: string;
  staleBranch: boolean;
  isActive: boolean;
}

/** 盲选对单个候选的独立意见 */
export interface CandidateReadNote {
  candidateId: string;
  highlight: string;       // 最值得看的一刻
  gapOrCondition: string;  // 成立条件或疑点
  riskNotes: string[];     // 商业/事实/制作风险单列
}

/** 单轮盲选票据记录（保留当轮随机/循环映射） */
export interface RecommendationRound {
  roundIndex: number;
  /** 盲标（"甲"|"乙"|"丙"）→ candidateId */
  blindMap: Record<string, string>;
  verdict: "pick" | "tie" | "reject";
  topPickId?: string | null; // 仅 verdict === "pick" 时非空
  acceptableIds: string[];
  excludedIds: string[];
  keyReason: string;
  candidateNotes: Record<string, CandidateReadNote>;
  telemetry?: ShortFilmCallTelemetry | null;
}

/** 独立匿名推荐记录（仅作建议，绝不自动采纳或批准） */
export interface RecommendationRecord {
  recommendationId: string;
  batchId: string;
  commissionRev: number;
  mode: ShortFilmRecommendMode;
  createdAt: string;
  /** 若批次内候选后续被手改，自动标脏（不删除历史记录） */
  staleAfterEdit: boolean;
  /** 聚合裁决：pick | tie | reject | split */
  verdict: ShortFilmVerdictKind;
  /** 仅 verdict === "pick" 时非空；tie / reject / split 恒为 null */
  topPickId?: string | null;
  /** 单独拿出来也值得保留的候选 ID 集合 */
  acceptableIds: string[];
  excludedIds: string[];
  summaryReason: string;
  candidateNotes: Record<string, CandidateReadNote>;
  rounds: RecommendationRound[];
}

/** 显式选定的工作来源记录（非商业批准，不写 ch_001.md） */
export interface ShortFilmSelection {
  selectionId: string;
  commissionRev: number;
  commissionHash: string;
  batchId: string;
  candidateId: string;
  candidateRev: number;
  contentSha256: string;
  workingTitle?: string | null;
  ideaLine?: string | null;
  synopsis: string;
  selectedAt: string;
  note: string;
  revoked: boolean;
  revokedReason?: string | null;
  revokedAt?: string | null;
}

/** 独立持久化的待核清单条目（换稿/重选不消失） */
export interface PendingCheckItem {
  checkId: string;
  kind: "fact_gap" | "rights_pending" | "commercial_risk" | "parse_warning" | "brief_outdated" | string;
  status: "open" | "confirmed" | "needs_recheck" | "waived";
  sourceStage: "commission" | "pitch" | "selection" | "user";
  summary: string;
  evidence?: string | null;
  relatedCandidateId?: string | null;
  createdAt: string;
  updatedAt: string;
}

/** 所见即所改 / 所见即所选 乐观锁守卫 */
export interface ShortFilmMatchGuard {
  expectedBatchId: string;
  expectedCandidateRev: number;
  expectedContentSha256: string;
}

/** 商业活动 Brief 同步状态 */
export interface BriefSyncState {
  linked: boolean;
  linkedBriefRev?: number | null;
  latestBriefRev?: number | null;
  outdated: boolean;
  latestBriefValid: boolean;
  message?: string | null;
}

/** 短片工作区完整响应视图（全部写命令统一返回最新权威态） */
export interface ShortFilmWorkspaceState {
  slug: string;
  enabled: boolean;
  workspace: WorkspaceDescriptor;
  latestCommission?: ShortFilmCommission | null;
  commissionRevisions: number[];
  briefSync: BriefSyncState;
  activeBatch?: ShortFilmBatch | null;
  batches: ShortFilmBatchSummary[];
  recommendations: RecommendationRecord[];
  currentSelection?: ShortFilmSelection | null;
  selectionOutdated: boolean;
  pendingChecks: PendingCheckItem[];
  /** 若本次异步生成因上游已变而落入分支，给出明确提示与分支 batchId */
  lastNotice?: string | null;
  lastBranchBatchId?: string | null;
}
