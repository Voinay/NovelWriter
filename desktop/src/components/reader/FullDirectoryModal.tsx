/**
 * FullDirectoryModal.tsx —— 千章级「全书目录与剧情简要 Popup 大弹窗」。
 *
 * 特性：
 * 1. 按百章分卷切分（`1-100章`、`101-200章` … `901-1000章`），千章毫秒级流畅浏览；
 * 2. 支持同时检索「章号 / 章节标题 / 剧情简要关键词」（例如搜“罗盘”定位对应章节）；
 * 3. 支持「带剧情简要卡片视图」与「纯标题紧凑网格视图」一键切换。
 */

import React, { useMemo, useState } from "react";

import { AlignLeft, Grid, Library, Search, X } from "lucide-react";

import { useI18n } from "../../i18n";

import type { ChapterIndexItem } from "../../types";

const HUNDRED_BUCKET = 100;

interface FullDirectoryModalProps {
  open: boolean;
  seriesTitle: string;
  items: ChapterIndexItem[];
  activeChapterNum: number;
  onSelectChapter: (chapterNum: number) => void;
  onClose: () => void;
}

export const FullDirectoryModal: React.FC<FullDirectoryModalProps> = ({
  open,
  seriesTitle,
  items,
  activeChapterNum,
  onSelectChapter,
  onClose,
}) => {
  const activeIdx = Math.max(
    0,
    items.findIndex((c) => c.chapterNum === activeChapterNum),
  );
  const [bucketIdx, setBucketIdx] = useState<number>(Math.floor(activeIdx / HUNDRED_BUCKET));
  const [query, setQuery] = useState<string>("");
  const [showSynopsis, setShowSynopsis] = useState<boolean>(true);
  const { t } = useI18n();

  const totalBuckets = Math.max(1, Math.ceil(items.length / HUNDRED_BUCKET));
  const safeBucket = Math.min(Math.max(0, bucketIdx), totalBuckets - 1);

  const filteredItems = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (q) {
      return items.filter(
        (c) =>
          String(c.chapterNum).includes(q) ||
          c.title.toLowerCase().includes(q) ||
          c.synopsis.toLowerCase().includes(q) ||
          c.hookNote.toLowerCase().includes(q),
      );
    }
    const start = safeBucket * HUNDRED_BUCKET;
    return items.slice(start, start + HUNDRED_BUCKET);
  }, [items, query, safeBucket]);

  if (!open) return null;

  return (
    <div className="ui-backdrop" onClick={onClose}>
      <div
        className="ui-card w-full max-w-4xl max-h-[85vh] flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-3.5 border-b border-[var(--studio-border)] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Library className="w-4 h-4 text-[var(--studio-accent)]" />
            <h2 className="serif-heading text-base font-bold m-0">
              {t(
                `《${seriesTitle}》全书目录与剧情简要（共 ${items.length} 章）`,
                `${seriesTitle} · Full Directory & Synopses (${items.length} Chapters)`,
              )}
            </h2>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setShowSynopsis((v) => !v)}
              className="ui-btn py-1 px-2.5 text-xs"
            >
              {showSynopsis ? <Grid className="w-3.5 h-3.5" /> : <AlignLeft className="w-3.5 h-3.5" />}
              <span>
                {showSynopsis
                  ? t("切换紧凑纯标题网格", "Compact Grid")
                  : t("显示每章剧情简要", "Show Synopses")}
              </span>
            </button>
            <button type="button" onClick={onClose} className="ui-btn ui-btn--ghost p-1.5">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="px-5 py-3 border-b border-[var(--studio-border)] bg-[var(--studio-elevated)] space-y-2.5">
          <div className="relative flex items-center">
            <Search className="w-3.5 h-3.5 text-[var(--studio-text-muted)] absolute left-3 pointer-events-none" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜章节号（如 500）、标题或剧情简要关键词（如：唢呐、罗盘、楠木棺）..."
              className="ui-input pl-8 text-xs"
            />
          </div>

          {!query.trim() && totalBuckets > 1 && (
            <div className="flex flex-wrap items-center gap-1.5">
              {Array.from({ length: totalBuckets }, (_, idx) => {
                const startNum = items[idx * HUNDRED_BUCKET]?.chapterNum ?? idx * HUNDRED_BUCKET + 1;
                const endItem =
                  items[Math.min(items.length - 1, (idx + 1) * HUNDRED_BUCKET - 1)];
                const endNum = endItem?.chapterNum ?? (idx + 1) * HUNDRED_BUCKET;
                const active = idx === safeBucket;
                return (
                  <button
                    key={idx}
                    type="button"
                    onClick={() => setBucketIdx(idx)}
                    className={`ui-btn py-1 px-2.5 text-xs ${
                      active ? "ui-btn--primary" : ""
                    }`}
                  >
                    第 {startNum}–{endNum} 章
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex-1 ui-scroll p-5">
          {filteredItems.length === 0 ? (
            <div className="py-12 text-center text-xs text-[var(--studio-text-muted)]">
              未找到匹配的章节或剧情关键词。
            </div>
          ) : showSynopsis ? (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {filteredItems.map((ch) => {
                const selected = ch.chapterNum === activeChapterNum;
                return (
                  <button
                    key={ch.chapterNum}
                    type="button"
                    onClick={() => {
                      onSelectChapter(ch.chapterNum);
                      onClose();
                    }}
                    className={`ui-card ui-card--interactive p-3.5 text-left space-y-1.5 ${
                      selected ? "ui-card--selected" : ""
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="serif-heading font-bold text-sm">
                        第 {ch.chapterNum} 章 · 《{ch.title}》
                      </span>
                      <span className="ui-badge shrink-0">{ch.charCount} 字</span>
                    </div>
                    <p className="m-0 text-xs text-[var(--studio-text-secondary)] leading-relaxed line-clamp-3">
                      {ch.synopsis || "暂无简要"}
                    </p>
                    {ch.hookNote && (
                      <div className="text-[11px] text-[var(--studio-accent)] truncate">
                        ⚡ 钩子：{ch.hookNote}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2">
              {filteredItems.map((ch) => {
                const selected = ch.chapterNum === activeChapterNum;
                return (
                  <button
                    key={ch.chapterNum}
                    type="button"
                    onClick={() => {
                      onSelectChapter(ch.chapterNum);
                      onClose();
                    }}
                    className={`ui-card ui-card--interactive px-3 py-2 text-left text-xs truncate ${
                      selected ? "ui-card--selected font-semibold" : ""
                    }`}
                  >
                    {String(ch.chapterNum).padStart(3, "0")} · {ch.title}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
