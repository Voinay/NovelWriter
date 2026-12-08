/**
 * polish.ts —— 单章一键去 AI 味精修与平台投稿错别字/敏感词体检领域类型。
 */

import type { ProjectDetail } from "./novel";

export type DeAiPolishMode = "gentle" | "deep";
export type ProofreadPlatform = "general" | "tomato" | "qidian" | "zhihu";

/** 单章一键去 AI 味精修回执（含改前/改后 AI 味指数与快照名）。 */
export interface DeAiPolishResult {
  detail: ProjectDetail;
  beforeScore: number;
  afterScore: number;
  beforeHints: string[];
  afterHints: string[];
  backupFile?: string | null;
  keptOriginal: boolean;
  summary: string;
}

/** 单条错别字/标点校对建议（支持前端一键替换进正文）。 */
export interface ProofreadTypo {
  original: string;
  suggested: string;
  reason: string;
  excerpt: string;
}

/** 单条平台敏感/违禁/体例风险提示。 */
export interface ProofreadSensitive {
  snippet: string;
  category: string;
  riskLevel: "high" | "medium" | "low" | string;
  suggestion: string;
}

/** 投稿前错别字与敏感词体检报告。 */
export interface ProofreadReport {
  chapterNum: number;
  platform: ProofreadPlatform | string;
  charCount: number;
  typos: ProofreadTypo[];
  sensitiveFlags: ProofreadSensitive[];
  disclaimer: string;
}
