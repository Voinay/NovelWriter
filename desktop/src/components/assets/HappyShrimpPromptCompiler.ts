/**
 * HappyShrimpPromptCompiler.ts —— HappyShrimp 专属音乐 Prompt 编译与规范输入构造。
 *
 * 业务不变量：
 * 1. 纯函数、无 React/Tauri 依赖，支持独立单测；
 * 2. 缺省/空白/非正数字段严禁凑数或拼入默认占位文案；
 * 3. 自动人声无歌词模式（instrumental=false 且 lyrics 空白）绝不提交 title/style/lyrics；
 */

import type {
  HappyShrimpMusicInput,
  HappyShrimpRegion,
} from "../../types/happyshrimp";

export const MAX_HAPPYSHRIMP_PROMPT_LENGTH = 5000;
export const DEFAULT_HAPPYSHRIMP_MODEL = "happyshrimp-2.0";

export type HappyShrimpGenerationMode =
  | "instrumental"
  | "custom_vocal"
  | "auto_vocal";

import type { MusicPromptIntent } from "../../types/music";

export interface HappyShrimpDraftFields {
  instrumental: boolean;
  prompt: string;
  lyrics: string;
  title: string;
  style: string;
}

export interface HappyShrimpPayloadDraft extends HappyShrimpDraftFields {
  model: string;
  batchSize: number;
  negativeTags: string;
  vocalGender: string;
  styleWeight: string;
  weirdness: string;
}

function cleanText(raw: string | null | undefined): string {
  return typeof raw === "string" ? raw.trim() : "";
}

function cleanUniqueList(items: readonly string[] | null | undefined): string[] {
  if (!Array.isArray(items)) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of items) {
    const trimmed = cleanText(item);
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}

/**
 * 将上游 MusicPromptIntent 编译为 HappyShrimp 专属提示词，缺省字段不凑数。
 */
export function compileHappyShrimpPrompt(intent: MusicPromptIntent): string {
  const parts: string[] = [];

  const styleDesc = cleanText(intent.styleDescription);
  if (styleDesc) parts.push(styleDesc);

  if (intent.mood.trim()) parts.push(`情绪：${intent.mood.trim()}`);

  const instruments = cleanUniqueList(intent.instruments);
  if (instruments.length > 0) parts.push(`乐器：${instruments.join("、")}`);

  if (typeof intent.bpm === "number" && Number.isFinite(intent.bpm) && intent.bpm > 0) {
    parts.push(`${Math.round(intent.bpm)} BPM`);
  }

  const keyAndMode = cleanText(intent.keyAndMode);
  if (keyAndMode) parts.push(keyAndMode);

  const isInstrumental = Boolean(intent.isInstrumental);
  const vocalPersona = cleanText(intent.vocalPersona);
  if (!isInstrumental && vocalPersona) {
    parts.push(`人声声线：${vocalPersona}`);
  }

  if (!isInstrumental && intent.vocalLanguage?.trim()) parts.push(`演唱语言：${intent.vocalLanguage.trim()}`);
  if (intent.durationSec && intent.durationSec > 0 && Number.isFinite(intent.durationSec)) {
    parts.push(`目标时长约 ${intent.durationSec} 秒`);
  }
  return parts.join("，");
}

export function resolveHappyShrimpGenerationMode(
  instrumental: boolean,
  lyrics: string,
): HappyShrimpGenerationMode {
  if (instrumental) return "instrumental";
  return cleanText(lyrics) ? "custom_vocal" : "auto_vocal";
}

export function parseOptionalFiniteNumber(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) ? parsed : undefined;
}

export function buildHappyShrimpMusicInput(
  draft: HappyShrimpPayloadDraft,
  region: HappyShrimpRegion,
  fallbackModel = DEFAULT_HAPPYSHRIMP_MODEL,
): HappyShrimpMusicInput {
  const mode = resolveHappyShrimpGenerationMode(draft.instrumental, draft.lyrics);
  const prompt = cleanText(draft.prompt);
  const model = cleanText(draft.model) || fallbackModel;
  const batchSize = draft.batchSize;

  const input: HappyShrimpMusicInput = {
    region,
    prompt,
    instrumental: draft.instrumental,
    batchSize,
    model,
  };

  if (mode === "custom_vocal") {
    const lyrics = cleanText(draft.lyrics);
    if (lyrics) input.lyrics = lyrics;
  }

  if (mode !== "auto_vocal") {
    const title = cleanText(draft.title);
    if (title) input.title = title;
    const style = cleanText(draft.style);
    if (style) input.style = style;
  }

  const negativeTags = cleanText(draft.negativeTags);
  if (negativeTags) input.negativeTags = negativeTags;

  if (!draft.instrumental) {
    const vocalGender = cleanText(draft.vocalGender);
    if (vocalGender) input.vocalGender = vocalGender;
  }

  const styleWeight = parseOptionalFiniteNumber(draft.styleWeight);
  if (styleWeight !== undefined) input.styleWeight = styleWeight;

  const weirdness = parseOptionalFiniteNumber(draft.weirdness);
  if (weirdness !== undefined) input.weirdness = weirdness;

  return input;
}

/**
 * 生成规范输入的确定性指纹，用于绑定报价并拦截并发修改或跨站点误提交。
 */
export function serializeHappyShrimpMusicInput(
  input: HappyShrimpMusicInput,
): string {
  return JSON.stringify({
    region: input.region,
    model: input.model ?? "",
    batchSize: input.batchSize ?? 1,
    instrumental: Boolean(input.instrumental),
    prompt: input.prompt,
    lyrics: input.lyrics ?? null,
    title: input.title ?? null,
    style: input.style ?? null,
    negativeTags: input.negativeTags ?? null,
    vocalGender: input.vocalGender ?? null,
    styleWeight: input.styleWeight ?? null,
    weirdness: input.weirdness ?? null,
  });
}
