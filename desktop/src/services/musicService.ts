/**
 * musicService.ts —— 云端/本地音乐引擎配置、连通探测、提示词转译与 BGM 生成 RPC 封装。
 */

import { callIpc } from "./ipcService";

import type { ProjectDetail } from "../types/novel";
import type {
  CompiledMusicPrompt,
  GenerateMusicRequest,
  GeneratedMusicTrack,
  LyriaEnglishPack,
  MaskedMusicSettings,
  MusicEndpointProbeResult,
  MusicPromptIntent,
  MusicSettingsInput,
} from "../types/music";

export function fetchMusicSettings() {
  return callIpc<MaskedMusicSettings>("get_music_settings_cmd");
}

export function saveMusicSettings(settings: MusicSettingsInput) {
  return callIpc<MaskedMusicSettings>("save_music_settings_cmd", { settings });
}

export function probeMusicEndpoint(params: {
  endpointId?: string | null;
  baseUrl: string;
  apiKeyOverride?: string | null;
  isLocal: boolean;
}) {
  return callIpc<MusicEndpointProbeResult>("probe_music_endpoint_cmd", {
    endpointId: params.endpointId ?? null,
    baseUrl: params.baseUrl,
    apiKeyOverride: params.apiKeyOverride?.trim() || null,
    isLocal: params.isLocal,
  });
}

export function previewCompiledMusicPrompt(params: {
  intent: MusicPromptIntent;
  modelId: string;
  protocolOrEngine: string;
}) {
  return callIpc<CompiledMusicPrompt>("preview_compiled_music_prompt_cmd", params);
}

export function buildLyriaEnglishPack(slug: string, intent: MusicPromptIntent) {
  return callIpc<LyriaEnglishPack>("build_lyria_english_pack_cmd", { slug, intent });
}

export function importProjectMusic(params: {
  slug: string;
  trackId: string;
  title: string;
  fileName: string;
  audioBase64: string;
}) {
  return callIpc<GeneratedMusicTrack>("import_project_music_cmd", params);
}

export function generateProjectMusic(request: GenerateMusicRequest) {
  return callIpc<GeneratedMusicTrack>("generate_project_music_cmd", { request });
}

export function listProjectMusic(slug: string) {
  return callIpc<GeneratedMusicTrack[]>("list_project_music_cmd", { slug });
}

export function readProjectMusicAudio(slug: string, fileName: string) {
  return callIpc<string>("read_project_music_audio_cmd", { slug, fileName });
}

export function promoteProjectMusicToBgm(slug: string, fileName: string, moodTag: string) {
  return callIpc<string>("promote_project_music_to_bgm_cmd", { slug, fileName, moodTag });
}

export function regenerateVocalSong(params: {
  slug: string;
  directionId: string;
  songIndex: number;
  singerName: string;
  userNote: string;
}) {
  return callIpc<ProjectDetail>("regenerate_vocal_song_cmd", params);
}

export function synthesizeLongVocalReference(slug: string, characterId: string) {
  return callIpc<ProjectDetail>("synthesize_long_vocal_reference_cmd", { slug, characterId });
}

export function regenerateMusicPack(slug: string, userNote: string) {
  return callIpc<ProjectDetail>("regenerate_music_pack_cmd", { slug, userNote });
}

export function regenerateBgmBed(params: {
  slug: string;
  directionId: string;
  bedIndex: number;
  userNote: string;
}) {
  return callIpc<ProjectDetail>("regenerate_bgm_bed_cmd", params);
}

export type MusicVersion = GeneratedMusicTrack & { active: boolean; pinned: boolean; missing: boolean };

export function listMusicVersions(slug: string) {
  return callIpc<MusicVersion[]>("list_music_versions_cmd", { slug });
}

export function chooseMusicVersion(slug: string, fileName: string, pin: boolean) {
  return callIpc<null>("choose_music_version_cmd", { slug, fileName, pin });
}

/** 在已有短稿上追加声音方案，仅请求文字，不自动生曲。 */
export function arrangeStorySound(slug: string) {
  return callIpc<ProjectDetail>("arrange_story_sound_cmd", { slug });
}

/** 当前短稿的本地音频预演。后端复核来源、音乐版本和动作证据。 */
export function previewStorySound(slug: string) {
  return callIpc<{
    wavBase64: string;
    music: string | null;
    sounds: string[];
    notes: string[];
  }>("preview_story_sound_cmd", { slug });
}
