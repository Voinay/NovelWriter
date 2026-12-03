/**
 * ChapterSynopsisBanner.tsx —— 当前阅读章顶部独立的「剧情简要与章末钩子」导读与修订卡。
 *
 * 与左侧紧凑 20 章目录完全解耦，保证目录清爽、简要易读且支持随时原地修订。
 */

import React, { useEffect, useState } from "react";

import { ChevronDown, ChevronUp } from "lucide-react";

import { useI18n } from "../../i18n";

import type { ChapterIndexItem } from "../../types";

interface ChapterSynopsisBannerProps {
  meta: ChapterIndexItem | null;
  disabled: boolean;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onEditingChange?: (editing: boolean) => void;
  onSave: (synopsis: string, hookNote: string) => Promise<void>;
}

export const ChapterSynopsisBanner: React.FC<ChapterSynopsisBannerProps> = ({
  meta,
  disabled,
  collapsed = false,
  onToggleCollapse,
  onEditingChange,
  onSave,
}) => {
  const [editing, setEditing] = useState(false);
  const [draftSynopsis, setDraftSynopsis] = useState("");
  const [draftHook, setDraftHook] = useState("");
  const { t } = useI18n();

  useEffect(() => {
    setEditing(false);
    onEditingChange?.(false);
    setDraftSynopsis(meta?.synopsis ?? "");
    setDraftHook(meta?.hookNote ?? "");
  }, [meta?.chapterNum, meta?.synopsis, meta?.hookNote, onEditingChange]);

  const toggleEdit = () => {
    const next = !editing;
    if (next && collapsed && onToggleCollapse) {
      onToggleCollapse();
    }
    setEditing(next);
    onEditingChange?.(next);
  };

  return (
    <div className="ui-card px-3.5 py-2.5 bg-[var(--studio-elevated)] space-y-2 text-xs">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <span className="font-semibold text-[var(--studio-accent)] shrink-0">
            {t(
              `📌 本章剧情简要（${meta?.charCount ?? 0} 字/词）`,
              `📌 Chapter Synopsis (${meta?.charCount ?? 0} units)`,
            )}
          </span>
          {collapsed && !editing && meta?.synopsis && (
            <span className="text-[var(--studio-text-muted)] truncate">{meta.synopsis}</span>
          )}
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={toggleEdit}
            className="ui-btn ui-btn--ghost py-0.5 px-2 text-[11px]"
          >
            {editing ? t("取消编辑", "Cancel") : t("修订简要", "Edit Synopsis")}
          </button>
          {onToggleCollapse && !editing && (
            <button
              type="button"
              onClick={onToggleCollapse}
              className="ui-btn ui-btn--ghost py-0.5 px-1.5 text-[11px]"
              title={collapsed ? t("展开本章剧情简要", "Expand synopsis") : t("折叠本章剧情简要", "Collapse synopsis")}
            >
              {collapsed ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronUp className="w-3.5 h-3.5" />}
              <span>{collapsed ? t("展开", "Show") : t("收起", "Hide")}</span>
            </button>
          )}
        </div>
      </div>

      {!collapsed && editing ? (
        <div className="space-y-2">
          <textarea
            rows={2}
            value={draftSynopsis}
            onChange={(e) => setDraftSynopsis(e.target.value)}
            placeholder="本章核心剧情简要..."
            className="ui-textarea text-xs"
          />
          <div className="flex items-center gap-2">
            <input
              type="text"
              value={draftHook}
              onChange={(e) => setDraftHook(e.target.value)}
              placeholder="章末悬念钩子备注（可选）..."
              className="ui-input text-xs flex-1"
            />
            <button
              type="button"
              disabled={disabled}
              onClick={() => void onSave(draftSynopsis, draftHook)}
              className="ui-btn ui-btn--primary py-1 px-3 text-xs"
            >
              保存简要
            </button>
          </div>
        </div>
      ) : !collapsed ? (
        <>
          <p className="m-0 text-[var(--studio-text-secondary)] leading-relaxed">
            {meta?.synopsis || "暂无本章简要（可点击右上角修订或运行专职场记自动提炼）"}
          </p>
          {meta?.hookNote && (
            <div className="text-[11px] text-[var(--studio-text-muted)]">
              ⚡ 章末钩子：{meta.hookNote}
            </div>
          )}
        </>
      ) : null}
    </div>
  );
};
