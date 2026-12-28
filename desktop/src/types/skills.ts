/**
 * skills.ts —— 创作者 Skills 系统（内置通用 / 个人导入 / 小说提炼）领域类型定义。
 */

export type SkillScope = "premise" | "writing" | "rewrite" | "storyboard" | "assets" | "all";
export type SkillSource = "builtin" | "imported" | "distilled";
export type SkillCategory = "structure" | "plot" | "craft" | "polish" | "cinema" | "commercial";
export type SkillFocusMode = "comprehensive" | "style_dialogue" | "pacing_hooks" | "cinematic";

export interface SkillSummary {
  id: string;
  name: string;
  category: SkillCategory | string;
  description: string;
  scopes: string[];
  source: SkillSource;
  sourceProject: string;
  builtin: boolean;
  enabledForProject: boolean;
  enabledByDefault: boolean;
  referenceCount: number;
  charCount: number;
}

export interface SkillDetail {
  summary: SkillSummary;
  body: string;
  rawMarkdown: string;
  references: string[];
}

export interface SaveSkillInput {
  id?: string | null;
  name: string;
  category?: SkillCategory | string | null;
  description: string;
  scopes: string[];
  body: string;
  source?: string | null;
  sourceProject?: string | null;
}

export interface DistillSkillRequest {
  slug: string;
  chapterNums: number[];
  skillName: string;
  scopes: string[];
  focusMode: SkillFocusMode;
  customNote: string;
  autoEnable: boolean;
}

export interface RecommendedSkillItem {
  id: string;
  name: string;
  reason: string;
  scopes: string[];
}

export interface DirectorRecommendation {
  recommendedGenreId: string;
  recommendedGenreLabel: string;
  recommendedSubFlavors: string[];
  narrativeFrameworkId: string;
  narrativeFrameworkLabel: string;
  openingStrategyId: string;
  openingStrategyLabel: string;
  engineDna: string;
  openingCurve: string;
  toneSummary: string;
  readerOnboardingPlan: string;
  coreConflictAndTwistSeed: string;
  suggestedEndingMode: string;
  suggestedTotalChapters: number;
  endingReason: string;
  recommendedSkills: RecommendedSkillItem[];
}

export const SKILL_SCOPE_OPTIONS: Array<{ id: SkillScope; zh: string; en: string }> = [
  { id: "all", zh: "全流程", en: "All" },
  { id: "premise", zh: "① 立项大纲", en: "① Premise" },
  { id: "writing", zh: "② 小说正文", en: "② Writing" },
  { id: "rewrite", zh: "改写精修", en: "Rewrite" },
  { id: "storyboard", zh: "③ 剧本分镜", en: "③ Storyboard" },
  { id: "assets", zh: "④ 资产场记", en: "④ Assets" },
];

export const SKILL_CATEGORY_OPTIONS: Array<{ id: SkillCategory; zh: string; en: string }> = [
  { id: "structure", zh: "立项架构", en: "Structure" },
  { id: "plot", zh: "情节钩子", en: "Plot & Hooks" },
  { id: "craft", zh: "文笔情绪", en: "Prose & Craft" },
  { id: "polish", zh: "去AI味与过审", en: "De-AI & Review" },
  { id: "cinema", zh: "漫剧分镜", en: "Storyboard" },
  { id: "commercial", zh: "IP商业与创意广告", en: "IP & Commercial" },
];
