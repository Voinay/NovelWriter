/**
 * useKeyboardShortcuts.ts —— 全局快捷键统一编排（`⌘1~5` 切换五大工作区，`⌘B` 打开设定抽屉）。
 */

import { useEffect } from "react";

import { useStudioStore } from "../store/useStudioStore";

export function useKeyboardShortcuts(): void {
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const bibleDrawerOpen = useStudioStore((s) => s.bibleDrawerOpen);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const setSkillsModalOpen = useStudioStore((s) => s.setSkillsModalOpen);
  const setForkModalOpen = useStudioStore((s) => s.setForkModalOpen);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        setBibleDrawerOpen(false);
        setSettingsModalOpen(false);
        setSkillsModalOpen(false);
        setForkModalOpen(false);
        return;
      }

      if (ev.metaKey || ev.ctrlKey) {
        if (ev.key === "1") {
          ev.preventDefault();
          setActiveStage("setup");
        } else if (ev.key === "2") {
          ev.preventDefault();
          setActiveStage("novel");
        } else if (ev.key === "3") {
          ev.preventDefault();
          setActiveStage("script");
        } else if (ev.key === "4") {
          ev.preventDefault();
          setActiveStage("assets");
        } else if (ev.key === "5") {
          ev.preventDefault();
          setActiveStage("audiobook");
        } else if (ev.key === "6") {
          ev.preventDefault();
          setActiveStage("board");
        } else if (ev.key === "7") {
          ev.preventDefault();
          setActiveStage("export");
        } else if (ev.key.toLowerCase() === "b") {
          ev.preventDefault();
          setBibleDrawerOpen(!bibleDrawerOpen);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [bibleDrawerOpen, setActiveStage, setBibleDrawerOpen, setForkModalOpen, setSettingsModalOpen, setSkillsModalOpen]);
}
