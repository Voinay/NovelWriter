/**
 * store.ui.ts —— 五工作区路由、中/英双语界面语言（`uiLang`）、主题与抽屉弹窗状态 Slice。
 *
 * `uiLang` 仅控制软件操作界面在「简体中文」与「English」之间切换，与每部书独立的出海创作语种完全正交。
 */

import { confirmLeaveUnsaved } from "./unsavedGuard";
import type { ProjectSlice } from "./store.projects";
import type { StateCreator } from "zustand";

import type { StudioLogEvent, StudioStage, ThemeMode, UILanguage } from "../types";

const THEME_STORAGE_KEY = "nw-studio-theme";
const UI_LANG_STORAGE_KEY = "nw-studio-ui-lang";
const BOOKSHELF_STORAGE_KEY = "nw-studio-show-bookshelf";
const READER_OUTLINE_STORAGE_KEY = "nw-studio-reader-outline";
const READER_AUDIT_STORAGE_KEY = "nw-studio-reader-audit";
const READER_SYNOPSIS_STORAGE_KEY = "nw-studio-reader-synopsis";

function readInitialTheme(): ThemeMode {
  if (typeof window === "undefined") return "light";
  return window.localStorage.getItem(THEME_STORAGE_KEY) === "dark" ? "dark" : "light";
}

function readInitialUiLang(): UILanguage {
  if (typeof window === "undefined") return "zh";
  return window.localStorage.getItem(UI_LANG_STORAGE_KEY) === "en" ? "en" : "zh";
}

function readInitialBool(key: string, fallback: boolean): boolean {
  if (typeof window === "undefined") return fallback;
  const raw = window.localStorage.getItem(key);
  if (raw === null) return fallback;
  return raw === "1";
}

function persistBool(key: string, value: boolean): void {
  if (typeof window !== "undefined") {
    window.localStorage.setItem(key, value ? "1" : "0");
  }
}

export type AssetsSubTab = "characters" | "scenes_props" | "voices" | "bgm";

export interface UISlice {
  activeStage: StudioStage;
  assetsTab: AssetsSubTab;
  theme: ThemeMode;
  uiLang: UILanguage;
  showBookshelf: boolean;
  showOutlineRail: boolean;
  showAuditRail: boolean;
  showSynopsisBanner: boolean;
  bibleDrawerOpen: boolean;
  bibleUpdatedHint: boolean;
  settingsModalOpen: boolean;
  skillsModalOpen: boolean;
  ipVaultModalOpen: boolean;
  vaultEntry: "actors" | "shows" | "edit" | "guest";
  invitation: import("../types").CastPlan | null;
  dismissPending: (slug: string, actorId: string) => void;
  setInvitation: (invitation: import("../types").CastPlan | null) => void;
  forkModalOpen: boolean;
  logDrawerOpen: boolean;
  runtimeLogs: StudioLogEvent[];
  unreadLogErrors: number;
  setActiveStage: (stage: StudioStage) => void;
  setAssetsTab: (tab: AssetsSubTab) => void;
  openVoiceStudio: () => void;
  toggleTheme: () => void;
  toggleUiLang: () => void;
  setUiLang: (lang: UILanguage) => void;
  toggleBookshelf: () => void;
  toggleOutlineRail: () => void;
  toggleAuditRail: () => void;
  setReaderRails: (outline: boolean, audit: boolean) => void;
  toggleSynopsisBanner: () => void;
  setBibleDrawerOpen: (open: boolean) => void;
  setBibleUpdatedHint: (dirty: boolean) => void;
  setSettingsModalOpen: (open: boolean) => void;
  setSkillsModalOpen: (open: boolean) => void;
  setIpVaultModalOpen: (open: boolean, entry?: "actors" | "shows" | "edit" | "guest") => void;
  setForkModalOpen: (open: boolean) => void;
  setLogDrawerOpen: (open: boolean) => void;
  appendRuntimeLog: (entry: StudioLogEvent) => void;
  setRuntimeLogs: (entries: StudioLogEvent[]) => void;
  clearRuntimeLogsState: () => void;
}

export const createUISlice: StateCreator<UISlice & ProjectSlice, [], [], UISlice> = (set) => ({
  activeStage: "setup",
  assetsTab: "characters",
  theme: readInitialTheme(),
  uiLang: readInitialUiLang(),
  showBookshelf: readInitialBool(BOOKSHELF_STORAGE_KEY, true),
  showOutlineRail: readInitialBool(READER_OUTLINE_STORAGE_KEY, true),
  showAuditRail: readInitialBool(READER_AUDIT_STORAGE_KEY, true),
  showSynopsisBanner: readInitialBool(READER_SYNOPSIS_STORAGE_KEY, true),
  bibleDrawerOpen: false,
  bibleUpdatedHint: false,
  settingsModalOpen: false,
  skillsModalOpen: false,
  ipVaultModalOpen: false,
  vaultEntry: "shows",
  invitation: null,
  setInvitation: (invitation) => set(s => {
    const d = s.activeDetail;
    if (!d?.draftSession || d.chapterIndex.length) return { invitation };
    const key = d.draftSession === "greenlight_session.json" ? "greenlightSession" : "premiseSession";
    const session = d[key];
    return session ? { invitation, activeDetail: { ...d, [key]: { ...session, draftCast: invitation } } } : { invitation };
  }),
  dismissPending: (slug, id) => set(s => {
    const d = s.activeDetail;
    if (!d?.pendingCast || d.overview.slug !== slug) return {};
    const actors = d.pendingCast.actors.filter(a => a.actorId !== id);
    return { activeDetail: { ...d, pendingCast: { ...d.pendingCast, actors } } };
  }),
  forkModalOpen: false,
  logDrawerOpen: false,
  runtimeLogs: [],
  unreadLogErrors: 0,

  setActiveStage: (activeStage) =>
    set((state) => {
      if (state.activeStage !== activeStage && !confirmLeaveUnsaved("切换工作台")) {
        return {};
      }
      return { activeStage };
    }),
  setAssetsTab: (assetsTab) => set({ assetsTab }),
  openVoiceStudio: () =>
    set((state) => {
      if (state.activeStage !== "assets" && !confirmLeaveUnsaved("打开音色工作台")) {
        return {};
      }
      return { activeStage: "assets", assetsTab: "voices" };
    }),

  toggleTheme: () =>
    set((state) => {
      const next: ThemeMode = state.theme === "light" ? "dark" : "light";
      window.localStorage.setItem(THEME_STORAGE_KEY, next);
      return { theme: next };
    }),

  toggleUiLang: () =>
    set((state) => {
      const next: UILanguage = state.uiLang === "zh" ? "en" : "zh";
      window.localStorage.setItem(UI_LANG_STORAGE_KEY, next);
      return { uiLang: next };
    }),

  setUiLang: (uiLang) => {
    window.localStorage.setItem(UI_LANG_STORAGE_KEY, uiLang);
    set({ uiLang });
  },

  toggleBookshelf: () =>
    set((state) => {
      const next = !state.showBookshelf;
      persistBool(BOOKSHELF_STORAGE_KEY, next);
      return { showBookshelf: next };
    }),

  toggleOutlineRail: () =>
    set((state) => {
      const next = !state.showOutlineRail;
      persistBool(READER_OUTLINE_STORAGE_KEY, next);
      return { showOutlineRail: next };
    }),

  toggleAuditRail: () =>
    set((state) => {
      const next = !state.showAuditRail;
      persistBool(READER_AUDIT_STORAGE_KEY, next);
      return { showAuditRail: next };
    }),

  setReaderRails: (outline, audit) => {
    persistBool(READER_OUTLINE_STORAGE_KEY, outline);
    persistBool(READER_AUDIT_STORAGE_KEY, audit);
    set({ showOutlineRail: outline, showAuditRail: audit });
  },

  toggleSynopsisBanner: () =>
    set((state) => {
      const next = !state.showSynopsisBanner;
      persistBool(READER_SYNOPSIS_STORAGE_KEY, next);
      return { showSynopsisBanner: next };
    }),

  setBibleDrawerOpen: (bibleDrawerOpen) => set({ bibleDrawerOpen }),
  setBibleUpdatedHint: (bibleUpdatedHint) => set({ bibleUpdatedHint }),
  setSettingsModalOpen: (settingsModalOpen) => set({ settingsModalOpen }),
  setSkillsModalOpen: (skillsModalOpen) => set({ skillsModalOpen }),
  setIpVaultModalOpen: (ipVaultModalOpen, vaultEntry = "shows") => set({ ipVaultModalOpen, vaultEntry }),
  setForkModalOpen: (forkModalOpen) => set({ forkModalOpen }),
  setLogDrawerOpen: (logDrawerOpen) =>
    set((state) => ({ logDrawerOpen, unreadLogErrors: logDrawerOpen ? 0 : state.unreadLogErrors })),
  appendRuntimeLog: (entry) =>
    set((state) => {
      const next = [...state.runtimeLogs, entry];
      const capped = next.length > 400 ? next.slice(next.length - 400) : next;
      const isAlert = entry.level === "error" || entry.level === "warn";
      return {
        runtimeLogs: capped,
        unreadLogErrors: !state.logDrawerOpen && isAlert ? state.unreadLogErrors + 1 : state.unreadLogErrors,
      };
    }),
  setRuntimeLogs: (runtimeLogs) => set({ runtimeLogs }),
  clearRuntimeLogsState: () => set({ runtimeLogs: [], unreadLogErrors: 0 }),
});
