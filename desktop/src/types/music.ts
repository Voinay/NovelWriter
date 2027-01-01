/**
 * music.ts —— 云端（用户自由新增）+ 本地部署音乐生成引擎类型定义。
 */

export interface MusicCloudEndpointInput {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKey: string;
  model: string;
  cachedModels: string[];
}

export interface MaskedMusicCloudEndpoint {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  apiKeyConfigured: boolean;
  model: string;
  cachedModels: string[];
}

export interface LocalMusicSettingsInput {
  enabled: boolean;
  engine: string;
  serverUrl: string;
  apiKey: string;
  model: string;
}

export interface MaskedLocalMusicSettings {
  enabled: boolean;
  engine: string;
  serverUrl: string;
  apiKeyConfigured: boolean;
  model: string;
}

export interface MusicSettingsInput {
  cloudEndpoints: MusicCloudEndpointInput[];
  local: LocalMusicSettingsInput;
}

export interface MaskedMusicSettings {
  cloudEndpoints: MaskedMusicCloudEndpoint[];
  local: MaskedLocalMusicSettings;
  googleAiStudioKeyConfigured?: boolean;
}

export interface MusicEndpointProbeResult {
  reachable: boolean;
  summary: string;
  models: string[];
}

export interface MusicPromptIntent {
  title: string;
  styleDescription: string;
  instruments: string[];
  mood: string;
  bpm?: number | null;
  keyAndMode: string;
  isInstrumental: boolean;
  lyrics: string;
  vocalPersona: string;
  durationSec?: number | null;
  vocalLanguage?: string;
  referenceAudioRelPath?: string;
}

export interface CompiledMusicPrompt {
  family: string;
  familyLabel: string;
  stylePrompt: string;
  lyrics: string;
  isInstrumental: boolean;
  notes: string;
}

export interface GenerateMusicRequest {
  slug: string;
  trackId: string;
  targetKind: "cloud" | "local" | "google_ai_studio";
  endpointId?: string | null;
  modelOverride?: string | null;
  intent: MusicPromptIntent;
  styleOverride?: string | null;
  lyricsOverride?: string | null;
}

export interface GeneratedMusicTrack {
  trackId: string;
  title: string;
  fileName: string;
  relPath: string;
  engineLabel: string;
  family: string;
  sizeBytes: number;
  compiledPrompt?: CompiledMusicPrompt | null;
  audioDataUrl?: string | null;
  createdAt: string;
}

export interface LyriaEnglishPack {
  titleEn: string;
  stylePromptEn: string;
  settingsEn: string;
  referenceVoiceEn: string;
  lyricsEn: string;
  isInstrumental: boolean;
  referenceAudioRelPath: string;
  referenceAudioAbsPath: string;
  fullCopyBundleEn: string;
}

/** 短稿声音意图。时间为预估秒数，本机音效只保留名称和来源证据。 */
export interface StoryScore {
  source_sha256: string;
  idea: string;
  seconds: number;
  music: { title: string; track_id: string; start_sec: number; end_sec: number; quiet: [number, number][] } | null;
  effects: { name: string; anchor: string; at_sec: number; foreground?: boolean }[];
  missing: string[];
}
