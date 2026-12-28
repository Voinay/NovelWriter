/**
 * App.tsx —— 主窗口级组件装配与五大独立工作区路由入口。
 *
 * 根组件仅负责壳层布局、五大平级工作区切换与全局抽屉/弹窗装配。
 */

import React from "react";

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

import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useStudioEvents } from "./hooks/useStudioEvents";
import { useStudioStore } from "./store/useStudioStore";

export const App: React.FC = () => {
  useStudioEvents();
  useKeyboardShortcuts();

  const activeStage = useStudioStore((s) => s.activeStage);
  const showBookshelf = useStudioStore((s) => s.showBookshelf);

  return (
    <div className={`studio-shell ${showBookshelf ? "" : "studio-shell--sidebar-collapsed"}`}>
      {showBookshelf && <Sidebar />}

      <div className="flex flex-col min-w-0 min-h-0">
        <Header />

        <div className="flex-1 min-h-0 overflow-hidden">
          {activeStage === "setup" && <SetupPanel />}
          {activeStage === "novel" && <ReaderPanel />}
          {activeStage === "script" && <ScriptStudioPanel />}
          {activeStage === "assets" && <AssetsStudioPanel />}
          {activeStage === "audiobook" && <AudiobookStudioPanel />}
          {activeStage === "board" && <ProductionBoardPanel />}
          {activeStage === "export" && <ExportHubPanel />}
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
