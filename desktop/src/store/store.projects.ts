/**
 * store.projects.ts —— 项目书架、千章按需加载、自建音色库、专职场记与双轨导出状态 Slice。
 *
 * 严格执行 `detailTimestamp` 防陈旧写回保护；切换超长篇未缓存章节时自动按需懒加载完整正文。
 */

import { draftPlan } from "../services/castPlan";
import { confirmLeaveUnsaved } from "./unsavedGuard";
import type { StateCreator } from "zustand";

import {
  compileDramaPack, deleteProjectBySlug, exportAiCanvasBundle,
  exportGeneralPack, fetchChapterFull, fetchContentLanguages,
  fetchCustomVoices, fetchGenrePresets, fetchProjectDetail,
  fetchProjectList, fetchStudioSettings, fetchVoiceCatalogs,
  renameProjectTitle, runSyncArchivist,
} from "../services/studioService";

import type { GenerationSlice } from "./store.generation";
import type { ToastSlice } from "./store.toast";
import type { UISlice } from "./store.ui";
import type {
  AiCanvasExportOptions, ContentLanguageOption, CustomVoiceEntry,
  ExportBundleReceipt, GeneralExportOptions, GeneralExportReceipt,
  GenrePreset, MaskedSettingsView, ProjectDetail,
  ProjectOverview, ScriptCompileConfig, VoiceCatalogBundle,
} from "../types";

export interface ProjectSlice {
  projects: ProjectOverview[];
  genrePresets: GenrePreset[];
  contentLanguages: ContentLanguageOption[];
  activeSlug: string | null;
  activeDetail: ProjectDetail | null;
  activeChapterNum: number;
  detailTimestamp: number;
  settings: MaskedSettingsView | null;
  voiceCatalogs: VoiceCatalogBundle | null;
  customVoices: CustomVoiceEntry[];
  lastGeneralReceipt: GeneralExportReceipt | null;
  lastExportReceipt: ExportBundleReceipt | null;
  bootstrapStudio: () => Promise<void>;
  refreshProjects: () => Promise<boolean>;
  startNewProjectDraft: () => void;
  selectProject: (slug: string, autoPickStage?: boolean) => Promise<void>;
  renameProject: (slug: string, newTitle: string) => Promise<boolean>;
  deleteProject: (slug: string) => Promise<boolean>;
  applyUpdatedDetail: (detail: ProjectDetail, timestamp: number) => void;
  setActiveChapterNum: (chapterNum: number) => void;
  setSettingsState: (settings: MaskedSettingsView) => void;
  setCustomVoices: (voices: CustomVoiceEntry[]) => void;
  triggerSyncArchivist: (forceRescan?: boolean) => Promise<void>;
  triggerCompileDrama: (config?: ScriptCompileConfig) => Promise<void>;
  triggerGeneralExport: (opts: GeneralExportOptions) => Promise<GeneralExportReceipt | null>;
  triggerExportBundle: (opts?: AiCanvasExportOptions) => Promise<ExportBundleReceipt | null>;
}

type FullState = ProjectSlice & UISlice & ToastSlice & GenerationSlice;

export const createProjectSlice: StateCreator<FullState, [], [], ProjectSlice> = (set, get) => {
  // 每个 store 独立计数。A → B → A 时，同名项目也不能接收前一次的回包。
  let selection = 0;
  let shelf = 0;
  return {
    projects: [],
    genrePresets: [],
    contentLanguages: [],
    activeSlug: null,
    activeDetail: null,
    activeChapterNum: 1,
    detailTimestamp: 0,
    settings: null,
    voiceCatalogs: null,
    customVoices: [],
    lastGeneralReceipt: null,
    lastExportReceipt: null,

    bootstrapStudio: async () => {
      const list = ++shelf;
      const selected = selection;
      try {
        const [settingsRes, genresRes, langsRes, voicesRes, customVoicesRes, listRes] =
          await Promise.all([
            fetchStudioSettings(),
            fetchGenrePresets(),
            fetchContentLanguages(),
            fetchVoiceCatalogs(),
            fetchCustomVoices(),
            fetchProjectList().catch((err) => {
              if (list === shelf) get().pushToast("error", err instanceof Error ? err.message : String(err));
              return null;
            }),
          ]);
        set({
          settings: get().settings ?? settingsRes.data,
          genrePresets: genresRes.data,
          contentLanguages: langsRes.data,
          voiceCatalogs: voicesRes.data,
          customVoices: customVoicesRes.data,
          ...(listRes && list === shelf ? { projects: listRes.data } : {}),
        });
        if (listRes && list === shelf && selected === selection && listRes.data.length > 0 && !get().activeSlug) {
          await get().selectProject(listRes.data[0].slug, true);
        }
      } catch (err) {
        get().pushToast("error", err instanceof Error ? err.message : String(err));
      }
    },

    refreshProjects: async () => {
      const list = ++shelf;
      try {
        const res = await fetchProjectList();
        if (list !== shelf) return false;
        set({ projects: res.data });
        return true;
      } catch (err) {
        if (list === shelf) get().pushToast("error", err instanceof Error ? err.message : String(err));
        return false;
      }
    },

    startNewProjectDraft: () => {
      if (!confirmLeaveUnsaved("新建作品草稿")) return;
      ++selection;
      set({
        invitation: null,
        activeSlug: null,
        activeDetail: null,
        lastGeneralReceipt: null,
        lastExportReceipt: null,
        bibleUpdatedHint: false,
        activeStage: "setup",
      });
    },
    selectProject: async (slug, autoPickStage = false) => {
      const changed = get().activeSlug !== slug;
      if (changed && !confirmLeaveUnsaved("切换作品")) return;
      const selected = ++selection;
      set({
        activeSlug: slug,
        ...(changed ? { invitation: null, activeDetail: null, detailTimestamp: 0, lastGeneralReceipt: null, lastExportReceipt: null } : {}),
        bibleUpdatedHint: false,
      });
      const baseline = get().detailTimestamp;
      try {
        const { data, timestamp } = await fetchProjectDetail(slug);
        if (selected !== selection || get().activeSlug !== slug || get().detailTimestamp !== baseline) return;
        const firstChapter = data.chapterIndex[0]?.chapterNum ?? data.chapters[0]?.chapterNum ?? 1;
        set((state) => {
          const exists = state.projects.some((p) => p.slug === data.overview.slug);
          const nextProjects = exists
            ? state.projects.map((p) => (p.slug === data.overview.slug ? data.overview : p))
            : [data.overview, ...state.projects];
          return {
            projects: nextProjects,
            activeDetail: data,
            invitation: draftPlan(data),
            detailTimestamp: timestamp,
            activeChapterNum: firstChapter,
          };
        });
        if (autoPickStage) {
          if (data.storyBible?.music_first) return set({ activeStage: "assets", assetsTab: "bgm" });
          const ws = data.workspace;
          const isCampaignWork =
            (ws?.projectMode === "ip_story" || ws?.projectMode === "commercial_campaign") &&
            (ws?.currentBriefRev != null || ws?.deliveryKind === "copy_only" || ws?.shortFilmEnabled === true);
          set({ activeStage: data.chapterIndex.length > 0 || isCampaignWork ? "novel" : "setup" });
        }
      } catch (err) {
        if (selected !== selection) return;
        get().pushToast("error", err instanceof Error ? err.message : String(err));
      }
    },

    renameProject: async (slug, newTitle) => {
      const selected = selection;
      const baseline = get().detailTimestamp;
      const clean = newTitle.trim();
      if (!clean) {
        get().pushToast("info", "书名不能为空。");
        return false;
      }
      try {
        const { data, timestamp } = await renameProjectTitle(slug, clean);
        if (selected !== selection || baseline !== get().detailTimestamp) return true;
        set((state) => {
          const exists = state.projects.some((p) => p.slug === data.overview.slug);
          const nextProjects = exists
            ? state.projects.map((p) => (p.slug === data.overview.slug ? data.overview : p))
            : [data.overview, ...state.projects];
          const isCurrent = state.activeSlug === data.overview.slug;
          return {
            projects: nextProjects,
            ...(isCurrent ? { activeDetail: data, detailTimestamp: timestamp } : {}),
          };
        });
        get().pushToast("success", `书名已更新为《${clean}》！`);
        return true;
      } catch (err) {
        get().pushToast("error", err instanceof Error ? err.message : String(err));
        return false;
      }
    },

    deleteProject: async (slug) => {
      try {
        await deleteProjectBySlug(slug);
        const remaining = get().projects.filter((p) => p.slug !== slug);
        const wasActive = get().activeSlug === slug;
        if (wasActive) ++selection;
        set({
          projects: remaining,
          ...(wasActive ? { activeSlug: null, activeDetail: null, invitation: null, detailTimestamp: 0, lastGeneralReceipt: null, lastExportReceipt: null } : {}),
        });
        get().pushToast("success", `已永久删除作品（${slug}）`);
        if (wasActive && remaining.length > 0) void get().selectProject(remaining[0].slug, true);
        return true;
      } catch (err) {
        get().pushToast("error", err instanceof Error ? err.message : String(err));
        return false;
      }
    },

    applyUpdatedDetail: (detail, timestamp) => {
      set((state) => {
        if (timestamp < state.detailTimestamp && state.activeSlug === detail.overview.slug) {
          return state;
        }
        const hasCurrent = detail.chapterIndex.some((c) => c.chapterNum === state.activeChapterNum);
        const nextCh =
          state.activeSlug === detail.overview.slug && hasCurrent
            ? state.activeChapterNum
            : detail.chapterIndex[detail.chapterIndex.length - 1]?.chapterNum ?? 1;
        const exists = state.projects.some((p) => p.slug === detail.overview.slug);
        const nextProjects = exists
          ? state.projects.map((p) => (p.slug === detail.overview.slug ? detail.overview : p))
          : [detail.overview, ...state.projects];
        return {
          projects: nextProjects,
          activeSlug: detail.overview.slug,
          activeDetail: detail,
          invitation: draftPlan(detail),
          detailTimestamp: timestamp,
          activeChapterNum: nextCh,
        };
      });
    },

    setActiveChapterNum: (activeChapterNum) => {
      set({ activeChapterNum });
      const detail = get().activeDetail;
      const slug = get().activeSlug;
      if (!detail || !slug) return;
      if (!detail.chapters.some((c) => c.chapterNum === activeChapterNum)) {
        const selected = selection;
        const baseline = get().detailTimestamp;
        void fetchChapterFull(slug, activeChapterNum)
          .then(({ data }) => {
            set((state) => {
              if (selected !== selection || state.detailTimestamp !== baseline || !state.activeDetail || state.activeSlug !== slug) return state;
              if (state.activeDetail.chapters.some((c) => c.chapterNum === data.chapterNum)) {
                return state;
              }
              const nextChapters = [...state.activeDetail.chapters, data].sort(
                (a, b) => a.chapterNum - b.chapterNum,
              );
              return {
                activeDetail: { ...state.activeDetail, chapters: nextChapters },
              };
            });
          })
          .catch((err) => {
            if (selected !== selection || get().activeChapterNum !== activeChapterNum) return;
            get().pushToast("error", err instanceof Error ? err.message : String(err));
          });
      }
    },

    setSettingsState: (settings) => {
      const previous = get().settings;
      if (previous && previous.projectsDir !== settings.projectsDir) {
        ++shelf;
        get().startNewProjectDraft();
        set({ projects: [] });
      }
      set({ settings });
    },
    setCustomVoices: (customVoices) => set({ customVoices }),

    triggerSyncArchivist: async (forceRescan = false) => {
      const slug = get().activeSlug;
      if (!slug || get().busyLabel) return;
      set({ busyLabel: "🧭 专职场记 Agent 正在逐章清点角色、换装、独立道具与剧情简要..." });
      try {
        const { data, timestamp } = await runSyncArchivist(slug, forceRescan);
        get().applyUpdatedDetail(data, timestamp);
        get().pushToast("success", "专职场记已完成逐章角色、换装、独立道具与剧情简要入账！");
      } catch (err) { get().pushToast("error", err instanceof Error ? err.message : String(err)); }
      finally { set({ busyLabel: null, progressEvent: null }); }
    },

    triggerCompileDrama: async (config) => {
      const slug = get().activeSlug;
      if (!slug || get().busyLabel) return;
      set({ busyLabel: "正在按所选规格编译音画分镜、后期 BGM 卡点与多语种声线..." });
      try {
        const { data, timestamp } = await compileDramaPack(slug, config);
        get().applyUpdatedDetail(data, timestamp);
        set({ bibleUpdatedHint: false });
        get().pushToast("success", "分集音画同步分镜、后期 BGM 卡点建议单与声画设定已就绪！");
      } catch (err) { get().pushToast("error", err instanceof Error ? err.message : String(err)); }
      finally { set({ busyLabel: null, progressEvent: null }); }
    },

    triggerGeneralExport: async (opts) => {
      const [slug, selected] = [get().activeSlug, selection];
      if (!slug || get().busyLabel) return null;
      set({ busyLabel: "正在导出松耦合通用创作材料包..." });
      try {
        const { data } = await exportGeneralPack(slug, opts);
        if (selected !== selection || get().activeSlug !== slug) return null;
        set({ lastGeneralReceipt: data });
        void get().refreshProjects();
        get().pushToast("success", `已导出 ${data.exportedFilesCount} 份标准创作文件！`);
        return data;
      } catch (err) {
        if (selected === selection) get().pushToast("error", err instanceof Error ? err.message : String(err));
        return null;
      } finally { set({ busyLabel: null }); }
    },
    triggerExportBundle: async (opts) => {
      const [slug, selected] = [get().activeSlug, selection];
      if (!slug || get().busyLabel) return null;
      set({ busyLabel: opts?.nativeProject ? "正在创建 AI Canvas 独立工程…" : "正在打包 AI Canvas 归档…" });
      try {
        const { data } = await exportAiCanvasBundle(slug, opts);
        if (selected !== selection || get().activeSlug !== slug) return null;
        set({ lastExportReceipt: data });
        void get().refreshProjects();
        get().pushToast("success", data.nativeProjectPath ? "已创建独立工程，可定位 project.aicproj" : `已生成 ${data.slug}.aicanvas (${data.assetCount} 项资产)！`);
        return data;
      } catch (err) {
        if (selected === selection) get().pushToast("error", err instanceof Error ? err.message : String(err));
        return null;
      } finally { set({ busyLabel: null }); }
    },
  };
};
