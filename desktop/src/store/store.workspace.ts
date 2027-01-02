/**
 * store.workspace.ts —— 统一制作来源、跨台短片会话、交付偏好与异步导航守卫 Slice。
 *
 * 关键不变量：
 * 1. `activeSource` 与 `projectMode` 解耦，显式请求非法来源直接拒绝且不清空守卫；
 * 2. 短片会话按 `(rootKey, slug)` 隔离，严格校对请求序号、项目身份与单调递增 `timestamp`；
 * 3. 切台/切来源/切编辑态统一经 `requestNavigate`，候选编辑 ID 随状态同步管理避免空编辑页。
 */

import type { StateCreator } from "zustand";
import { filmProduction as prodApi, type DeliveryFormat, type DeliveryReceipt } from "../services/filmProductionService";
import { shortFilm as filmApi } from "../services/shortFilmService";
import type { StudioStage } from "../types";
import type { FilmProductionState } from "../types/filmProduction";
import type { ShortFilmWorkspaceState } from "../types/shortFilm";
import { isStageVisible, resolveAvailableSources, resolveVisibleStages, type ProductionSource } from "./stageRegistry";
import type { ProjectSlice } from "./store.projects";
import type { AssetsSubTab, UISlice } from "./store.ui";
import { clearAllUnsavedGuards, confirmLeaveUnsavedAsync } from "./unsavedGuard";

export type FilmSetupView = "read" | "brief" | "original" | "edit";
export type FilmScriptView = "script" | "import" | "storyboard";

export interface FilmDeliveryPrefs {
  format: DeliveryFormat;
  aspect: string;
  dialect: string;
  resolution: string;
  visualStyle: string;
  localSound: boolean;
  assets: boolean;
  voices: boolean;
  music: boolean;
}

export interface CampaignFilmContext {
  briefRev?: number;
  initialText?: string;
  returnStage: StudioStage;
}

export interface NavigatePatch {
  stage?: StudioStage;
  source?: ProductionSource;
  assetsTab?: AssetsSubTab;
  filmSetupView?: FilmSetupView;
  filmEditCandidateId?: string | null;
  filmScriptView?: FilmScriptView;
  campaignFilmContext?: CampaignFilmContext | null;
}

export interface WorkspaceSlice {
  activeSource: ProductionSource;
  filmSetupView: FilmSetupView;
  filmEditCandidateId: string | null;
  filmScriptView: FilmScriptView;
  campaignFilmContext: CampaignFilmContext | null;
  filmDeliveryPrefsBySlug: Record<string, FilmDeliveryPrefs>;
  filmSessionRootKey: string;
  filmSessionSlug: string | null;
  filmWorkspace: ShortFilmWorkspaceState | null;
  filmProduction: FilmProductionState | null;
  filmReceipt: DeliveryReceipt | null;
  filmBusy: string;
  filmError: string;
  filmSessionStamp: number;
  requestNavigate: (patch: NavigatePatch, label: string) => Promise<boolean>;
  setActiveSource: (source: ProductionSource) => Promise<boolean>;
  enterCampaignShortFilm: (ctx: Omit<CampaignFilmContext, "returnStage">) => Promise<boolean>;
  returnToCampaign: () => Promise<boolean>;
  updateFilmDeliveryPrefs: (slug: string, patch: Partial<FilmDeliveryPrefs>) => void;
  resetWorkspaceForProject: (source: ProductionSource, stage: StudioStage, assetsTab?: AssetsSubTab, clearPrefs?: boolean) => void;
  loadFilmSession: (slug: string, force?: boolean) => Promise<void>;
  runFilmWorkspaceJob: (slug: string, job: () => ReturnType<typeof filmApi.read>, label: string) => Promise<boolean>;
  runFilmProductionJob: (
    slug: string,
    job: () => Promise<{ data: FilmProductionState | DeliveryReceipt; timestamp: number }>,
    label: string,
    nextStage?: { stage?: StudioStage; filmScriptView?: FilmScriptView },
  ) => Promise<boolean>;
  clearFilmSession: () => void;
}

export const DEFAULT_FILM_DELIVERY_PREFS: FilmDeliveryPrefs = {
  format: "canvas",
  aspect: "16:9",
  dialect: "minimax_h3",
  resolution: "",
  visualStyle: "",
  localSound: false,
  assets: true,
  voices: false,
  music: true,
};

let wsSeq = 0;
let prodSeq = 0;
let sessionGen = 0;

export const createWorkspaceSlice: StateCreator<WorkspaceSlice & UISlice & ProjectSlice, [], [], WorkspaceSlice> = (set, get) => ({
  activeSource: "chapters",
  filmSetupView: "read",
  filmEditCandidateId: null,
  filmScriptView: "script",
  campaignFilmContext: null,
  filmDeliveryPrefsBySlug: {},
  filmSessionRootKey: "",
  filmSessionSlug: null,
  filmWorkspace: null,
  filmProduction: null,
  filmReceipt: null,
  filmBusy: "",
  filmError: "",
  filmSessionStamp: 0,

  requestNavigate: async (patch, label) => {
    const state = get();
    const detail = state.activeDetail;
    const available = resolveAvailableSources(detail);
    if (patch.source && !available.includes(patch.source)) return false;
    const nextSource = patch.source ?? state.activeSource;
    const visible = resolveVisibleStages(detail, nextSource);
    let nextStage = patch.stage ?? state.activeStage;
    if (!visible.includes(nextStage)) {
      if (patch.stage && !patch.source) return false;
      nextStage = visible[0] ?? "setup";
    }
    const nextSetupView = patch.filmSetupView ?? (patch.stage && patch.stage !== "setup" && state.filmSetupView === "edit" ? "read" : state.filmSetupView);
    const nextEditId = patch.filmEditCandidateId !== undefined
      ? patch.filmEditCandidateId
      : (nextSetupView === "edit" ? state.filmEditCandidateId : null);
    const unchanged = nextStage === state.activeStage && nextSource === state.activeSource
      && (patch.assetsTab === undefined || patch.assetsTab === state.assetsTab)
      && nextSetupView === state.filmSetupView && nextEditId === state.filmEditCandidateId
      && (patch.filmScriptView === undefined || patch.filmScriptView === state.filmScriptView)
      && patch.campaignFilmContext === undefined;
    if (unchanged) return true;

    const ok = await confirmLeaveUnsavedAsync(label, state.uiLang);
    if (!ok) return false;
    clearAllUnsavedGuards();
    if (nextSource !== state.activeSource) ++sessionGen;
    const leavingFilm = state.activeSource === "short_film" && nextSource !== "short_film";
    set((cur) => ({
      activeSource: nextSource,
      activeStage: nextStage,
      filmSetupView: nextSetupView,
      filmEditCandidateId: nextEditId,
      ...(leavingFilm ? { filmSessionSlug: null, filmError: "" } : {}),
      ...(patch.assetsTab !== undefined ? { assetsTab: patch.assetsTab } : {}),
      ...(patch.filmScriptView !== undefined ? { filmScriptView: patch.filmScriptView } : {}),
      ...(patch.campaignFilmContext !== undefined ? { campaignFilmContext: patch.campaignFilmContext } : {}),
      ...(nextSource !== cur.activeSource && nextSource !== "short_film" ? { campaignFilmContext: null } : {}),
    }));
    return true;
  },

  setActiveSource: (source) => get().requestNavigate({ source }, get().uiLang === "en" ? "switching production source" : "切换制作来源"),

  enterCampaignShortFilm: async (ctx) => {
    const state = get();
    const ok = await get().requestNavigate(
      { source: "short_film", stage: "setup", filmSetupView: "read", filmEditCandidateId: null, campaignFilmContext: { ...ctx, returnStage: state.activeStage } },
      state.uiLang === "en" ? "opening short-film draft" : "进入短片工作稿",
    );
    if (!ok) return false;
    const now = get();
    const targetRev = ctx.briefRev ?? now.activeDetail?.workspace?.currentBriefRev ?? null;
    const cachedRev = now.filmWorkspace?.briefSync?.latestBriefRev ?? null;
    if (targetRev != null && cachedRev != null && cachedRev !== targetRev) {
      now.clearFilmSession();
    }
    return true;
  },

  returnToCampaign: () => {
    const state = get();
    const backStage = state.campaignFilmContext?.returnStage ?? "setup";
    return get().requestNavigate(
      { source: "campaign", stage: isStageVisible(state.activeDetail, "campaign", backStage) ? backStage : "setup", campaignFilmContext: null },
      state.uiLang === "en" ? "returning to campaign" : "返回活动策划",
    );
  },

  updateFilmDeliveryPrefs: (slug, patch) => set((state) => ({
    filmDeliveryPrefsBySlug: {
      ...state.filmDeliveryPrefsBySlug,
      [slug]: { ...(state.filmDeliveryPrefsBySlug[slug] ?? DEFAULT_FILM_DELIVERY_PREFS), ...patch },
    },
  })),

  resetWorkspaceForProject: (source, stage, assetsTab, clearPrefs = false) => {
    ++wsSeq; ++prodSeq; ++sessionGen;
    set((state) => ({
      activeSource: source, activeStage: stage, ...(assetsTab ? { assetsTab } : {}),
      filmSetupView: "read", filmEditCandidateId: null, filmScriptView: "script", campaignFilmContext: null,
      ...(clearPrefs ? { filmDeliveryPrefsBySlug: {} } : {}),
      filmSessionRootKey: state.settings?.projectsDir ?? "",
      filmSessionSlug: null, filmWorkspace: null, filmProduction: null, filmReceipt: null, filmBusy: "", filmError: "", filmSessionStamp: 0,
    }));
  },

  clearFilmSession: () => {
    ++wsSeq; ++prodSeq; ++sessionGen;
    set({ filmSessionSlug: null, filmWorkspace: null, filmProduction: null, filmReceipt: null, filmBusy: "", filmError: "", filmSessionStamp: 0 });
  },

  loadFilmSession: async (slug, force = false) => {
    const cur = get();
    const rootKey = cur.settings?.projectsDir ?? "";
    const briefRev = cur.activeDetail?.workspace?.currentBriefRev ?? null;
    const briefChanged =
      cur.filmWorkspace?.briefSync?.latestBriefRev != null &&
      briefRev != null &&
      cur.filmWorkspace.briefSync.latestBriefRev !== briefRev;
    if (!force && !briefChanged && cur.filmSessionRootKey === rootKey && cur.filmSessionSlug === slug && cur.filmWorkspace && cur.filmProduction) {
      return;
    }
    const ticket = ++wsSeq;
    const pTicket = ++prodSeq;
    set({
      filmSessionRootKey: rootKey,
      filmSessionSlug: slug,
      filmBusy: cur.uiLang === "en" ? "Loading short-film workspace…" : "读取短片工作区…",
      filmError: "",
    });
    try {
      const [wsRes, prodRes] = await Promise.all([filmApi.read(slug), prodApi.read(slug)]);
      const now = get();
      if (ticket !== wsSeq || pTicket !== prodSeq || now.activeSlug !== slug || (now.settings?.projectsDir ?? "") !== rootKey) return;
      if (wsRes.data.slug !== slug || prodRes.data.slug !== slug) return;
      const nextStamp = Math.max(wsRes.timestamp, prodRes.timestamp);
      if (now.filmSessionSlug === slug && nextStamp < now.filmSessionStamp) {
        set({ filmBusy: "" });
        return;
      }
      set({
        filmSessionRootKey: rootKey,
        filmSessionSlug: slug,
        filmWorkspace: wsRes.data,
        filmProduction: prodRes.data,
        filmSessionStamp: nextStamp,
        filmBusy: "",
        filmError: "",
      });
    } catch (err) {
      if (ticket !== wsSeq || get().activeSlug !== slug) return;
      set({ filmBusy: "", filmError: err instanceof Error ? err.message : String(err) });
    }
  },

  runFilmWorkspaceJob: async (slug, job, label) => {
    const rootKey = get().settings?.projectsDir ?? "";
    const startSource = get().activeSource;
    const startGen = sessionGen;
    const ticket = ++wsSeq;
    set({ filmBusy: label, filmError: "" });
    try {
      const { data, timestamp } = await job();
      const mid = get();
      if (ticket !== wsSeq || sessionGen !== startGen || mid.activeSlug !== slug || mid.activeSource !== startSource || (mid.settings?.projectsDir ?? "") !== rootKey) {
        if (ticket === wsSeq) set({ filmBusy: "" });
        return false;
      }
      if (data.slug !== slug || timestamp < mid.filmSessionStamp) {
        throw new Error(mid.uiLang === "en" ? "Project or revision changed; please reload." : "作品或版本已变化，请重新读取。");
      }
      set({ filmSessionRootKey: rootKey, filmSessionSlug: slug, filmWorkspace: data, filmSessionStamp: timestamp });
      const pTicket = ++prodSeq;
      try {
        const prodRes = await prodApi.read(slug);
        const after = get();
        if (ticket !== wsSeq || pTicket !== prodSeq || sessionGen !== startGen || after.activeSlug !== slug || after.activeSource !== startSource || (after.settings?.projectsDir ?? "") !== rootKey) {
          if (ticket === wsSeq) set({ filmBusy: "" });
          return false;
        }
        set({
          filmProduction: prodRes.data,
          filmSessionStamp: Math.max(after.filmSessionStamp, prodRes.timestamp),
          filmBusy: "",
        });
      } catch (refreshErr) {
        if (ticket !== wsSeq || get().activeSlug !== slug) return false;
        const msg = refreshErr instanceof Error ? refreshErr.message : String(refreshErr);
        set({
          filmBusy: "",
          filmError: get().uiLang === "en"
            ? `Saved, but refreshing production view failed: ${msg}`
            : `保存已落盘，但刷新制作状态失败（请点刷新核对，勿重复提交）：${msg}`,
        });
      }
      return true;
    } catch (err) {
      const cur = get();
      if (ticket === wsSeq) {
        const same = sessionGen === startGen && cur.activeSlug === slug && cur.activeSource === startSource && (cur.settings?.projectsDir ?? "") === rootKey;
        set(same ? { filmBusy: "", filmError: err instanceof Error ? err.message : String(err) } : { filmBusy: "" });
      }
      return false;
    }
  },

  runFilmProductionJob: async (slug, job, label, nextStage) => {
    const rootKey = get().settings?.projectsDir ?? "";
    const startSource = get().activeSource;
    const startGen = sessionGen;
    const ticket = ++prodSeq;
    set({ filmBusy: label, filmError: "" });
    try {
      const { data, timestamp } = await job();
      const now = get();
      if (ticket !== prodSeq || sessionGen !== startGen || now.activeSlug !== slug || now.activeSource !== startSource || (now.settings?.projectsDir ?? "") !== rootKey) {
        if (ticket === prodSeq) set({ filmBusy: "" });
        return false;
      }
      if (data.slug !== slug || timestamp < now.filmSessionStamp) {
        throw new Error(now.uiLang === "en" ? "Stale response discarded; please reload." : "作品已切换或结果已过期，请刷新。");
      }
      if ("outputDir" in data) {
        set({ filmReceipt: data, filmSessionStamp: timestamp, filmBusy: "" });
      } else {
        const targetStage = nextStage?.stage && isStageVisible(now.activeDetail, now.activeSource, nextStage.stage)
          ? nextStage.stage
          : undefined;
        set({
          filmSessionRootKey: rootKey,
          filmSessionSlug: slug,
          filmProduction: data,
          filmReceipt: null,
          filmSessionStamp: timestamp,
          filmBusy: "",
          ...(nextStage && !data.lastBranchRev
            ? {
                ...(targetStage ? { activeStage: targetStage } : {}),
                ...(nextStage.filmScriptView ? { filmScriptView: nextStage.filmScriptView } : {}),
              }
            : {}),
        });
      }
      return true;
    } catch (err) {
      const cur = get();
      if (ticket === prodSeq) {
        const same = sessionGen === startGen && cur.activeSlug === slug && cur.activeSource === startSource && (cur.settings?.projectsDir ?? "") === rootKey;
        set(same ? { filmBusy: "", filmError: err instanceof Error ? err.message : String(err) } : { filmBusy: "" });
      }
      return false;
    }
  },
});
