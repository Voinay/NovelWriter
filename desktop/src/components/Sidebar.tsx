/**
 * Sidebar.tsx —— 左侧作品书架、出海语种徽章、导向标签与全局设定/平行分支快捷入口（支持中/英双语界面）。
 */

import React, { useState } from "react";

import {
  Check,
  Compass,
  FolderKanban,
  GitBranch,
  PanelLeftClose,
  Pencil,
  Plus,
  RefreshCw,
  ShieldCheck,
  X,
} from "lucide-react";

import { isWordCountedLang, useI18n } from "../i18n";
import { useStudioStore } from "../store/useStudioStore";

import type { ProjectOverview } from "../types";

interface ShelfCardProps {
  item: ProjectOverview;
  selected: boolean;
  onSelect: (slug: string) => void;
  onRename: (slug: string, newTitle: string) => Promise<boolean>;
  t: (zh: string, en: string) => string;
  langBadge: string;
}

const ShelfCard = React.memo(({ item, selected, onSelect, onRename, t, langBadge }: ShelfCardProps) => {
  const wordMode = isWordCountedLang(item.contentLanguage);
  const [renaming, setRenaming] = useState(false);
  const [draftTitle, setDraftTitle] = useState(item.seriesTitle);
  const [saving, setSaving] = useState(false);

  const startRename = (ev: React.MouseEvent) => {
    ev.stopPropagation();
    setDraftTitle(item.seriesTitle);
    setRenaming(true);
  };

  const cancelRename = (ev?: React.MouseEvent) => {
    ev?.stopPropagation();
    setRenaming(false);
    setDraftTitle(item.seriesTitle);
  };

  const commitRename = async () => {
    if (saving) return;
    const clean = draftTitle.trim();
    if (!clean || clean === item.seriesTitle) {
      setRenaming(false);
      return;
    }
    setSaving(true);
    const ok = await onRename(item.slug, clean);
    setSaving(false);
    if (ok) setRenaming(false);
  };

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={() => {
        if (!renaming) onSelect(item.slug);
      }}
      onKeyDown={(ev) => {
        if (!renaming && (ev.key === "Enter" || ev.key === " ")) {
          ev.preventDefault();
          onSelect(item.slug);
        }
      }}
      className={`group w-full text-left p-2.5 ui-card ui-card--interactive cursor-pointer ${
        selected ? "ui-card--selected" : ""
      }`}
    >
      {renaming ? (
        <form
          onSubmit={(ev) => {
            ev.preventDefault();
            void commitRename();
          }}
          onClick={(ev) => ev.stopPropagation()}
          className="flex items-center gap-1"
        >
          <input
            type="text"
            autoFocus
            maxLength={80}
            value={draftTitle}
            disabled={saving}
            onChange={(e) => setDraftTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                cancelRename();
              }
            }}
            aria-label={t("修改作品书名", "Rename series title")}
            className="ui-input py-1 px-2 text-xs flex-1 min-w-0"
          />
          <button
            type="submit"
            disabled={saving}
            className="ui-btn ui-btn--primary p-1 shrink-0"
            title={t("保存新书名", "Save title")}
          >
            <Check className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={cancelRename}
            className="ui-btn ui-btn--ghost p-1 shrink-0"
            title={t("取消", "Cancel")}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </form>
      ) : (
        <div className="flex items-center justify-between gap-1.5">
          <div className="flex items-center gap-1 min-w-0">
            <span className="serif-heading font-semibold text-sm truncate">{item.seriesTitle}</span>
            <button
              type="button"
              onClick={startRename}
              className={`ui-btn ui-btn--ghost p-0.5 shrink-0 ${
                selected ? "opacity-80 hover:opacity-100" : "opacity-0 group-hover:opacity-80 focus:opacity-100"
              }`}
              title={t("修改书名", "Rename book")}
              aria-label={t("修改书名", "Rename book")}
            >
              <Pencil className="w-3 h-3" />
            </button>
          </div>
          <span className="ui-badge shrink-0">
            {item.orientation === "ai_visual"
              ? t("🌌 AI视觉", "🌌 AI Visual")
              : t("🎭 真人细腻", "🎭 Character")}
          </span>
        </div>
      )}

      <div className="mt-1 flex items-center gap-1.5 text-xs text-[var(--studio-text-muted)] flex-wrap">
        {item.contentLanguage && item.contentLanguage !== "zh-CN" && (
          <>
            <span className="text-[var(--studio-accent)] font-semibold">{langBadge}</span>
            <span>·</span>
          </>
        )}
        <span>{t(`${item.chapterCount} 章`, `${item.chapterCount} Ch`)}</span>
        <span>·</span>
        <span>
          {(item.totalChars / 1000).toFixed(1)}k {wordMode ? t("词", "w") : t("字", "ch")}
        </span>
        {item.hasDramaPack && (
          <>
            <span>·</span>
            <span className="text-[var(--studio-success)]">{t("含剧本/声画", "Drama Ready")}</span>
          </>
        )}
      </div>

      {item.parentProject && (
        <div className="mt-1.5 flex items-center gap-1 text-[11px] text-[var(--studio-accent)]">
          <GitBranch className="w-3 h-3 shrink-0" />
          <span className="truncate">
            {t(
              `分支自 ${item.parentProject} (第${item.branchedAtChapter ?? 1}章)`,
              `Forked from ${item.parentProject} (Ch.${item.branchedAtChapter ?? 1})`,
            )}
          </span>
        </div>
      )}
    </div>
  );
});
ShelfCard.displayName = "ShelfCard";

export const Sidebar: React.FC = () => {
  const projects = useStudioStore((s) => s.projects);
  const activeSlug = useStudioStore((s) => s.activeSlug);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const selectProject = useStudioStore((s) => s.selectProject);
  const renameProject = useStudioStore((s) => s.renameProject);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const startNewProjectDraft = useStudioStore((s) => s.startNewProjectDraft);
  const setForkModalOpen = useStudioStore((s) => s.setForkModalOpen);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const triggerSyncArchivist = useStudioStore((s) => s.triggerSyncArchivist);
  const toggleBookshelf = useStudioStore((s) => s.toggleBookshelf);
  const { t, contentLangBadge } = useI18n();

  const chapterCount = activeDetail?.chapterIndex.length ?? 0;
  const syncedCount = activeDetail?.archivistLedger?.synced_chapters?.length ?? 0;
  const factsCount = activeDetail?.overview.continuityFactsCount ?? 0;

  return (
    <aside className="studio-sidebar p-3 gap-3">
      <div className="flex items-center justify-between gap-2 min-w-0">
        <div className="flex items-center gap-1.5 min-w-0 text-xs font-semibold uppercase tracking-wider text-[var(--studio-text-secondary)]">
          <FolderKanban className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">{t(`书架 (${projects.length})`, `Shelf (${projects.length})`)}</span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => void refreshProjects()}
            className="ui-btn ui-btn--ghost p-1.5"
            title={t("刷新本地项目目录", "Refresh project directory")}
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={startNewProjectDraft}
            className="ui-btn ui-btn--primary py-1 px-2.5 text-xs"
            title={t("新建多语种小说或导入原稿", "Create new multilingual novel or import")}
          >
            <Plus className="w-3.5 h-3.5 shrink-0" />
            <span>{t("新书", "New")}</span>
          </button>
          <button
            type="button"
            onClick={toggleBookshelf}
            className="ui-btn ui-btn--ghost p-1.5"
            title={t("收起左侧作品书架", "Collapse bookshelf sidebar")}
            aria-label={t("收起左侧作品书架", "Collapse bookshelf sidebar")}
          >
            <PanelLeftClose className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <div className="ui-scroll flex-1 space-y-2 pr-0.5">
        {projects.map((proj) => (
          <ShelfCard
            key={proj.slug}
            item={proj}
            selected={proj.slug === activeSlug}
            onSelect={(slug) => void selectProject(slug, true)}
            onRename={renameProject}
            t={t}
            langBadge={contentLangBadge(proj.contentLanguage)}
          />
        ))}
      </div>

      {activeDetail && chapterCount > 0 && (
        <div className="pt-2.5 border-t border-[var(--studio-border)] flex flex-col gap-2">
          <button
            type="button"
            disabled={Boolean(busyLabel)}
            onClick={() => void triggerSyncArchivist(false)}
            className="ui-btn w-full justify-between text-xs"
            title={t(
              "专职单章场记 Agent 逐章清点遗漏角色、换装、独立道具与简要",
              "Run Chapter Archivist Agent to sync cast, outfits, atomic props & synopses",
            )}
          >
            <span className="inline-flex items-center gap-1.5">
              <Compass className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>{t("专职场记账本", "Archivist Ledger")}</span>
            </span>
            <span className="ui-badge">
              {syncedCount}/{chapterCount}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setBibleDrawerOpen(true)}
            className="ui-btn w-full justify-between text-xs"
          >
            <span className="inline-flex items-center gap-1.5">
              <ShieldCheck className="w-3.5 h-3.5 text-[var(--studio-success)]" />
              <span>{t("设定与防吃书账本", "Bible & Continuity")}</span>
            </span>
            <span className="ui-badge">{t(`${factsCount} 锚点`, `${factsCount} Facts`)}</span>
          </button>

          <button
            type="button"
            onClick={() => setForkModalOpen(true)}
            className="ui-btn ui-btn--ghost w-full justify-center text-xs"
          >
            <GitBranch className="w-3.5 h-3.5" />
            <span>{t("从指定章节平行分叉", "Fork Parallel Branch")}</span>
          </button>
        </div>
      )}
    </aside>
  );
};
