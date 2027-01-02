/**
 * stageRegistry.ts —— 顶层工作台定义、可见性派生与制作来源路由纯函数。
 *
 * 单一消费 Rust `WorkspaceDescriptor.routing`，杜绝 Header / App / 快捷键 / 各面板各自判断项目类型。
 */

import type { ProjectDetail, StudioStage } from "../types";

export type ProductionSource = "chapters" | "short_film" | "campaign";

export interface StageMeta {
  id: StudioStage;
  shortcut: string;
  keyDigit: string;
  zh: string;
  zhFull: string;
  en: string;
  enFull: string;
}

const ALL_STAGES: readonly StudioStage[] = [
  "setup",
  "novel",
  "script",
  "assets",
  "audiobook",
  "board",
  "export",
];

const SHORTCUT_KEY: Record<StudioStage, string> = {
  setup: "1",
  novel: "2",
  script: "3",
  assets: "4",
  audiobook: "5",
  board: "6",
  export: "7",
};

/** 按当前制作来源返回对应语义的工作台名称（去掉固定圈号，保留 ⌘1–7 稳定槽位）。 */
export function getStageMeta(stage: StudioStage, source: ProductionSource, projectMode?: string): StageMeta {
  const d = SHORTCUT_KEY[stage];
  const shortcut = `⌘${d}`;
  if (stage === "setup") {
    if (source === "short_film") {
      return { id: stage, shortcut, keyDigit: d, zh: "立项与创意", zhFull: "立项与创意委托", en: "Brief & Idea", enFull: "Film Brief & Idea", };
    }
    if (source === "campaign" || projectMode === "commercial_campaign") {
      return { id: stage, shortcut, keyDigit: d, zh: "活动策划", zhFull: "活动 Brief 与比稿审批", en: "Campaign", enFull: "Campaign Brief & Approval" };
    }
    return { id: stage, shortcut, keyDigit: d, zh: "立项", zhFull: "立项与总纲", en: "Setup", enFull: "Setup & Bible" };
  }
  if (stage === "novel") {
    if (source === "campaign" || projectMode === "commercial_campaign") {
      return { id: stage, shortcut, keyDigit: d, zh: "正文", zhFull: "活动故事正文", en: "Story", enFull: "Campaign Story Text" };
    }
    return { id: stage, shortcut, keyDigit: d, zh: "小说", zhFull: "小说创作", en: "Novel", enFull: "Novel Writing" };
  }
  if (stage === "script") {
    return { id: stage, shortcut, keyDigit: d, zh: "剧本与分镜", zhFull: "剧本与导演分镜", en: "Script & Shots", enFull: "Script & Director Shots" };
  }
  if (stage === "assets") {
    return { id: stage, shortcut, keyDigit: d, zh: "资产与配乐", zhFull: "角色·场景·道具·音色与配乐", en: "Assets & Audio", enFull: "Cast, Props, Voices & Music" };
  }
  if (stage === "audiobook") {
    return { id: stage, shortcut, keyDigit: d, zh: "有声读物", zhFull: "有声读物工坊 (.mp3)", en: "Audiobook", enFull: "Audiobook Studio (.mp3)" };
  }
  if (stage === "board") {
    return { id: stage, shortcut, keyDigit: d, zh: "总览", zhFull: "资产与分镜总览画布", en: "Overview", enFull: "Master Asset & Shot Overview" };
  }
  return { id: stage, shortcut, keyDigit: d, zh: "导出", zhFull: "交付与导出中心", en: "Export", enFull: "Delivery & Export Hub" };
}

/** 归一化来源枚举。 */
export function normalizeSource(raw: string | undefined | null): ProductionSource {
  if (raw === "short_film" || raw === "campaign" || raw === "chapters") return raw;
  return "chapters";
}

/** 归一化阶段枚举。 */
export function normalizeStage(raw: string | undefined | null): StudioStage {
  if (raw && (ALL_STAGES as readonly string[]).includes(raw)) return raw as StudioStage;
  return "setup";
}

/** 派生当前项目可用制作来源列表。 */
export function resolveAvailableSources(detail: ProjectDetail | null): ProductionSource[] {
  if (!detail) return ["chapters"];
  const r = detail.workspace?.routing;
  const ws = detail.workspace;
  let sources: ProductionSource[];
  if (r?.availableSources?.length) {
    sources = r.availableSources.map(normalizeSource);
  } else if (!ws) {
    sources = ["chapters"];
  } else if (ws.shortFilmEnabled && detail.chapterIndex.length === 0 && ws.currentBriefRev == null && ws.projectMode === "ip_story") {
    sources = ["short_film"];
  } else if (ws.projectMode === "commercial_campaign" || ws.currentBriefRev != null) {
    sources = ws.shortFilmEnabled ? ["campaign", "short_film"] : ["campaign"];
  } else {
    sources = ws.shortFilmEnabled ? ["chapters", "short_film"] : ["chapters"];
  }
  if (ws?.allowedActions?.includes("short_film_open") && !sources.includes("short_film")) {
    return [...sources, "short_film"];
  }
  return sources;
}

/** 派生当前项目与制作来源下可见的工作台集合（严格遵守隐藏不适用台规则）。 */
export function resolveVisibleStages(detail: ProjectDetail | null, source: ProductionSource): StudioStage[] {
  if (!detail) return [...ALL_STAGES];
  const r = detail.workspace?.routing;
  const fromRust = r?.visibleStagesBySource?.[source];
  if (fromRust?.length) {
    return fromRust.map(normalizeStage);
  }
  if (source === "short_film") return ["setup", "script", "assets", "board", "export"];
  if (source === "campaign") {
    if (detail.workspace?.deliveryKind === "copy_only") return ["setup", "assets", "board", "export"];
    return detail.chapterIndex.length > 0
      ? ["setup", "novel", "script", "assets", "audiobook", "board", "export"]
      : ["setup", "script", "assets", "board", "export"];
  }
  return [...ALL_STAGES];
}

/** 判定某工作台在当前项目与制作来源下是否可见（供 Header 和快捷键共用）。 */
export function isStageVisible(detail: ProjectDetail | null, source: ProductionSource, stage: StudioStage): boolean {
  return resolveVisibleStages(detail, source).includes(stage);
}

/** 派生打开或切换项目时的默认制作来源与默认工作台。 */
export function resolveDefaultWorkspace(detail: ProjectDetail | null): {
  source: ProductionSource;
  stage: StudioStage;
  assetsTab?: "bgm";
} {
  if (!detail) return { source: "chapters", stage: "setup" };
  const r = detail.workspace?.routing;
  const source = r?.defaultSource ? normalizeSource(r.defaultSource) : resolveAvailableSources(detail)[0] ?? "chapters";
  if (detail.storyBible?.music_first) {
    return { source, stage: "assets", assetsTab: "bgm" };
  }
  const candidate = r?.defaultStage ? normalizeStage(r.defaultStage) : (detail.chapterIndex.length > 0 ? "novel" : "setup");
  const visible = resolveVisibleStages(detail, source);
  const stage = visible.includes(candidate) ? candidate : (visible[0] ?? "setup");
  return { source, stage };
}

/** 返回某个来源的中文/英文展示名称。 */
export function getSourceLabel(source: ProductionSource, zh: boolean): string {
  if (source === "short_film") return zh ? "短片工作稿" : "Short Film Draft";
  if (source === "campaign") return zh ? "活动策划稿" : "Campaign Track";
  return zh ? "章节改编" : "Chapter Adaptation";
}
