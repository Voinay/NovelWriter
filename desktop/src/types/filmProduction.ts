/** 短片制作链路（选稿微调/换方向、技能透明披露、编剧、导演分镜、核心资产引用意图、确定性红灯与审读）IPC 契约。 */
import type { ShortFilmCallTelemetry, ShortFilmMatchGuard } from "./shortFilm";

export type ShortFilmSkillRole = "idea" | "writer" | "director";

export interface ShortFilmSkillSkipItem {
  id: string;
  name?: string | null;
  reasonCode: string;
  reasonText: string;
}

export interface ShortFilmSkillEvaluation {
  role: ShortFilmSkillRole;
  requestedIds: string[];
  canonicalOrderIds: string[];
  injectedIds: string[];
  truncatedIds: string[];
  skipped: ShortFilmSkillSkipItem[];
  totalChars: number;
  truncated: boolean;
}

/** `short_film_preview_skills_cmd` `{ input }` → `IpcResponse<ShortFilmSkillEvaluation>` */
export interface PreviewShortFilmSkillsInput {
  slug: string;
  role: ShortFilmSkillRole;
  overrideSkillIds?: string[] | null;
}

/** `short_film_refine_candidate_cmd` `{ input }` → `IpcResponse<ShortFilmWorkspaceState>` */
export interface RefineShortFilmCandidateInput {
  slug: string;
  batchId: string;
  candidateId: string;
  guard: ShortFilmMatchGuard;
  instruction: string;
  expectedCommissionRev?: number | null;
}

/** `short_film_switch_direction_cmd` `{ input }` → `IpcResponse<ShortFilmWorkspaceState>` */
export interface SwitchShortFilmDirectionInput {
  slug: string;
  previousIdeaSummaries?: string[];
  avoidNote?: string | null;
  expectedCommissionRev?: number | null;
}

export interface ProductionSourceAnchor {
  sourceKind: "selection" | "imported_script";
  commissionRev: number;
  commissionHash: string;
  selectionId?: string | null;
  selectionContentSha256?: string | null;
  briefRev?: number | null;
  briefHash?: string | null;
  scriptRev?: number | null;
  scriptContentSha256?: string | null;
}

export interface ProductionStaleness {
  briefOutdated: boolean;
  selectionMissingOrRevoked: boolean;
  selectionStaleForCommission: boolean;
  scriptStaleForSelection: boolean;
  storyboardStaleForScript: boolean;
  reasons: string[];
}

export interface ShortFilmScriptRevision {
  scriptRev: number;
  title: string;
  scriptText: string;
  contentSha256: string;
  origin: "llm_writer" | "user_import" | "user_edit" | "restore";
  editedByUser: boolean;
  sourceAnchor: ProductionSourceAnchor;
  parentScriptRev?: number | null;
  note?: string | null;
  createdAt: string;
  staleBranch: boolean;
  staleReason?: string | null;
  telemetry?: ShortFilmCallTelemetry | null;
}

export interface ShortFilmScriptSummary {
  scriptRev: number;
  title: string;
  origin: ShortFilmScriptRevision["origin"];
  editedByUser: boolean;
  createdAt: string;
  staleBranch: boolean;
  isActive: boolean;
  charCount: number;
}

/** 核心待建资产类型与必要性（仅视觉三类；无形声源不入表，单镜关键物证显式保护）。 */
export type FilmCoreAssetKind = "character" | "location" | "prop";
export type FilmCoreAssetImportance = "core_continuity" | "single_shot_key" | "explicit_binding";

/** 项目级核心待建资产定义（含状态变体与吸收的随身配饰/布景，供草卡与跨镜连戏）。 */
export interface FilmCoreAsset {
  assetKey: string;
  kind: FilmCoreAssetKind;
  name: string;
  stateLabel?: string | null;
  importance: FilmCoreAssetImportance;
  visualSummary?: string | null;
  bundledDetails?: string[];
  existingAssetRef?: string | null;
}

/** 单镜显式视觉参考意图条目。 */
export interface FilmShotVisualRef {
  assetKey: string;
  stateLabel?: string | null;
  role: "subject" | "location" | "key_prop" | "state_anchor";
  required: boolean;
  reason?: string | null;
}

/** 单镜参考意图（缺省代表旧稿未声明，绝不等同于“明确不用图”）。 */
export interface FilmShotReferenceIntent {
  visualRefs: FilmShotVisualRef[];
  noVisualRefsNeeded?: boolean;
  voiceOnlySpeakers: string[];
  voiceRefSpeakers: string[];
  setDressing: string[];
  spaceGroup?: string | null;
  stateTransition?: string | null;
}

/** 单镜内明确发声台词条目（供确定性语速校验与配音/drama_pack 投影）。 */
export interface FilmShotDialogueLine {
  speaker: string;
  line: string;
  vocalNote?: string | null;
  delivery?: "on_screen" | "off_screen" | "voice_over" | "phone_or_speaker" | string;
}

/** 结构化导演分镜单镜（1:1 映射画面、时码、声音、台词与资产；`assetRefs` 保留显式绑定旧语义）。 */
export interface FilmStoryboardShot {
  shotId: string;
  shotNumber: number;
  sceneHeading: string;
  startSec: number;
  endSec: number;
  durationSec: number;
  shotSize: string;
  cameraMovement: string;
  visualAction: string;
  dialogue: FilmShotDialogueLine[];
  ambientSfx: string;
  musicCue: string;
  subtitleText: string;
  transition: string;
  characters: string[];
  locations: string[];
  props: string[];
  assetRefs: string[];
  referenceIntent?: FilmShotReferenceIntent | null;
  directorNote?: string | null;
}

/** 分镜聚合资产清单（`characters` 仅收录视觉出镜角色，发声人单列 `voiceSpeakers`）。 */
export interface FilmStoryboardAssetRoster {
  characters: string[];
  locations: string[];
  props: string[];
  assetRefs: string[];
  voiceSpeakers?: string[];
}

/** 0ms 确定性分镜体检警示（仅提示与高亮，绝不阻断人工保存）。 */
export interface FilmStoryboardLintWarning {
  code:
    | "empty_storyboard"
    | "invalid_duration"
    | "timecode_gap_or_overlap"
    | "first_shot_nonzero_start"
    | "dialogue_rate_overload"
    | "subtitle_rate_overload"
    | "hidden_multi_cut"
    | "dialogue_in_silent_mode"
    | "duration_budget_deviation"
    | "missing_visual_action"
    | "speaker_not_in_characters"
    | "voice_only_in_visual_refs"
    | "unresolved_core_asset_key"
    | string;
  severity: "error" | "warning" | "info";
  shotId?: string | null;
  shotNumber?: number | null;
  message: string;
  metrics?: Record<string, number | string>;
}

/** 不可变导演分镜修订（`state/short_film/production/storyboards/rev_NNNN.json`）。 */
export interface ShortFilmStoryboardRevision {
  storyboardRev: number;
  title: string;
  /** 导演前置取舍与视听策略说明（R79 独立取舍思路，不混入镜头正文）。 */
  directorPlan: string;
  totalDurationSec: number;
  coreAssets?: FilmCoreAsset[] | null;
  shots: FilmStoryboardShot[];
  assetRoster: FilmStoryboardAssetRoster;
  rawText: string;
  parseWarnings: string[];
  lintWarnings: FilmStoryboardLintWarning[];
  contentSha256: string;
  origin: "llm_director" | "user_edit" | "restore";
  editedByUser: boolean;
  sourceAnchor: ProductionSourceAnchor;
  parentStoryboardRev?: number | null;
  note?: string | null;
  createdAt: string;
  staleBranch: boolean;
  staleReason?: string | null;
  telemetry?: ShortFilmCallTelemetry | null;
}

/** 分镜版本列表轻量摘要。 */
export interface ShortFilmStoryboardSummary {
  storyboardRev: number;
  title: string;
  origin: ShortFilmStoryboardRevision["origin"];
  editedByUser: boolean;
  shotCount: number;
  totalDurationSec: number;
  errorLintCount: number;
  warningLintCount: number;
  createdAt: string;
  staleBranch: boolean;
  isActive: boolean;
}

/** 按需只读审读单条发现（仅建议，绝不自动改稿或阻断导出）。 */
export interface FilmReviewFinding {
  severity: "contradiction" | "risk_to_verify" | "creative_note" | string;
  location: string;
  summary: string;
  evidence: string;
  suggestion: string;
}

/** 按需只读审读记录（`state/short_film/production/reviews/<reviewId>.json`）。 */
export interface FilmReviewRecord {
  reviewId: string;
  targetKind: "script" | "storyboard";
  targetRev: number;
  targetContentSha256: string;
  staleAfterEdit: boolean;
  overallSummary: string;
  strengths: string[];
  findings: FilmReviewFinding[];
  rawText: string;
  createdAt: string;
  telemetry?: ShortFilmCallTelemetry | null;
}

/** 剧本/分镜写操作乐观锁守卫。 */
export interface ProductionRevisionGuard {
  expectedRev: number;
  expectedContentSha256: string;
}

/** 命令 `short_film_generate_script_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface GenerateFilmScriptInput {
  slug: string;
  expectedCommissionRev?: number | null;
  expectedSelectionId?: string | null;
  userNote?: string | null;
}

/** 命令 `short_film_import_script_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface ImportFilmScriptInput {
  expectedActiveScriptRev: number | null;
  slug: string;
  title: string;
  scriptText: string;
  note?: string | null;
  expectedCommissionRev?: number | null;
}

/** 命令 `short_film_save_script_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface SaveFilmScriptInput {
  slug: string;
  title: string;
  scriptText: string;
  guard: ProductionRevisionGuard;
  note?: string | null;
}

/** 命令 `short_film_generate_storyboard_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface GenerateFilmStoryboardInput {
  slug: string;
  expectedScriptRev?: number | null;
  expectedScriptSha256?: string | null;
  userNote?: string | null;
}

/** 命令 `short_film_save_storyboard_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface SaveFilmStoryboardInput {
  slug: string;
  title: string;
  directorPlan: string;
  coreAssets?: FilmCoreAsset[] | null;
  shots: FilmStoryboardShot[];
  guard: ProductionRevisionGuard;
  note?: string | null;
}

/** 命令 `short_film_restore_production_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface RestoreFilmProductionInput {
  slug: string;
  targetKind: "script" | "storyboard";
  targetRev: number;
  note?: string | null;
}

/** 命令 `short_film_review_production_cmd`（参数 `{ input }`）→ `IpcResponse<FilmProductionState>` */
export interface ReviewFilmProductionInput {
  slug: string;
  targetKind: "script" | "storyboard";
  expectedRev?: number | null;
  expectedContentSha256?: string | null;
}

/** 短片制作工作区权威只读/写后响应视图。
 * 对应只读命令 `short_film_get_production_cmd`（参数 `{ slug }`）→ `IpcResponse<FilmProductionState>`。
 */
export interface FilmProductionState {
  slug: string;
  enabled: boolean;
  staleness: ProductionStaleness;
  activeScript?: ShortFilmScriptRevision | null;
  scriptRevisions: ShortFilmScriptSummary[];
  activeStoryboard?: ShortFilmStoryboardRevision | null;
  storyboardRevisions: ShortFilmStoryboardSummary[];
  reviews: FilmReviewRecord[];
  skillEvaluations: Record<ShortFilmSkillRole, ShortFilmSkillEvaluation>;
  lastNotice?: string | null;
  lastBranchKind?: "script" | "storyboard" | null;
  lastBranchRev?: number | null;
}
