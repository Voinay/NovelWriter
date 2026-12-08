/**
 * skills.ts —— 创作者 Skills 系统（内置通用 / 个人导入 / 小说提炼）领域类型定义。
 */

export type SkillScope = "premise" | "writing" | "rewrite" | "storyboard" | "assets" | "all";
export type SkillSource = "builtin" | "imported" | "distilled";
export type SkillFocusMode = "comprehensive" | "style_dialogue" | "pacing_hooks" | "cinematic";

export interface SkillSummary {
  id: string;
  name: string;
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

export const SKILL_SCOPE_OPTIONS: Array<{ id: SkillScope; zh: string; en: string }> = [
  { id: "all", zh: "全流程", en: "All" },
  { id: "premise", zh: "① 立项大纲", en: "① Premise" },
  { id: "writing", zh: "② 小说正文", en: "② Writing" },
  { id: "rewrite", zh: "改写精修", en: "Rewrite" },
  { id: "storyboard", zh: "③ 剧本分镜", en: "③ Storyboard" },
  { id: "assets", zh: "④ 资产场记", en: "④ Assets" },
];
