/**
 * ReaderToolbar.tsx —— 小说连载台顶部工具条（目录/质检卡片双侧折叠、专注宽屏阅读与章内改写入口）。
 */

import React from "react";

import {
  Edit3,
  Library,
  Maximize2,
  Minimize2,
  PanelLeftClose,
  PanelLeftOpen,
  PanelRightClose,
  PanelRightOpen,
  RotateCcw,
  X,
} from "lucide-react";

import { useI18n } from "../../i18n";

interface ReaderToolbarProps {
  chapterCount: number;
  showOutlineRail: boolean;
  showAuditRail: boolean;
  hasAuditRail: boolean;
  highBugCount: number;
  allClean: boolean;
  editing: boolean;
  showRewrite: boolean;
  onToggleOutlineRail: () => void;
  onToggleAuditRail: () => void;
  onToggleFocusReading: () => void;
  onOpenDirectoryModal: () => void;
  onToggleRewrite: () => void;
  onStartEdit: () => void;
  onCancelEdit: () => void;
}

export const ReaderToolbar: React.FC<ReaderToolbarProps> = ({
  chapterCount,
  showOutlineRail,
  showAuditRail,
  hasAuditRail,
  highBugCount,
  allClean,
  editing,
  showRewrite,
  onToggleOutlineRail,
  onToggleAuditRail,
  onToggleFocusReading,
  onOpenDirectoryModal,
  onToggleRewrite,
  onStartEdit,
  onCancelEdit,
}) => {
  const { t } = useI18n();
  const isFocusMode = !showOutlineRail && (!hasAuditRail || !showAuditRail);

  return (
    <div className="flex flex-wrap items-center justify-between gap-2 px-5 py-2 border-b border-[var(--studio-border)] bg-[var(--studio-surface)] shrink-0">
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          onClick={onToggleOutlineRail}
          aria-pressed={showOutlineRail}
          className="ui-btn py-1 px-2 text-xs"
          title={
            showOutlineRail
              ? t("收起左侧章节目录栏", "Collapse chapter outline rail")
              : t("展开左侧章节目录栏", "Expand chapter outline rail")
          }
        >
          {showOutlineRail ? (
            <PanelLeftClose className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          ) : (
            <PanelLeftOpen className="w-3.5 h-3.5" />
          )}
          <span>{showOutlineRail ? t("收起目录", "Hide Outline") : t("展开目录", "Outline")}</span>
        </button>

        <button
          type="button"
          onClick={onOpenDirectoryModal}
          className="ui-btn py-1 px-2.5 text-xs"
        >
          <Library className="w-3.5 h-3.5" />
          <span>{t(`全书目录 (${chapterCount}章)`, `Directory (${chapterCount} Ch)`)}</span>
        </button>

        <span
          className="ui-badge hidden xl:inline-flex"
          title={t(
            "聚焦阅读区时可直接用键盘方向键翻章与滚动",
            "Use Left/Right arrows for chapters, Up/Down to scroll",
          )}
        >
          {t("⌨️ ←/→ 上下章 · ↑/↓ 滚动", "⌨️ ←/→ Prev/Next · ↑/↓ Scroll")}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {!editing ? (
          <>
            <button
              type="button"
              onClick={onToggleRewrite}
              className={`ui-btn py-1 px-2.5 text-xs ${showRewrite ? "ui-btn--primary" : ""}`}
            >
              <RotateCcw className="w-3.5 h-3.5" />
              <span>{t("重写本章", "Rewrite")}</span>
            </button>
            <button type="button" onClick={onStartEdit} className="ui-btn py-1 px-2.5 text-xs">
              <Edit3 className="w-3.5 h-3.5" />
              <span>{t("编辑与精修", "Edit & Polish")}</span>
            </button>
          </>
        ) : (
          <button
            type="button"
            onClick={onCancelEdit}
            className="ui-btn ui-btn--ghost py-1 px-2.5 text-xs"
          >
            <X className="w-3.5 h-3.5" />
            <span>{t("取消", "Cancel")}</span>
          </button>
        )}

        <button
          type="button"
          onClick={onToggleFocusReading}
          className={`ui-btn py-1 px-2 text-xs ${isFocusMode ? "ui-btn--primary" : ""}`}
          title={
            isFocusMode
              ? t("恢复两侧目录与质检卡片栏", "Restore outline & audit sidebars")
              : t("一键收起目录与右侧卡片，专注宽屏阅读", "Collapse both sidebars for wide reading")
          }
        >
          {isFocusMode ? (
            <Minimize2 className="w-3.5 h-3.5" />
          ) : (
            <Maximize2 className="w-3.5 h-3.5" />
          )}
          <span>{isFocusMode ? t("恢复边栏", "Restore") : t("专注阅读", "Focus")}</span>
        </button>

        {hasAuditRail && (
          <button
            type="button"
            onClick={onToggleAuditRail}
            aria-pressed={showAuditRail}
            className="ui-btn py-1 px-2 text-xs"
            title={
              showAuditRail
                ? t("收起右侧质检与纪律卡片栏", "Collapse audit & craft cards rail")
                : t("展开右侧质检与纪律卡片栏", "Expand audit & craft cards rail")
            }
          >
            {showAuditRail ? (
              <PanelRightClose className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            ) : (
              <PanelRightOpen className="w-3.5 h-3.5" />
            )}
            <span>{showAuditRail ? t("收起卡片", "Hide Cards") : t("质检卡片", "Cards")}</span>
            {!showAuditRail && (highBugCount > 0 || !allClean) && (
              <span className="ui-badge ui-badge--warn py-0 px-1.5 text-[10.5px]">
                {highBugCount > 0
                  ? t(`${highBugCount} 穿帮`, `${highBugCount} bugs`)
                  : t("待微调", "Check")}
              </span>
            )}
          </button>
        )}
      </div>
    </div>
  );
};
