/**
 * ExistingProjectArchiveView.tsx —— 已有章节小说的受保护总纲档案视图（支持双语界面与出海语种展示）。
 */

import React from "react";

import { BookMarked, BookOpen, Lock, PlusCircle } from "lucide-react";

import { useI18n } from "../../i18n";

import type { ProjectDetail } from "../../types";

interface ExistingProjectArchiveViewProps {
  detail: ProjectDetail;
  onOpenBibleDrawer: () => void;
  onGoNovelStage: () => void;
  onCloneNewDraft: (seedLogline: string) => void;
}

export const ExistingProjectArchiveView: React.FC<ExistingProjectArchiveViewProps> = ({
  detail,
  onOpenBibleDrawer,
  onGoNovelStage,
  onCloneNewDraft,
}) => {
  const { t, contentLangBadge } = useI18n();
  const { overview, storyBible, creationProfile } = detail;
  const chars = storyBible.characters ?? [];
  const plans = storyBible.chapters_plan ?? [];

  return (
    <div className="ui-scroll h-full p-6">
      <div className="max-w-4xl mx-auto space-y-5">
        <div className="ui-card p-5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="flex items-center gap-2 flex-wrap">
                <h1 className="serif-heading text-2xl font-bold m-0">
                  {t(`《${overview.seriesTitle}》 · 作品总纲档案`, `${overview.seriesTitle} · Series Bible Archive`)}
                </h1>
                <span className="ui-badge ui-badge--success">
                  <Lock className="w-3 h-3" />{" "}
                  {t(`已保护连载原稿 (${overview.chapterCount} 章)`, `Protected (${overview.chapterCount} Ch)`)}
                </span>
                <span className="ui-badge">{contentLangBadge(creationProfile.contentLanguage)}</span>
              </div>
              <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
                {t("题材：", "Genre: ")}
                {creationProfile.genreLabel} ｜ {t("导向：", "Orientation: ")}
                {creationProfile.orientation === "ai_visual"
                  ? t("🌌 AI 视觉奇观", "🌌 AI Visual Spectacle")
                  : t("🎭 真人细腻小说", "🎭 Character Nuance")}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button type="button" onClick={onOpenBibleDrawer} className="ui-btn ui-btn--primary">
                <BookMarked className="w-3.5 h-3.5" />
                <span>{t("修改设定与语种", "Edit Bible & Language")}</span>
              </button>
              <button type="button" onClick={onGoNovelStage} className="ui-btn">
                <BookOpen className="w-3.5 h-3.5" />
                <span>{t("进入小说连载台", "Open Serial Reader")}</span>
              </button>
              <button
                type="button"
                onClick={() => onCloneNewDraft(storyBible.logline ?? "")}
                className="ui-btn"
              >
                <PlusCircle className="w-3.5 h-3.5" />
                <span>{t("另建新书", "New Series")}</span>
              </button>
            </div>
          </div>

          {storyBible.logline && (
            <div className="p-3 rounded-lg bg-[var(--studio-elevated)] text-xs leading-relaxed">
              <strong>{t("主线卖点：", "Logline: ")}</strong>
              {storyBible.logline}
            </div>
          )}
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="ui-card p-4 space-y-2.5">
            <div className="font-semibold text-sm">
              {t(`核心角色档案 (${chars.length})`, `Core Characters (${chars.length})`)}
            </div>
            <div className="space-y-2 text-xs">
              {chars.map((c, idx) => (
                <div key={idx} className="p-2.5 rounded bg-[var(--studio-elevated)] space-y-0.5">
                  <div className="font-semibold">
                    {c.name} <span className="text-[var(--studio-text-muted)]">· {c.role}</span>
                  </div>
                  <div className="text-[var(--studio-text-secondary)]">{c.vivid_traits}</div>
                </div>
              ))}
            </div>
          </div>

          <div className="ui-card p-4 space-y-2.5">
            <div className="font-semibold text-sm">
              {t(`分章细纲记录 (${plans.length})`, `Chapter Outlines (${plans.length})`)}
            </div>
            <div className="space-y-2 text-xs max-h-96 ui-scroll">
              {plans.map((p, idx) => (
                <div key={idx} className="p-2.5 rounded bg-[var(--studio-elevated)] space-y-0.5">
                  <div className="font-semibold">
                    {t(`第${p.chapter_num}章 《${p.title}》`, `Ch.${p.chapter_num} — ${p.title}`)}
                  </div>
                  <div className="text-[var(--studio-text-secondary)]">{p.scene_1_detail}</div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
