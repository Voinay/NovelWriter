/**
 * useKeyboardShortcuts.ts —— 全局快捷键统一编排（`⌘1~7` 仅响应当前可见工作台，`⌘B` 打开设定抽屉）。
 */

import { useEffect } from "react";

import { isStageVisible } from "../store/stageRegistry";
import { useStudioStore } from "../store/useStudioStore";
import type { StudioStage } from "../types";

const DIGIT_TO_STAGE: Record<string, StudioStage> = {
  "1": "setup",
  "2": "novel",
  "3": "script",
  "4": "assets",
  "5": "audiobook",
  "6": "board",
  "7": "export",
};

export function useKeyboardShortcuts(): void {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const activeSource = useStudioStore((s) => s.activeSource);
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
        const target = DIGIT_TO_STAGE[ev.key];
        if (target) {
          ev.preventDefault();
          if (isStageVisible(activeDetail, activeSource, target)) {
            setActiveStage(target);
          }
        } else if (ev.key.toLowerCase() === "b") {
          ev.preventDefault();
          setBibleDrawerOpen(!bibleDrawerOpen);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeDetail, activeSource, bibleDrawerOpen, setActiveStage, setBibleDrawerOpen, setForkModalOpen, setSettingsModalOpen, setSkillsModalOpen]);
}
