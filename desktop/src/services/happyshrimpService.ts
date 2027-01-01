/**
 * happyshrimpService.ts —— HappyShrimp 官网账号登录、会员/积分查询、报价、生成、轮询与下载 IPC 封装。
 */

import { callIpc } from "./ipcService";

import type {
  HappyShrimpGeneration,
  HappyShrimpHistoryPage,
  HappyShrimpMusicInput,
  HappyShrimpQuote,
  HappyShrimpRegion,
  HappyShrimpStatusView,
} from "../types/happyshrimp";
import type { GeneratedMusicTrack } from "../types/music";

export function fetchHappyShrimpStatus(region?: HappyShrimpRegion, refresh = true) {
  return callIpc<HappyShrimpStatusView>("happyshrimp_status_cmd", {
    region: region ?? null,
    refresh,
  });
}

export function startHappyShrimpLogin(region: HappyShrimpRegion) {
  return callIpc<HappyShrimpStatusView>("happyshrimp_login_start_cmd", { region });
}

export function cancelHappyShrimpLogin(region: HappyShrimpRegion) {
  return callIpc<HappyShrimpStatusView>("happyshrimp_login_cancel_cmd", { region });
}

export function logoutHappyShrimp(region: HappyShrimpRegion, allDevices = false) {
  return callIpc<HappyShrimpStatusView>("happyshrimp_logout_cmd", {
    region,
    allDevices,
  });
}

export function quoteHappyShrimpMusic(input: HappyShrimpMusicInput) {
  return callIpc<HappyShrimpQuote>("happyshrimp_quote_cmd", { input });
}

export function generateHappyShrimpMusic(input: HappyShrimpMusicInput, maxCredits: number, profileId: string, versionId: string) {
  return callIpc<HappyShrimpGeneration>("happyshrimp_generate_cmd", {
    input,
    maxCredits, profileId, versionId,
  });
}

export function pollHappyShrimpTask(region: HappyShrimpRegion, generationId: string) {
  return callIpc<HappyShrimpGeneration>("happyshrimp_poll_task_cmd", {
    region,
    generationId,
  });
}

export function listHappyShrimpHistory(
  region: HappyShrimpRegion,
  limit = 10,
  cursor?: string | null,
) {
  return callIpc<HappyShrimpHistoryPage>("happyshrimp_history_cmd", {
    region,
    limit,
    cursor: cursor ?? null,
  });
}

export function downloadHappyShrimpSongToProject(params: {
  region: HappyShrimpRegion;
  slug: string;
  trackId: string;
  title: string;
  songId: string;
  format?: "MP3" | "WAV" | "LRC";
}) {
  return callIpc<GeneratedMusicTrack>("happyshrimp_download_to_project_cmd", {
    region: params.region,
    slug: params.slug,
    trackId: params.trackId,
    title: params.title,
    songId: params.songId,
    format: params.format ?? "MP3",
  });
}
