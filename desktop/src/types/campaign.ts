/**
 * campaign.ts —— IP 双轨工作区描述、版本化 Brief、三案比稿、可追溯交付与选区局部 Diff 领域类型。
 */

/** Rust 侧单源派生的工作区制作来源与顶栏可见工作台描述。 */
export interface WorkspaceRouting {
  entryKind: "serial_novel" | "standalone_film" | "campaign" | "mixed_ip" | "copy_only" | "readonly" | string;
  standaloneFilm: boolean;
  hasChapters: boolean;
  availableSources: Array<"chapters" | "short_film" | "campaign" | string>;
  defaultSource: "chapters" | "short_film" | "campaign" | string;
  defaultStage: import("./index").StudioStage | string;
  canSwitchSource: boolean;
  visibleStagesBySource: Record<string, Array<import("./index").StudioStage | string>>;
  legacyFilmNotice?: string | null;
}

/** Rust 侧单源派生的项目工作区路由与动作许可描述。 */
export interface WorkspaceDescriptor {
  projectId: string;
  projectMode: "serial_novel" | "ip_story" | "commercial_campaign" | "unknown_readonly" | string;
  storyType?: string | null;
  sourceKind: string;
  deliveryKind: "serial_chapters" | "short_story_and_copy" | "copy_only" | "video_script" | string;
  workflowStatus: string;
  ipId?: string | null;
  ipName?: string | null;
  coIpIds: string[];
  currentBriefRev?: number | null;
  approvedBriefRev?: number | null;
  approvedPitchId?: string | null;
  approvedDeliveryId?: string | null;
  approvalStale: boolean;
  hasReadableScript: boolean;
  isLegacyCompat: boolean;
  metadataConflict: boolean;
  /** 仅由 Rust 从独立短片工作区派生，不影响正式批准和制作权限。 */
  shortFilmEnabled?: boolean;
  hasShortFilmDraft?: boolean;
  shortFilmSelectedId?: string | null;
  routing?: WorkspaceRouting;
  missingFields: string[];
  allowedActions: string[];
  blockedReasons: Record<string, string>;
}

export interface BriefIdentity {
  title: string;
  projectMode: string;
  storyType: string;
  primaryIpId?: string | null;
  primaryIpName?: string | null;
  coIpIds: string[];
  audience: string;
  channels: string[];
  contentLanguage: string;
  ownerReviewer: string;
}

export interface CastRightEntry {
  actorId?: string | null;
  memberId?: string | null;
  roleName: string;
  castMode: "self" | "role" | "new_character" | string;
  nonHuman: boolean;
  portraitAuthorized: boolean;
  voiceAuthorized: boolean;
  channelAuthorized: boolean;
  exclusivityNote: string;
  validUntil?: string | null;
  revoked: boolean;
}

export interface SoundConstraint {
  noDialogue: boolean;
  noCharacterVoice: boolean;
  noNarration: boolean;
  noSfx: boolean;
  requireSpokenPitch: boolean;
}

export interface ClaimItem {
  requirementId: string;
  text: string;
  verbatim: boolean;
  proofNote: string;
}

export interface CommercialTerms {
  campaignName: string;
  clientName: string;
  productSku: string;
  mandatoryClaims: ClaimItem[];
  forbiddenClaims: string[];
  excludedCompetitors: string[];
  commercialIntensity: "soft_story" | "balanced" | "direct_promo" | string;
  ctaText: string;
  requireAdDisclosure: boolean;
  requireAiLabel: boolean;
}

export interface DurationBudget {
  durationMode?: import("./cutLength").DurationMode;
  deliveryTargetSec: number;
  storyBudgetSec: number;
  targetStoryChars: number;
  deliveryKind: "short_story_and_copy" | "copy_only" | string;
  aspectRatios: string[];
}

export interface AcceptanceCriterion {
  requirementId: string;
  hard: boolean;
  stage: string;
  description: string;
}

export interface CampaignAssetRef {
  assetId: string;
  kind: "brand_logo" | "product_sku" | "legal_proof" | "reference" | string;
  label: string;
  relPath: string;
  sha256: string;
  projectOnly: boolean;
}

export interface CampaignBrief {
  adaptationGoal?: import("./adaptation").AdaptationGoal;
  identity: BriefIdentity;
  summaryPrompt: string;
  lockedStoryFacts: string[];
  lastingRequirements: string[];
  castAndRights: CastRightEntry[];
  sound: SoundConstraint;
  commercial?: CommercialTerms | null;
  durationBudget: DurationBudget;
  acceptanceCriteria: AcceptanceCriterion[];
  campaignAssets: CampaignAssetRef[];
}

export interface BriefRevisionRecord {
  revision: number;
  briefHash: string;
  savedAt: string;
  warnings: string[];
  brief: CampaignBrief;
}

export interface PitchCandidate {
  pitchId: string;
  candidateRev?: number;
  contentSha256?: string;
  angle: string;
  sourceNote?: string | null;
  storySummary?: string | null;
  workingTitle: string;
  recommended: boolean;
  preservedFacts: string[];
  creativeChanges: string[];
  riskNotes: string[];
  requiredRefs: string[];
  estimatedSec: number;
  storyDraft: string;
  promoCopy: string;
  checkFindings: string[];
}

export interface PitchPack {
  independentRead?: string;
  batchId?: string;
  briefRev: number;
  briefHash: string;
  generatedAt: string;
  modelLabel: string;
  blindLabels: Record<string, string>;
  candidates: PitchCandidate[];
}

export interface PitchApproval {
  approvalId: string;
  batchId?: string;
  candidateRev?: number;
  pitchContentSha256?: string;
  workingTitle?: string;
  briefRev: number;
  briefHash: string;
  pitchId: string;
  deliveryId: string;
  deliveryKind: string;
  approvedAt: string;
  approverNote: string;
  revoked: boolean;
  revokedReason?: string | null;
  sourceRelPath: string;
  sourceSha256: string;
  storySnapshotRel?: string | null;
  storySha256?: string | null;
  promoCopySnapshotRel?: string | null;
  promoCopySha256?: string | null;
}

export interface CampaignCheckReport {
  canGenerate: boolean;
  canApprove: boolean;
  canInternalExport: boolean;
  canReleaseExport: boolean;
  canPublish: boolean;
  hardBlockers: string[];
  reviewWarnings: string[];
  adDisclosureRequired: boolean;
  aiLabelRequired: boolean;
  complianceNote: string;
}

export interface DeliveryFileItem {
  role: string;
  relPath: string;
  sha256: string;
  bytes: number;
}

export interface DeliveryManifest {
  schemaVersion: string;
  deliveryId: string;
  approvalId?: string;
  batchId?: string;
  projectId: string;
  briefRev: number;
  briefHash: string;
  pitchId: string;
  deliveryKind: string;
  exportMode?: "internal_review" | "release_export" | string;
  releaseStatus?: "internal_review" | "exported" | "published" | string;
  channelKey?: string;
  createdAt: string;
  publishedAt?: string | null;
  channelNote: string;
  adDisclosureRequired: boolean;
  aiLabelRequired: boolean;
  requirementIds: string[];
  files: DeliveryFileItem[];
  excludedCategories: string[];
}

export interface IpEventEntry {
  eventId: string;
  eventType: string;
  ipId: string;
  coIpIds: string[];
  projectId: string;
  slug: string;
  title: string;
  storyType: string;
  deliveryId?: string | null;
  briefRev: number;
  occurredAt: string;
  summaryTags: string[];
}

export interface CampaignWorkspaceState {
  latestBrief?: BriefRevisionRecord | null;
  briefRevisions: number[];
  latestPitches?: PitchPack | null;
  currentApproval?: PitchApproval | null;
  checks: CampaignCheckReport;
  deliveries: DeliveryManifest[];
}

export interface ToneKnobs {
  dialogueTone: "keep" | "literary" | "colloquial";
  paragraphRhythm: "keep" | "tight" | "relaxed";
  emotionExpression: "keep" | "restrained" | "vivid";
  endingHook: "keep" | "gentle" | "sharp" | "cta" | "aftertaste";
}

export interface CharDiffPiece {
  kind: "same" | "del" | "ins";
  text: string;
}

export interface SelectionHunk {
  hunkId: string;
  startUtf16: number;
  endUtf16: number;
  before: string;
  after: string;
  delPieces: CharDiffPiece[];
  insPieces: CharDiffPiece[];
}

export interface SelectionProposalRequest {
  slug: string;
  chapterNum: number;
  expectedSha256: string;
  startUtf16: number;
  endUtf16: number;
  selectedText: string;
  mode: "polish" | "rewrite" | "expand" | "shorten";
  instruction: string;
  knobs: ToneKnobs;
  noDialogue: boolean;
  protectedTerms: string[];
}

export interface SelectionProposalResult {
  chapterNum: number;
  baseSha256: string;
  startUtf16: number;
  endUtf16: number;
  beforeText: string;
  proposedText: string;
  hunks: SelectionHunk[];
  protectedWarnings: string[];
}

export interface AcceptedHunk {
  startUtf16: number;
  endUtf16: number;
  before: string;
  after: string;
}

export interface ApplySelectionResult {
  detail: import("./novel").ProjectDetail;
  newSha256: string;
  backupFile?: string | null;
  appliedCount: number;
}

export interface RequestLedgerEntry {
  timestamp: string;
  step: string;
  slot: string;
  protocol: string;
  model: string;
  attempt: number;
  ok: boolean;
  statusCode?: number | null;
  paramChanges: string[];
  errorCategory?: string | null;
  hint?: string | null;
  mayHaveBilled: boolean;
  elapsedSec: number;
}
