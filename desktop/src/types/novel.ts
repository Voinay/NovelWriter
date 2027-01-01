/**
 * novel.ts —— 正交题材/导向配置、作品设定圣经、连载章节与防吃书账本领域类型。
 *
 * 所有跨组件共享的小说侧数据结构集中在此定义，禁止在视图组件内重复声明。
 */

import type { WorkspaceDescriptor } from "./campaign";
import type { DramaPack, MusicPack, StyledAssetsPack, VoiceCastPack } from "./drama";
import type { DirectorRecommendation } from "./skills";

export interface GenrePreset {
  id: string;
  group?: string;
  label: string;
  recommendedOrientation: "ai_visual" | "human_novel" | string;
  summary: string;
}
export interface ContentLanguageOption {
  code: string;
  labelZh: string;
  labelEn: string;
  defaultVoiceTag: string;
}
export interface FlavorMenuItem {
  id: string;
  label: string;
  genre_id: string;
  hint: string;
}
export interface ReferenceCheckResult {
  ref_title: string;
  known: boolean;
  honest_reply?: string;
  confirm_one_liner?: string;
  extracted_dna?: string[];
  anti_copy_guard?: string;
  suggested_flavor_menu?: FlavorMenuItem[];
}

/** Decision 2×2 完整度×俗套度智能分流回执。 */
export interface PremiseRoute {
  scope?: "open" | "anchored" | "serial" | "compact";
  degraded?: boolean;
  completeness: number;
  cliche_mass_market_prob: number;
  distinctive_spark_score: number;
  quadrant:
    | "Q1_VAGUE_GENERATE"
    | "Q2_CLICHE_MUTATE"
    | "Q3_SHARP_SPARK_EXPAND"
    | "Q4_PRESERVE_ORIGINAL"
    | string;
}

/** 防坍塌 3 档高概念设定卡单张结构（含 150 字开篇实景切片）。 */
export interface PremiseCard {
  tier: string;
  tier_label: string;
  recommended?: boolean;
  working_title: string;
  engine_dna?: string;
  one_line_irony: string;
  protagonist_job_and_plight: string;
  rule_teeth_and_loophole: string;
  iceberg_secret_do_not_dump_early: string;
  opening_150_scene_slice: string;
  future_3_distinct_cases?: string[];
}
/** 2×2 设定工坊会话持久化结构（`premise_session.json`）。 */
export interface PremiseSession {
  launchCast?: import("./ipVault").SavedCast;
  draftCast?: import("./ipVault").SavedCast;
  status: "PRESERVE_READY" | "CARDS_READY" | "CONFIRMED" | string;
  original_raw_idea?: string;
  raw_input: string;
  domain?: string;
  flavor_ids?: string[];
  reference_check?: ReferenceCheckResult | null;
  route?: PremiseRoute;
  batch_no?: number;
  last_refresh_feedback?: string;
  creative_brief?: string;
  cards_pack?: {
    detected_emotional_core?: string;
    friendly_opening_note?: string;
    cards?: PremiseCard[];
  } | null;
  selected_tier?: string;
  used_jobs?: string[];
  used_rule_teeth?: string[];
}

/** 项目级正交创作基线（题材 × AI视觉/真人细腻导向 + 出海创作目标语种）。 */
export interface CreationProfile {
  episodeLength?: import("./cutLength").CutLength;
  adaptationGoal?: import("./adaptation").AdaptationGoal;
  genreId: string;
  genreLabel: string;
  subFlavors?: string[];
  orientation: "ai_visual" | "human_novel" | string;
  perspective: "third" | "first" | string;
  targetChapterWords: number;
  pacingDensity: "fast" | "balanced" | "immersive" | string;
  humorWeight: "serious" | "witty" | "dense" | string;
  sceneConvergence: boolean;
  contentLanguage?: string;
  plannedTotalChapters?: number;
  endingMode?: string;
  directorPlan?: DirectorRecommendation | null;
}

/** 左侧剧集书架展示的轻量项目摘要。 */
export interface ProjectOverview {
  slug: string;
  seriesTitle: string;
  genreAndTone: string;
  orientation: string;
  contentLanguage?: string;
  logline: string;
  chapterCount: number;
  totalChars: number;
  continuityFactsCount: number;
  parentProject?: string | null;
  branchedAtChapter?: number | null;
  branchNote?: string | null;
  hasGreenlightSession: boolean;
  hasDramaPack: boolean;
  hasAicanvasArchive: boolean;
  updatedAt: string;
  projectMode?: string;
  storyType?: string | null;
  ipId?: string | null;
  ipName?: string | null;
  workflowStatus?: string;
  deliveryKind?: string;
}

/** AI Canvas 本机已关联目标与单次交接回执。 */
export interface AiCanvasSyncTarget {
  lineageId: string;
  projectId: string;
  projectName: string;
}

export interface AiCanvasSyncReceipt {
  requestId: string;
  status: "needsReview" | "applied" | "noChanges" | "rejected" | "cancelled";
  message?: string;
}

/** 本地零套话/零说教可读性扫描报告（v3.1 双端对齐）。 */
export interface ReadabilityReport {
  charCount: number;
  paragraphCount: number;
  aiSlopCount: number;
  negationPivotCount?: number;
  negationPivotExcess?: string[];
  announcerLineCount?: number;
  announcerLines?: string[];
  mindMouthTicCount?: number;
  actionTicExcess?: Record<string, number>;
  wikiLectureCount: number;
  camJargonCount: number;
  denseSimileParaCount: number;
  spoilerHits: string[];
  openingPrematureTerms: string[];
  strayEnglishWords: string[];
  sentenceLenStd: number;
  aiFlavorScore?: number;
  paraUniformityRatio?: number;
  telegraphicWarning?: boolean;
  aiRiskHints?: string[];
  errorWeight?: number;
  allClean: boolean;
}

/** 超长篇（100～1000+ 章）使用的轻量单章目录与剧情简要条目。 */
export interface ChapterIndexItem {
  chapterNum: number;
  title: string;
  charCount: number;
  synopsis: string;
  hookNote: string;
  allClean: boolean;
}

/** 单章历史快照条目（重写前自动归档，支持 1 秒恢复）。 */
export interface ChapterRevision {
  fileName: string;
  createdAtTs: number;
  charCount: number;
  preview: string;
}

/** 单章完整正文与 v3.1 三重质检快照。 */
export interface ChapterFull {
  chapterNum: number;
  title: string;
  charCount: number;
  text: string;
  eval?: {
    chapter_num?: number;
    continuity_audit?: {
      has_high_bugs?: boolean;
      high_bugs?: Array<{
        severity?: string;
        category?: string;
        quote_or_loc?: string;
        fix_suggestion?: string;
      }>;
      all_bugs?: Array<{
        severity?: string;
        category?: string;
        quote_or_loc?: string;
        fix_suggestion?: string;
      }>;
    };
    decision?: {
      degraded?: boolean;
      living_voice_and_immersion?: number;
      unpredictability_and_logic?: number;
      page_turner_hook_pull?: number;
      formulaic_or_loredump_risk?: number;
      composite?: number;
      effortless_immersion?: number;
      charm_humor_and_payoff?: number;
      synopsis_summary_feel?: number;
      verdict?: string;
    };
  } | null;
  readability: ReadabilityReport;
}

/** 双轨立项单题选择卡中的单个选项（A/B/C）。 */
export interface GreenlightOption {
  key: string;
  recommended?: boolean;
  title: string;
  concrete_detail: string;
  tradeoff_note: string;
}

/** 当前待用户拍板的单题数据。 */
export interface GreenlightQuestion {
  round: number;
  total_planned_rounds: number;
  focus_gap: string;
  question_to_user: string;
  options: GreenlightOption[];
}

/** 双轨立项体检会话完整状态。 */
export interface GreenlightSession {
  launchCast?: import("./ipVault").SavedCast;
  draftCast?: import("./ipVault").SavedCast;
  raw_input: string;
  status: string;
  current_round: number;
  max_rounds: number;
  audit?: {
    working_title?: string;
    editor_honest_summary?: string;
    dual_track_verdict?: {
      novel_track?: { grade: string; strengths: string; risks: string };
      drama_canvas_track?: { grade: string; strengths: string; risks: string };
    };
    hypothetical_ep4_to_8?: string[];
  };
  qa_history?: Array<{ round: number; question: string; user_choice?: string; user_input?: string }>;
  pending_question?: GreenlightQuestion | null;
}

/** 跨章防吃书滚动账本。 */
export interface RollingLedger {
  exact_last_ending_moment?: string;
  hard_continuity_facts?: string[];
  character_voice_anchors?: Array<{ name: string; voice_and_habit: string }>;
  used_gags_and_plots_blacklist?: string[];
}

/** 全局可随时编辑的《作品设定圣经（Story Bible）》。 */
export interface StoryBible {
  music_first?: boolean;
  series_title?: string;
  engine_dna?: string;
  genre_and_tone?: string;
  narrative_voice_guide?: string;
  logline?: string;
  ch1_opening_forbidden_terms?: string[];
  forbidden_premature_spoilers?: string[];
  show_dont_tell_playbook?: Array<{
    rule_name: string;
    forbid_wiki_tell: string;
    must_act_out_as: string;
  }>;
  characters?: Array<{
    name: string;
    role: string;
    vivid_traits: string;
    speech_style: string;
  }>;
  chapters_plan?: Array<{
    chapter_num: number;
    title: string;
    scene_1_detail?: string;
    scene_2_detail?: string;
    comedy_and_payoff_highlight?: string;
    chapter_end_hook?: string;
  }>;
}

/** 零成本章节改写「待同步」与角色增减检测快照。 */
export interface ProjectSyncStatus {
  staleArchivistChapters: number[];
  staleAudiobookChapters: number[];
  absentCharacterNames: string[];
  roleChangeNotice?: string | null;
}

export interface ProjectDetail {
  /** 立项当时的只读试读记录，不作为后续生成输入。 */
  shortRead?: import("./shortRead").ShortRead | null;
  overview: ProjectOverview;
  workspace?: WorkspaceDescriptor;
  creationProfile: CreationProfile;
  storyBible: StoryBible;
  greenlightCard?: Record<string, unknown> | null;
  greenlightSession?: GreenlightSession | null;
  draftSession?: string | null;
  pendingCast?: import("./ipVault").CastPlan | null;
  premiseSession?: PremiseSession | null;
  latestLedger?: RollingLedger | null;
  archivistLedger?: {
    synced_chapters?: number[];
    chapter_appearances?: Record<string, { present_character_names?: string[]; present_scene_names?: string[]; present_prop_names?: string[] }>;
  } | null;
  compiledIntentSheet?: string | null;
  chapterIndex: ChapterIndexItem[];
  chapters: ChapterFull[];
  voiceCast: VoiceCastPack;
  styledAssets: StyledAssetsPack;
  dramaPack?: DramaPack | null;
  musicPack?: MusicPack | null;
  syncStatus?: ProjectSyncStatus;
  standardExportDir?: string | null;
  latestCanvasProject?: string | null;
  aicanvasArchivePath?: string | null;
  aicassetsArchivePath?: string | null;
}
