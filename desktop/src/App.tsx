/**
 * App.tsx —— 主窗口级组件装配与五大独立工作区路由入口。
 *
 * 根组件仅负责壳层布局、五大平级工作区切换与全局抽屉/弹窗装配。
 */

import React, { useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import { Header } from "./components/Header";
import { Sidebar } from "./components/Sidebar";
import { ToastLayer } from "./components/Toast";
import { FileJobNotice } from "./components/FileJobNotice";
import { AssetsStudioPanel } from "./components/assets/AssetsStudioPanel";
import { AudiobookStudioPanel } from "./components/audiobook/AudiobookStudioPanel";
import { ProductionBoardPanel } from "./components/board/ProductionBoardPanel";
import { ExportHubPanel } from "./components/export/ExportHubPanel";
import { ForkBranchModal } from "./components/modals/ForkBranchModal";
import { IpVaultModal } from "./components/modals/IpVaultModal";
import { RuntimeLogDrawer } from "./components/modals/RuntimeLogDrawer";
import { SettingsModal } from "./components/modals/SettingsModal";
import { SkillsModal } from "./components/modals/SkillsModal";
import { StoryBibleDrawer } from "./components/modals/StoryBibleDrawer";
import { ReaderPanel } from "./components/reader/ReaderPanel";
import { ScriptStudioPanel } from "./components/script/ScriptStudioPanel";
import { SetupPanel } from "./components/setup/SetupPanel";
import { CampaignWorkspacePanel } from "./components/campaign/CampaignWorkspacePanel";
import { FilmBoardOverview } from "./components/shortFilm/FilmBoardOverview";
import { FilmExportStage } from "./components/shortFilm/FilmExportStage";
import { FilmScriptStage } from "./components/shortFilm/FilmScriptStage";
import { FilmSetupStage } from "./components/shortFilm/FilmSetupStage";

import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useStudioEvents } from "./hooks/useStudioEvents";
import { confirmLeaveUnsavedAsync } from "./store/unsavedGuard";
import { useStudioStore } from "./store/useStudioStore";

export const App: React.FC = () => {
  useStudioEvents();
  useKeyboardShortcuts();

  const activeStage = useStudioStore((s) => s.activeStage);
  const activeSource = useStudioStore((s) => s.activeSource);
  const activeSlug = useStudioStore((s) => s.activeSlug);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const activeDetailSlug = activeDetail?.overview.slug ?? null;
  const filmSessionSlug = useStudioStore((s) => s.filmSessionSlug);
  const filmWorkspaceBriefRev = useStudioStore((s) => s.filmWorkspace?.briefSync?.latestBriefRev ?? null);
  const currentBriefRev = activeDetail?.workspace?.currentBriefRev ?? null;
  const showBookshelf = useStudioStore((s) => s.showBookshelf);
  const loadFilmSession = useStudioStore((s) => s.loadFilmSession);

  useEffect(() => {
    const briefStale = currentBriefRev != null && filmWorkspaceBriefRev != null && filmWorkspaceBriefRev !== currentBriefRev;
    if (activeSlug && activeDetailSlug === activeSlug && activeSource === "short_film" && (filmSessionSlug !== activeSlug || briefStale)) {
      void loadFilmSession(activeSlug, briefStale);
    }
  }, [activeSlug, activeDetailSlug, activeSource, filmSessionSlug, filmWorkspaceBriefRev, currentBriefRev, loadFilmSession]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const stop = await getCurrentWindow().onCloseRequested(async (event) => {
          const lang = useStudioStore.getState().uiLang;
          const ok = await confirmLeaveUnsavedAsync(lang === "en" ? "closing window" : "关闭窗口", lang);
          if (!ok) event.preventDefault();
        });
        if (disposed) stop();
        else unlisten = stop;
      } catch {
        // 非 Tauri 浏览器预览环境跳过窗口关闭钩子。
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const isCopyOnly = activeDetail?.workspace?.routing?.entryKind === "copy_only" || activeDetail?.workspace?.deliveryKind === "copy_only";

  return (
    <div className={`studio-shell ${showBookshelf ? "" : "studio-shell--sidebar-collapsed"}`}>
      {showBookshelf && <Sidebar />}

      <div className="flex flex-col min-w-0 min-h-0">
        <Header />

        <div className="flex-1 min-h-0 overflow-hidden">
          {activeStage === "setup" && (activeDetail && activeSource === "short_film"
            ? <FilmSetupStage key={activeDetail.overview.slug} slug={activeDetail.overview.slug} />
            : activeDetail && (activeSource === "campaign" || isCopyOnly)
              ? <CampaignWorkspacePanel key={activeDetail.overview.slug} />
              : <SetupPanel />)}
          {activeStage === "novel" && <ReaderPanel />}
          {activeStage === "script" && (activeDetail && activeSource === "short_film"
            ? <FilmScriptStage key={activeDetail.overview.slug} slug={activeDetail.overview.slug} />
            : <ScriptStudioPanel />)}
          {activeStage === "assets" && <AssetsStudioPanel />}
          {activeStage === "audiobook" && <AudiobookStudioPanel />}
          {activeStage === "board" && (activeDetail && activeSource === "short_film"
            ? <FilmBoardOverview key={activeDetail.overview.slug} slug={activeDetail.overview.slug} title={activeDetail.overview.seriesTitle} />
            : <ProductionBoardPanel />)}
          {activeStage === "export" && (activeDetail && activeSource === "short_film"
            ? <FilmExportStage key={activeDetail.overview.slug} slug={activeDetail.overview.slug} />
            : activeDetail && isCopyOnly
              ? <CampaignWorkspacePanel key={activeDetail.overview.slug} />
              : <ExportHubPanel />)}
        </div>

        <RuntimeLogDrawer />
      </div>

      <StoryBibleDrawer />
      <SettingsModal />
      <SkillsModal />
      <IpVaultModal />
      <ForkBranchModal />
      <ToastLayer />
      <FileJobNotice />
    </div>
  );
};

export default App;
