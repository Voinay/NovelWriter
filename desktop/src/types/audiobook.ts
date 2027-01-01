/**
 * audiobook.ts —— NovelWriter Studio v0.4 有声读物工坊与多协议分职能模型配置领域类型定义。
 */

export type AudioTtsProvider = "fish" | "doubao" | "breeze" | "qwen" | "custom";
export type AudiobookMode = "full" | "teaser";

export type ApiProtocol = "openai_chat" | "openai_responses" | "anthropic" | "gemini";
export type ThinkingMode = "off" | "auto" | "on" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max";
export type ModelRoleId = "prose" | "reasoning" | "fast" | "asset_review" | "decision";

export interface RoleSlotInput {
  protocol: ApiProtocol;
  baseUrl: string;
  apiKey: string;
  model: string;
  thinking: ThinkingMode;
}

export interface MaskedRoleSlotView {
  protocol: ApiProtocol;
  baseUrl: string;
  keyConfigured: boolean;
  model: string;
  thinking: ThinkingMode;
  effectiveModel?: string;
  effectiveSource?: string;
  effectiveBaseUrl?: string;
  effectiveKeyConfigured?: boolean;
}

export interface RoleAndProxySettingsInput {
  globalProxy: string;
  bypassDomesticProxy: boolean;
  roles: Record<string, RoleSlotInput>;
}

export interface MaskedRoleAndProxyView {
  globalProxy: string;
  bypassDomesticProxy: boolean;
  roles: Record<string, MaskedRoleSlotView>;
}

export interface MaskedAudioSettings {
  volcengineBaseUrl: string;
  volcengineKeyConfigured: boolean;
  volcengineModel: string;
  fishAudioBaseUrl: string;
  fishAudioKeyConfigured: boolean;
  fishAudioModel: string;
  fishAudioProxy: string;
  qwenTtsBaseUrl: string;
  qwenTtsKeyConfigured: boolean;
  qwenTtsModel: string;
  customTtsBaseUrl: string;
  customTtsKeyConfigured: boolean;
  customTtsModel: string;
  customTtsVoice: string;
  audioBgmDir: string;
  audioSfxDir: string;
  audioQaEnabled: boolean;
  audioQaProtocol: "gemini" | "openai_chat" | string;
  audioQaBaseUrl: string;
  audioQaKeyConfigured: boolean;
  audioQaModel: string;
  globalProxyActive: boolean;
}

export interface AudioSettingsInput {
  volcengineBaseUrl: string;
  volcengineApiKey: string;
  volcengineModel: string;
  fishAudioBaseUrl: string;
  fishAudioApiKey: string;
  fishAudioModel: string;
  fishAudioProxy: string;
  qwenTtsBaseUrl: string;
  qwenTtsApiKey: string;
  qwenTtsModel: string;
  customTtsBaseUrl: string;
  customTtsApiKey: string;
  customTtsModel: string;
  customTtsVoice: string;
  audioBgmDir: string;
  audioSfxDir: string;
  audioQaEnabled: boolean;
  audioQaProtocol: string;
  audioQaBaseUrl: string;
  audioQaApiKey: string;
  audioQaModel: string;
}

export interface DoubaoVoicePreset {
  id: string;
  name: string;
  gender: string;
  role: string;
  tags: string[];
  description: string;
}

export interface FishModelOption {
  id: string;
  label: string;
  freeTier: boolean;
  recommended: boolean;
}

export interface BgmMoodOption {
  id: string;
  label: string;
  keywords: string[];
}

export interface BgmTrackInfo {
  id: string;
  name: string;
  path: string;
  mood: string;
  sizeBytes: number;
}

export interface AudiobookCatalogView {
  ffmpegAvailable: boolean;
  ffmpegPath: string;
  bgmLibraryDir: string;
  bgmTracks: BgmTrackInfo[];
  bgmMoods: BgmMoodOption[];
  sfxLibraryDir: string;
  sfxFileCount: number;
  sfxNames?: string[];
  doubaoVoices: DoubaoVoicePreset[];
  fishModels: FishModelOption[];
  savedVoices?: SavedAudiobookVoice[];
}

export interface SavedAudiobookVoice {
  provider: string;
  voiceId: string;
  alias: string;
  fetchedName: string;
  gender: string;
  note: string;
}

export interface FishVoiceOption {
  id: string;
  title: string;
  gender: "male" | "female" | "unknown" | string;
  desc: string;
}

export interface AudiobookCharacter {
  name: string;
  gender: string;
  role: string;
  persona: string;
}

export interface AudiobookLine {
  index: number;
  scene: number;
  speaker: string;
  text: string;
  tags: string[];
  bgmCue: "normal" | "climax_mute" | "scene_break_silence" | "ending_return" | string;
  sfxCue?: string;
  sfxPosition?: "auto" | "start" | "middle" | "end" | string;
  sfxAnchor?: string;
  sfxOnly?: boolean;
  innerThought?: boolean;
  speed?: number;
  gapAfterMs: number;
}

export interface SingleLineAudioResult {
  lineIndex: number;
  audioDataUrl: string;
  durationMs: number;
  seedUsed: number;
  remixedOutputMp3?: string | null;
  remixedDurationSec?: number | null;
}

export interface VoiceCastEntry {
  voiceId: string;
  voiceName: string;
  provider: string;
  reason?: string;
}

export interface AudiobookMixConfig {
  bgmVolume: number;
  sceneGapMs: number;
  defaultLineGapMs: number;
  climaxGapAfterMs: number;
  mutePadBeforeMs: number;
  mutePadAfterMs: number;
  debreathHighpassHz: number;
  debreathGateThreshold: number;
  debreathGateRatio: number;
  masterLufs: number;
}

export interface AudiobookScript {
  projectSlug: string;
  chapterNum: number;
  seriesTitle: string;
  title: string;
  mood: string;
  mode?: AudiobookMode | string;
  targetDurationSec: number;
  characters: AudiobookCharacter[];
  lines: AudiobookLine[];
  compiledAt: string;
}

export interface AudiobookWorkspaceBundle {
  script: AudiobookScript;
  cast: Record<string, VoiceCastEntry>;
  mixConfig: AudiobookMixConfig;
  episodeDir: string;
}

export interface AudiobookRenderRequest {
  slug: string;
  chapterNum: number;
  provider: AudioTtsProvider;
  fishModel: string;
  proxyOverride: string;
  bgmSelection: string;
  enableSfx: boolean;
  enableQa: boolean;
  mode: AudiobookMode;
  targetDurationSec: number;
  recompileScript: boolean;
}

export interface AudioQaReport {
  round1Score: number | null;
  round2Score: number | null;
  verdict: string;
  summary: string;
  repaired: boolean;
  repairedLineCount: number;
  skipped: boolean;
}

export interface AudiobookRenderReceipt {
  projectSlug: string;
  chapterNum: number;
  title: string;
  provider: string;
  fishModel: string | null;
  mood: string;
  lineCount: number;
  characterCount: number;
  durationSec: number;
  bgmUsed: string | null;
  bgmNote?: string | null;
  sfxUsed?: string[];
  outputMp3: string;
  episodeDir: string;
  cast: Record<string, VoiceCastEntry>;
  qaReport: AudioQaReport | null;
  renderedAt: string;
}

export interface BreezeSettingsInput {
  mode: "local_cli" | "http" | string;
  modelDir: string;
  cliPath: string;
  serverUrl: string;
  apiKey: string;
}

export interface MaskedBreezeSettings {
  mode: "local_cli" | "http" | string;
  modelDir: string;
  cliPath: string;
  serverUrl: string;
  apiKeyConfigured: boolean;
}

export interface BreezeStatusView {
  ready: boolean;
  activeMode: "local_cli" | "http" | string;
  runtimeFound: boolean;
  runtimePath: string;
  modelDirValid: boolean;
  modelArch: string;
  modelDtype: string;
  serverReachable: boolean;
  summary: string;
}

export interface AudiobookEpisodeSummary {
  chapterNum: number;
  title: string;
  provider: string | null;
  durationSec: number | null;
  outputMp3: string | null;
  renderedAt: string | null;
  hasScript: boolean;
  hasMp3: boolean;
  qaScore: number | null;
}
