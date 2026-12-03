/**
 * useReaderArrowKeys.ts —— 连载阅读台专属方向键操控 Hook。
 *
 * 当焦点不在输入框、文本域或弹窗/抽屉内时：
 * - `ArrowLeft` (`←`)：跳转上一章并滚回章首；
 * - `ArrowRight` (`→`)：跳转下一章并滚回章首；
 * - `ArrowUp` (`↑`) / `ArrowDown` (`↓`)：平滑上下滚动阅读正文。
 */

import { type RefObject, useEffect } from "react";

interface ReaderArrowKeysOptions {
  disabled: boolean;
  prevChapterNum: number | null;
  nextChapterNum: number | null;
  onJumpChapter: (chapterNum: number) => void;
  scrollContainerRef: RefObject<HTMLElement | null>;
}

export function useReaderArrowKeys({
  disabled,
  prevChapterNum,
  nextChapterNum,
  onJumpChapter,
  scrollContainerRef,
}: ReaderArrowKeysOptions): void {
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (disabled || ev.metaKey || ev.ctrlKey || ev.altKey) return;
      const target = ev.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }

      if (ev.key === "ArrowLeft" && prevChapterNum !== null) {
        ev.preventDefault();
        onJumpChapter(prevChapterNum);
      } else if (ev.key === "ArrowRight" && nextChapterNum !== null) {
        ev.preventDefault();
        onJumpChapter(nextChapterNum);
      } else if (ev.key === "ArrowUp") {
        ev.preventDefault();
        scrollContainerRef.current?.scrollBy({ top: -200, behavior: "smooth" });
      } else if (ev.key === "ArrowDown") {
        ev.preventDefault();
        scrollContainerRef.current?.scrollBy({ top: 200, behavior: "smooth" });
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [disabled, nextChapterNum, onJumpChapter, prevChapterNum, scrollContainerRef]);
}
