/**
 * ReaderPanel.tsx —— 阶段 ②「连载审读与导演改向台」（含千章分级目录、独立本章简要与方向键操控）。
 *
 * 交互快捷键（聚焦于阅读区且未处于输入框/弹窗时生效）：
 * - `←` / `→`：切换上一章 / 下一章并自动回到章首；
 * - `↑` / `↓`：平滑上下滚动小说正文。
 */

import { ShortReadNote } from "./ShortReadNote";
import React, { useCallback, useEffect, useRef, useState } from "react";

import { ChevronLeft, ChevronRight } from "lucide-react";

import { AuditRail } from "./AuditRail";
import { CampaignWorkspacePanel } from "../campaign/CampaignWorkspacePanel";
import { ShortFilmPanel } from "../shortFilm/ShortFilmPanel";
import { confirmLeaveUnsaved } from "../../store/unsavedGuard";
import { ChapterEditorBox } from "./ChapterEditorBox";
import { ChapterOutlineRail } from "./ChapterOutlineRail";
import { ChapterSynopsisBanner } from "./ChapterSynopsisBanner";
import { DirectorBar } from "./DirectorBar";
import { FullDirectoryModal } from "./FullDirectoryModal";
import { ReaderToolbar } from "./ReaderToolbar";
import { RewriteDrawerBar } from "./RewriteDrawerBar";

import { useActiveBriefConstraints } from "../../hooks/useActiveBriefConstraints";
import { useReaderArrowKeys } from "../../hooks/useReaderArrowKeys";
import { useI18n } from "../../i18n";
import { saveChapterSynopsis, saveOrPolishChapter } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

export const ReaderPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const activeChapterNum = useStudioStore((s) => s.activeChapterNum);
  const setActiveChapterNum = useStudioStore((s) => s.setActiveChapterNum);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);
  const bibleDrawerOpen = useStudioStore((s) => s.bibleDrawerOpen);
  const settingsModalOpen = useStudioStore((s) => s.settingsModalOpen);
  const forkModalOpen = useStudioStore((s) => s.forkModalOpen);
  const showOutlineRail = useStudioStore((s) => s.showOutlineRail);
  const toggleOutlineRail = useStudioStore((s) => s.toggleOutlineRail);
  const showAuditRail = useStudioStore((s) => s.showAuditRail);
  const toggleAuditRail = useStudioStore((s) => s.toggleAuditRail);
  const setReaderRails = useStudioStore((s) => s.setReaderRails);
  const showSynopsisBanner = useStudioStore((s) => s.showSynopsisBanner);
  const toggleSynopsisBanner = useStudioStore((s) => s.toggleSynopsisBanner);
  const { t } = useI18n();

  const chapterIndex = activeDetail?.chapterIndex ?? [];
  const chapters = activeDetail?.chapters ?? [];
  const currentIndexMeta =
    chapterIndex.find((c) => c.chapterNum === activeChapterNum) ?? chapterIndex[0] ?? null;
  const currentChapter = chapters.find((c) => c.chapterNum === activeChapterNum) ?? null;

  const scrollContainerRef = useRef<HTMLElement | null>(null);
  const [directoryModalOpen, setDirectoryModalOpen] = useState(false);
  const [editing, setEditing] = useState(false);
  const [showRewrite, setShowRewrite] = useState(false);
  const [editingSynopsis, setEditingSynopsis] = useState(false);
  const [draftText, setDraftText] = useState("");
  const [polishPrompt, setPolishPrompt] = useState("");
  const { isIpTrack, isCommercial, briefNoDialogue, briefProtectedTerms } = useActiveBriefConstraints(activeDetail);
  const hasVersionedBrief = activeDetail?.workspace?.currentBriefRev != null;
  const [campaignView, setCampaignView] = useState(() => Boolean(isIpTrack && (hasVersionedBrief || chapterIndex.length === 0)));

  useEffect(() => {
    setCampaignView(Boolean(isIpTrack && (hasVersionedBrief || chapterIndex.length === 0)));
  }, [activeDetail?.overview.slug, isIpTrack, hasVersionedBrief]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setEditing(false);
    setShowRewrite(false);
    setDraftText(currentChapter?.text ?? "");
    setPolishPrompt("");
    scrollContainerRef.current?.scrollTo({ top: 0 });
  }, [activeChapterNum, currentChapter?.text]);

  const metaPos = chapterIndex.findIndex((c) => c.chapterNum === activeChapterNum);
  const prevMeta = metaPos > 0 ? chapterIndex[metaPos - 1] : null;
  const nextMeta =
    metaPos >= 0 && metaPos < chapterIndex.length - 1 ? chapterIndex[metaPos + 1] : null;

  const jumpToChapter = useCallback(
    (num: number) => {
      setActiveChapterNum(num);
      scrollContainerRef.current?.scrollTo({ top: 0, behavior: "smooth" });
    },
    [setActiveChapterNum],
  );

  useReaderArrowKeys({
    disabled: directoryModalOpen || campaignView || bibleDrawerOpen || settingsModalOpen ||
      forkModalOpen ||
      editing ||
      showRewrite ||
      editingSynopsis,
    prevChapterNum: prevMeta?.chapterNum ?? null,
    nextChapterNum: nextMeta?.chapterNum ?? null,
    onJumpChapter: jumpToChapter,
    scrollContainerRef,
  });

  if (activeDetail && isIpTrack && (chapterIndex.length === 0 || campaignView)) {
    if (!chapterIndex.length && activeDetail.workspace?.shortFilmEnabled && !hasVersionedBrief)
      return <ShortFilmPanel key={activeDetail.overview.slug} slug={activeDetail.overview.slug} />;
    return (
      <div className="h-full flex flex-col min-h-0">
        {chapterIndex.length > 0 && (
          <div className="px-4 py-2 border-b border-[var(--studio-border)] flex items-center gap-2 text-xs">
            <button type="button" onClick={() => confirmLeaveUnsaved("打开正文") && setCampaignView(false)} className="ui-btn py-1 text-xs">正文审读与精修</button>
          </div>
        )}
        <div className="flex-1 min-h-0"><CampaignWorkspacePanel key={activeDetail.overview.slug} /></div>
      </div>
    );
  }
  if (!activeDetail || chapterIndex.length === 0) {
    return (
      <div className="h-full flex flex-col items-center justify-center p-8 text-center space-y-3">
        <p className="serif-heading text-lg font-semibold m-0">当前项目尚无已落盘的小说章节</p>
        <button type="button" onClick={() => setActiveStage("setup")} className="ui-btn ui-btn--primary">前往立项与总纲台</button>
      </div>
    );
  }

  const handleSaveChapter = async (withAiPolish: boolean) => {
    if (!currentChapter || busyLabel) return;
    if (withAiPolish && !polishPrompt.trim()) {
      pushToast("info", "请输入本章修改口令后再点击 AI 定向润色。");
      return;
    }
    setBusyLabel(withAiPolish ? "正在按指令精修本章并同步场记..." : "正在保存章节原稿...");
    try {
      const { data, timestamp } = await saveOrPolishChapter({
        slug: activeDetail.overview.slug,
        chapterNum: currentChapter.chapterNum,
        newText: draftText,
        instruction: withAiPolish ? polishPrompt.trim() : undefined,
      });
      applyUpdatedDetail(data, timestamp);
      setActiveChapterNum(currentChapter.chapterNum);
      setEditing(false);
      pushToast("success", withAiPolish ? "本章已完成 AI 精修！" : "手改正文已保存！");
      if (data.syncStatus?.roleChangeNotice) {
        pushToast("info", data.syncStatus.roleChangeNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
    }
  };

  const handleSaveSynopsis = async (synopsis: string, hookNote: string) => {
    if (!currentIndexMeta || busyLabel) return;
    setBusyLabel("正在保存本章剧情简要...");
    try {
      const { data, timestamp } = await saveChapterSynopsis({
        slug: activeDetail.overview.slug,
        chapterNum: currentIndexMeta.chapterNum,
        synopsis,
        hookNote,
      });
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "本章剧情简要已更新！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
    }
  };

  const paragraphs = (currentChapter?.text ?? "")
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

  const hasAuditRail = Boolean(currentChapter);
  const highBugCount = currentChapter?.eval?.continuity_audit?.high_bugs?.length ?? 0;
  const allClean = currentChapter?.readability.allClean ?? true;
  const openRailCount = (showOutlineRail ? 1 : 0) + (hasAuditRail && showAuditRail ? 1 : 0);
  const contentWidthClass =
    openRailCount === 0 ? "max-w-5xl" : openRailCount === 1 ? "max-w-4xl" : "max-w-3xl";
  const mainPaddingClass =
    openRailCount === 0 ? "px-10 py-6" : openRailCount === 1 ? "px-8 py-6" : "px-6 py-6";

  const handleToggleFocusReading = () => {
    const isFocus = !showOutlineRail && (!hasAuditRail || !showAuditRail);
    setReaderRails(isFocus, isFocus);
  };

  return (
    <div className="h-full flex flex-col min-h-0">
      <div className="flex-1 flex min-h-0">
        {showOutlineRail && (
          <ChapterOutlineRail
            items={chapterIndex}
            activeChapterNum={activeChapterNum}
            onSelectChapter={jumpToChapter}
            onOpenFullModal={() => setDirectoryModalOpen(true)}
            onCollapse={toggleOutlineRail}
          />
        )}

        <div className="flex-1 flex flex-col min-w-0 min-h-0">
          <ReaderToolbar
            chapterCount={chapterIndex.length}
            showOutlineRail={showOutlineRail}
            showAuditRail={showAuditRail}
            hasAuditRail={hasAuditRail}
            highBugCount={highBugCount}
            allClean={allClean}
            editing={editing}
            showRewrite={showRewrite}
            onToggleOutlineRail={toggleOutlineRail}
            onToggleAuditRail={toggleAuditRail}
            onToggleFocusReading={handleToggleFocusReading}
            onOpenDirectoryModal={() => setDirectoryModalOpen(true)}
            onToggleRewrite={() => setShowRewrite((v) => !v)}
            onStartEdit={() => {
              setShowRewrite(false);
              setEditing(true);
            }}
            onCancelEdit={() => {
              setEditing(false);
              setDraftText(currentChapter?.text ?? "");
            }}
          />

          <main ref={scrollContainerRef} className={`flex-1 ui-scroll ${mainPaddingClass}`}>
            <div className={`${contentWidthClass} mx-auto space-y-5`}>
              {showRewrite && currentChapter && (
                <RewriteDrawerBar
                  slug={activeDetail.overview.slug}
                  chapterNum={currentChapter.chapterNum}
                  totalChapters={chapterIndex.length}
                  onClose={() => setShowRewrite(false)}
                />
              )}

              {activeDetail.syncStatus?.roleChangeNotice && (
                <div className="rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] px-3.5 py-2.5 text-xs flex flex-wrap items-center justify-between gap-2">
                  <span>⚠️ {activeDetail.syncStatus.roleChangeNotice}</span>
                  <button type="button" onClick={() => setActiveStage("assets")} className="ui-btn ui-btn--primary text-[11px] py-1 shrink-0">
                    前往 ④ 设定中心决定是否同步
                  </button>
                </div>
              )}

              <div>
                <div className="text-xs text-[var(--studio-text-muted)]">
                  {t(
                    `《${activeDetail.overview.seriesTitle}》 · 第 ${activeChapterNum} / ${chapterIndex.length} 章`,
                    `${activeDetail.overview.seriesTitle} · Chapter ${activeChapterNum} / ${chapterIndex.length}`,
                  )}
                </div>
                <h2 className="serif-heading text-2xl font-bold m-0 mt-1">
                  {t(
                    `第${activeChapterNum}章 《${currentIndexMeta?.title ?? ""}》`,
                    `Chapter ${activeChapterNum} — ${currentIndexMeta?.title ?? ""}`,
                  )}
                </h2>
              </div>

              <ChapterSynopsisBanner
                meta={currentIndexMeta}
                disabled={Boolean(busyLabel)}
                collapsed={!showSynopsisBanner}
                onToggleCollapse={toggleSynopsisBanner}
                onEditingChange={setEditingSynopsis}
                onSave={handleSaveSynopsis}
              />

              {isIpTrack && (
                <div className="flex items-center justify-between gap-2 rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] px-3 py-2 text-xs">
                  <span>IP 短篇 / 商业活动项目 · 当前状态：{activeDetail.workspace?.workflowStatus ?? "active"}</span>
                  <button type="button" disabled={editing || editingSynopsis || showRewrite} onClick={() => setCampaignView(true)} className="ui-btn ui-btn--primary py-1 text-xs">{t("打开 Brief · 选稿 · 交付", "Brief · Pitches · Delivery")}</button>
                </div>
              )}

              {activeChapterNum === 1 && !editing && activeDetail.shortRead && (
                <ShortReadNote key={activeDetail.overview.slug} record={activeDetail.shortRead} />
              )}
              {!currentChapter ? (
                <div className="py-12 text-center text-xs text-[var(--studio-text-muted)]">
                  正在按需加载第 {activeChapterNum} 章正文...
                </div>
              ) : editing ? (
                <ChapterEditorBox
                  slug={activeDetail.overview.slug}
                  chapterNum={currentChapter.chapterNum}
                  isCommercial={isCommercial}
                  noDialogue={briefNoDialogue}
                  protectedTerms={briefProtectedTerms}
                  draftText={draftText}
                  polishPrompt={polishPrompt}
                  disabled={Boolean(busyLabel)}
                  onDraftChange={setDraftText}
                  onPolishPromptChange={setPolishPrompt}
                  onSave={(ai) => void handleSaveChapter(ai)}
                />
              ) : (
                <article className="novel-prose">
                  {paragraphs.map((para, i) => (
                    <p key={i}>{para}</p>
                  ))}
                </article>
              )}

              <div className="pt-6 border-t border-[var(--studio-border)] flex items-center justify-between">
                <button type="button" disabled={!prevMeta} onClick={() => prevMeta && jumpToChapter(prevMeta.chapterNum)} className="ui-btn">
                  <ChevronLeft className="w-4 h-4" />
                  <span>{prevMeta ? t(`上一章：第${prevMeta.chapterNum}章`, `Prev: Ch.${prevMeta.chapterNum}`) : t("已是首章", "First Chapter")}</span>
                </button>
                <button type="button" disabled={!nextMeta} onClick={() => nextMeta && jumpToChapter(nextMeta.chapterNum)} className="ui-btn">
                  <span>{nextMeta ? t(`下一章：第${nextMeta.chapterNum}章`, `Next: Ch.${nextMeta.chapterNum}`) : t("已是最新章", "Latest Chapter")}</span>
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>
            </div>
          </main>
        </div>

        {currentChapter && showAuditRail && (
          <AuditRail
            chapter={currentChapter}
            storyBible={activeDetail.storyBible}
            onCollapse={toggleAuditRail}
          />
        )}
      </div>

      <DirectorBar />

      <FullDirectoryModal
        open={directoryModalOpen}
        seriesTitle={activeDetail.overview.seriesTitle}
        items={chapterIndex}
        activeChapterNum={activeChapterNum}
        onSelectChapter={jumpToChapter}
        onClose={() => setDirectoryModalOpen(false)}
      />
    </div>
  );
};
