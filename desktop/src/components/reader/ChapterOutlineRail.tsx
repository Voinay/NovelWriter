/**
 * ChapterOutlineRail.tsx —— 连载台左侧常驻「20章固定分档紧凑目录栏」。
 *
 * 专为 100～1000+ 章长篇连载优化：
 * 1. 左侧仅展示单行「章号 + 标题」，一屏清爽容纳 20 章，同档点击绝不引发列表跳动；
 * 2. 支持 `◀ 上20章 / 下20章 ▶`、章号直跳输入框与一键唤起「📚 全书目录与简要弹窗」。
 */

import React, { useEffect, useState } from "react";

import { ChevronLeft, ChevronRight, FileCheck2, Library, PanelLeftClose } from "lucide-react";

import { useI18n } from "../../i18n";

import type { ChapterIndexItem } from "../../types";

const PAGE_SIZE = 20;

interface ChapterOutlineRailProps {
  items: ChapterIndexItem[];
  activeChapterNum: number;
  onSelectChapter: (chapterNum: number) => void;
  onOpenFullModal: () => void;
  onCollapse?: () => void;
}

export const ChapterOutlineRail: React.FC<ChapterOutlineRailProps> = ({
  items,
  activeChapterNum,
  onSelectChapter,
  onOpenFullModal,
  onCollapse,
}) => {
  const totalCount = items.length;
  const totalPages = Math.max(1, Math.ceil(totalCount / PAGE_SIZE));

  const activeIdx = Math.max(
    0,
    items.findIndex((c) => c.chapterNum === activeChapterNum),
  );
  const targetPage = Math.floor(activeIdx / PAGE_SIZE);

  const [page, setPage] = useState<number>(targetPage);
  const [jumpInput, setJumpInput] = useState<string>("");
  const { t } = useI18n();

  useEffect(() => {
    setPage(targetPage);
  }, [targetPage]);

  const safePage = Math.min(Math.max(0, page), totalPages - 1);
  const sliceStart = safePage * PAGE_SIZE;
  const visibleItems = items.slice(sliceStart, sliceStart + PAGE_SIZE);
  const firstNum = visibleItems[0]?.chapterNum ?? 1;
  const lastNum = visibleItems[visibleItems.length - 1]?.chapterNum ?? firstNum;

  const handleJumpSubmit = (ev: React.FormEvent) => {
    ev.preventDefault();
    const num = Number(jumpInput.trim());
    if (!Number.isFinite(num) || num < 1) return;
    const exact =
      items.find((c) => c.chapterNum === num) ??
      items[Math.min(items.length - 1, Math.max(0, num - 1))];
    if (exact) {
      onSelectChapter(exact.chapterNum);
      setJumpInput("");
    }
  };

  return (
    <aside className="w-64 shrink-0 border-r border-[var(--studio-border)] bg-[var(--studio-surface)] flex flex-col min-h-0">
      <div className="p-3 border-b border-[var(--studio-border)] space-y-2">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-[var(--studio-text-secondary)]">
            {t("章节目录", "Chapter Outline")}
          </span>
          {onCollapse && (
            <button
              type="button"
              onClick={onCollapse}
              className="ui-btn ui-btn--ghost p-1"
              title={t("收起目录栏以增大阅读区域", "Collapse outline rail")}
              aria-label={t("收起目录栏", "Collapse outline rail")}
            >
              <PanelLeftClose className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        <button
          type="button"
          onClick={onOpenFullModal}
          className="ui-btn ui-btn--primary w-full justify-between text-xs py-1.5"
        >
          <span className="inline-flex items-center gap-1.5">
            <Library className="w-3.5 h-3.5" />
            <span>{t("全部目录与简要", "Full Directory")}</span>
          </span>
          <span className="opacity-90">{t(`共 ${totalCount} 章`, `${totalCount} Ch`)}</span>
        </button>

        <div className="flex items-center justify-between gap-1 text-xs">
          <button
            type="button"
            disabled={safePage <= 0}
            onClick={() => setPage((p) => Math.max(0, p - 1))}
            className="ui-btn py-1 px-2 text-xs"
            title={t("上一档（前20章）", "Previous 20 chapters")}
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>
          <span className="font-semibold text-[var(--studio-text-secondary)]">
            {t(`第 ${firstNum}–${lastNum} 章`, `Ch. ${firstNum}–${lastNum}`)}
          </span>
          <button
            type="button"
            disabled={safePage >= totalPages - 1}
            onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
            className="ui-btn py-1 px-2 text-xs"
            title={t("下一档（后20章）", "Next 20 chapters")}
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>

        <form onSubmit={handleJumpSubmit} className="flex items-center gap-1.5">
          <input
            type="number"
            min={1}
            value={jumpInput}
            onChange={(e) => setJumpInput(e.target.value)}
            placeholder={t(
              `输章号直达 (1-${items[items.length - 1]?.chapterNum ?? 1})`,
              `Jump to Ch (1-${items[items.length - 1]?.chapterNum ?? 1})`,
            )}
            className="ui-input py-1 px-2 text-xs flex-1"
          />
          <button type="submit" className="ui-btn py-1 px-2.5 text-xs shrink-0">
            {t("跳转", "Go")}
          </button>
        </form>
      </div>

      <div className="flex-1 ui-scroll p-2 space-y-0.5">
        {visibleItems.map((ch) => {
          const isCurrent = ch.chapterNum === activeChapterNum;
          return (
            <button
              key={ch.chapterNum}
              type="button"
              onClick={() => onSelectChapter(ch.chapterNum)}
              title={`第${ch.chapterNum}章《${ch.title}》\n简要：${ch.synopsis}`}
              className={`w-full flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-md text-xs border-0 cursor-pointer text-left ${
                isCurrent
                  ? "bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] font-semibold"
                  : "bg-transparent text-[var(--studio-text-secondary)] hover:bg-[var(--studio-elevated)]"
              }`}
            >
              <span className="truncate">
                <span className="font-mono mr-1.5 opacity-80">
                  {String(ch.chapterNum).padStart(3, "0")}
                </span>
                {ch.title}
              </span>
              {ch.allClean && (
                <FileCheck2 className="w-3.5 h-3.5 text-[var(--studio-success)] shrink-0" />
              )}
            </button>
          );
        })}
      </div>
    </aside>
  );
};
