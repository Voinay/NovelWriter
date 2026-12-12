/**
 * audiobookService.ts —— 有声读物工坊 RPC 客户端封装（100% 映射 `IpcResponse<T>`）。
 */

import { convertFileSrc } from "@tauri-apps/api/core";
import { callIpc } from "./ipcService";

import type {
  AudioSettingsInput,
  AudiobookCatalogView,
  AudiobookEpisodeSummary,
  AudiobookLine,
  AudiobookMixConfig,
  AudiobookRenderReceipt,
  AudiobookRenderRequest,
  AudiobookScript,
  AudiobookWorkspaceBundle,
  BreezeSettingsInput,
  BreezeStatusView,
  FishVoiceOption,
  MaskedAudioSettings,
  MaskedBreezeSettings,
  MaskedRoleAndProxyView,
  RoleAndProxySettingsInput,
  SavedAudiobookVoice,
  SingleLineAudioResult,
  VoiceCastEntry,
} from "../types/audiobook";
import type { MaskedSettingsView, ProjectDetail, VoicePreviewResult } from "../types";

export function fetchRoleAndProxySettings() {
  return callIpc<MaskedRoleAndProxyView>("get_role_proxy_settings_cmd");
}

export function saveRoleAndProxySettings(settings: RoleAndProxySettingsInput) {
  return callIpc<MaskedRoleAndProxyView>("save_role_proxy_settings_cmd", { settings });
}

export function fetchAudioSettings() {
  return callIpc<MaskedAudioSettings>("get_audio_settings_cmd");
}

export function saveAudioSettings(settings: AudioSettingsInput) {
  return callIpc<MaskedAudioSettings>("save_audio_settings_cmd", { settings });
}

export function fetchAudiobookCatalog() {
  return callIpc<AudiobookCatalogView>("get_audiobook_catalog_cmd");
}

export function fetchProjectAudiobooks(slug: string) {
  return callIpc<AudiobookEpisodeSummary[]>("list_project_audiobooks_cmd", { slug });
}

export function fetchAudiobookWorkspace(slug: string, chapterNum: number) {
  return callIpc<AudiobookWorkspaceBundle | null>("get_audiobook_workspace_cmd", {
    slug,
    chapterNum,
  });
}

export function compileAudiobookScript(params: {
  slug: string;
  chapterNum: number;
  provider: string;
  mode?: string;
  targetDurationSec: number;
  proxyOverride?: string;
}) {
  return callIpc<AudiobookWorkspaceBundle>("compile_audiobook_script_cmd", {
    slug: params.slug,
    chapterNum: params.chapterNum,
    provider: params.provider,
    mode: params.mode || "full",
    targetDurationSec: params.targetDurationSec,
    proxyOverride: params.proxyOverride?.trim() || null,
  });
}

export function saveAudiobookWorkspace(params: {
  slug: string;
  chapterNum: number;
  script: AudiobookScript;
  cast: Record<string, VoiceCastEntry>;
  mixConfig: AudiobookMixConfig;
}) {
  return callIpc<AudiobookWorkspaceBundle>("save_audiobook_workspace_cmd", params);
}

export function renderAudiobook(request: AudiobookRenderRequest) {
  return callIpc<AudiobookRenderReceipt>("render_audiobook_cmd", { request });
}

export function cancelAudiobookTask() {
  return callIpc<boolean>("cancel_audiobook_cmd");
}

export async function readAudiobookAudioUri(slug: string, audioPath: string) {
  const ticket = crypto.randomUUID().replaceAll("-", "");
  const { data } = await callIpc<string>("read_audiobook_audio_cmd", { slug, audioPath, ticket });
  const release = () => {
    void callIpc<string>("read_audiobook_audio_cmd", { slug, audioPath: "", ticket, close: true }).catch(() => undefined);
  };
  if (data === ticket) {
    try { return { data: convertFileSrc(ticket, "nwaudio"), release }; }
    catch (error) { release(); throw error; }
  }
  if (data.startsWith("data:audio/mpeg;base64,") && data.length < 6 * 1024 * 1024) return { data, release: () => undefined };
  throw new Error("无法打开分段试听，请更新桌面应用");
}

export function readAudiobookLineAudio(params: {
  slug: string;
  chapterNum: number;
  lineIndex: number;
  provider: string;
  fishModel?: string;
}) {
  return callIpc<SingleLineAudioResult>("read_audiobook_line_audio_cmd", {
    slug: params.slug,
    chapterNum: params.chapterNum,
    lineIndex: params.lineIndex,
    provider: params.provider,
    fishModel: params.fishModel ?? null,
  });
}

export function rerollAudiobookLine(params: {
  slug: string;
  chapterNum: number;
  lineIndex: number;
  updatedLine?: AudiobookLine;
  provider: string;
  fishModel?: string;
  proxyOverride?: string;
  seed?: number;
  remixChapter?: boolean;
  remixOnly?: boolean;
}) {
  return callIpc<SingleLineAudioResult>("reroll_audiobook_line_cmd", {
    slug: params.slug,
    chapterNum: params.chapterNum,
    lineIndex: params.lineIndex,
    updatedLine: params.updatedLine ?? null,
    provider: params.provider,
    fishModel: params.fishModel ?? null,
    proxyOverride: params.proxyOverride ?? null,
    seed: params.seed ?? null,
    remixChapter: Boolean(params.remixChapter),
    remixOnly: Boolean(params.remixOnly),
  });
}

export function fetchFishVoices() {
  return callIpc<FishVoiceOption[]>("list_fish_voices_cmd");
}

export function previewAudiobookVoice(params: {
  provider: string;
  voiceId: string;
  sampleText?: string;
}) {
  return callIpc<string>("preview_audiobook_voice_cmd", {
    provider: params.provider,
    voiceId: params.voiceId,
    sampleText: params.sampleText ?? null,
  });
}

export function lookupFishVoiceById(voiceId: string) {
  return callIpc<FishVoiceOption>("lookup_fish_voice_cmd", { voiceId });
}

export function saveAudiobookVoice(voice: SavedAudiobookVoice) {
  return callIpc<SavedAudiobookVoice[]>("save_audiobook_voice_cmd", { voice });
}

export function deleteAudiobookVoice(provider: string, voiceId: string) {
  return callIpc<SavedAudiobookVoice[]>("delete_audiobook_voice_cmd", { provider, voiceId });
}

export function importAudiobookBgm(params: {
  fileName: string;
  moodTag: string;
  dataBase64: string;
}) {
  return callIpc<[string, AudiobookCatalogView]>("import_audiobook_bgm_cmd", params);
}

export function saveProjectsDir(projectsDir: string) {
  return callIpc<MaskedSettingsView>("save_projects_dir_cmd", { projectsDir });
}

export function saveAiCanvasAppPath(aiCanvasAppPath: string) {
  return callIpc<MaskedSettingsView>("save_ai_canvas_app_path_cmd", { aiCanvasAppPath });
}

export function previewAudiobookSfx(sfxName: string) {
  return callIpc<string>("preview_audiobook_sfx_cmd", { sfxName });
}

export function importAudiobookSfx(params: {
  fileName: string;
  displayName: string;
  dataBase64: string;
}) {
  return callIpc<[string, AudiobookCatalogView]>("import_audiobook_sfx_cmd", params);
}

export function fetchBreezeSettings() {
  return callIpc<MaskedBreezeSettings>("get_breeze_settings_cmd");
}

export function saveBreezeSettings(settings: BreezeSettingsInput) {
  return callIpc<MaskedBreezeSettings>("save_breeze_settings_cmd", { settings });
}

export function probeBreezeStatus() {
  return callIpc<BreezeStatusView>("probe_breeze_status_cmd");
}

export function breezeDesignCharacterVoice(params: {
  slug: string;
  characterName: string;
  designPrompt: string;
  previewText: string;
  seed?: number;
}) {
  return callIpc<VoicePreviewResult>("breeze_design_character_voice_cmd", {
    slug: params.slug,
    characterName: params.characterName,
    designPrompt: params.designPrompt,
    previewText: params.previewText,
    seed: params.seed ?? null,
  });
}

export function breezeLockReferenceAudio(params: {
  slug: string;
  characterName: string;
  previewText: string;
  designPrompt: string;
  audioDataUrl: string;
}) {
  return callIpc<ProjectDetail>("breeze_lock_reference_audio_cmd", params);
}

export function breezeClearReferenceAudio(slug: string, characterName: string) {
  return callIpc<ProjectDetail>("breeze_clear_reference_audio_cmd", { slug, characterName });
}

export function breezePreviewCharacterVoice(params: {
  slug: string;
  characterName: string;
  customLine?: string;
}) {
  return callIpc<VoicePreviewResult>("breeze_preview_character_voice_cmd", {
    slug: params.slug,
    characterName: params.characterName,
    customLine: params.customLine ?? null,
  });
}
