/**
 * RewriteDrawerBar.tsx —— 阅读台轻量「推翻重写与历史版本恢复」展开面板。
 *
 * 支持仅重写本章、从本章起连带重编重写至末章（第 1 章可整本按最新引擎重开），
 * 所有重写前自动备份至 `chapters/history/`，可随时一键恢复任意历史快照。
 */

import React, { useEffect, useState } from "react";

import { History, RotateCcw, Sparkles, X } from "lucide-react";

import { useI18n } from "../../i18n";
import {
  listChapterRevisions,
  restoreChapterRevision,
  rewriteChapters,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { ChapterRevision } from "../../types";

interface RewriteDrawerBarProps {
  slug: string;
  chapterNum: number;
  totalChapters: number;
  onClose: () => void;
}

export const RewriteDrawerBar: React.FC<RewriteDrawerBarProps> = ({
  slug,
  chapterNum,
  totalChapters,
  onClose,
}) => {
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const setActiveChapterNum = useStudioStore((s) => s.setActiveChapterNum);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const [brief, setBrief] = useState("");
  const [cascade, setCascade] = useState(false);
  const [revisions, setRevisions] = useState<ChapterRevision[]>([]);

  useEffect(() => {
    setCascade(false);
    void listChapterRevisions(slug, chapterNum)
      .then(({ data }) => setRevisions(data))
      .catch(() => setRevisions([]));
  }, [slug, chapterNum]);

  const handleRewrite = async () => {
    if (busyLabel) return;
    setBusyLabel(
      cascade
        ? t(`正在备份原稿并从第 ${chapterNum} 章起连带重写至第 ${totalChapters} 章...`, `Rewriting Ch.${chapterNum}-${totalChapters}...`)
        : t(`正在备份原稿并推翻重写第 ${chapterNum} 章...`, `Rewriting Chapter ${chapterNum}...`),
    );
    try {
      const { data, timestamp } = await rewriteChapters({ slug, fromChapter: chapterNum, brief, cascade });
      applyUpdatedDetail(data, timestamp);
      setActiveChapterNum(chapterNum);
      setBrief("");
      const { data: updatedRevs } = await listChapterRevisions(slug, chapterNum);
      setRevisions(updatedRevs);
      pushToast(
        "success",
        cascade
          ? t(`第 ${chapterNum}～${totalChapters} 章已重写完成（旧稿已自动备份）！`, `Rewrote Ch.${chapterNum}-${totalChapters}!`)
          : t(`第 ${chapterNum} 章已推翻重写完成（旧稿已自动备份）！`, `Rewrote Ch.${chapterNum}!`),
      );
      if (data.syncStatus?.roleChangeNotice) {
        pushToast("info", data.syncStatus.roleChangeNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const handleRestore = async (fileName: string) => {
    if (busyLabel) return;
    setBusyLabel(t("正在恢复历史版本快照...", "Restoring snapshot..."));
    try {
      const { data, timestamp } = await restoreChapterRevision(slug, chapterNum, fileName);
      applyUpdatedDetail(data, timestamp);
      setActiveChapterNum(chapterNum);
      const { data: updatedRevs } = await listChapterRevisions(slug, chapterNum);
      setRevisions(updatedRevs);
      pushToast("success", t("已恢复所选历史版本（当前稿件也已自动留存备份）！", "Snapshot restored!"));
      if (data.syncStatus?.roleChangeNotice) {
        pushToast("info", data.syncStatus.roleChangeNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
    }
  };

  const formatTime = (ts: number) =>
    ts > 0 ? new Date(ts).toLocaleString(undefined, { month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" }) : "";

  return (
    <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-elevated)] p-3.5 space-y-3 text-xs">
      <div className="flex items-center justify-between gap-2">
        <div className="font-semibold flex items-center gap-1.5 text-[var(--studio-text)]">
          <RotateCcw className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>{t(`推翻重写第 ${chapterNum} 章（摆脱旧稿束缚，自动备份原稿）`, `Rewrite Chapter ${chapterNum} (Auto-Backup)`)}</span>
        </div>
        <button type="button" onClick={onClose} className="ui-btn ui-btn--ghost p-1">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      <input
        type="text"
        value={brief}
        onChange={(e) => setBrief(e.target.value)}
        disabled={Boolean(busyLabel)}
        placeholder={t(
          "可选重写要求：例如“删掉多余过场直接进冲突 / 把恶霸反杀写得更解气搞笑一点”（留空则按原细纲全新演一遍）",
          "Optional rewrite notes (e.g. cut slow intro, make the comeback funnier)...",
        )}
        className="ui-input text-xs"
      />

      <div className="flex flex-wrap items-center justify-between gap-2">
        {chapterNum < totalChapters ? (
          <label className="flex items-center gap-2 cursor-pointer text-[11.5px] text-[var(--studio-text-secondary)]">
            <input
              type="checkbox"
              checked={cascade}
              onChange={(e) => setCascade(e.target.checked)}
              disabled={Boolean(busyLabel)}
            />
            <span>
              {chapterNum === 1
                ? t(`整本从第 1 章起按最新引擎重编并重写全部 ${totalChapters} 章`, `Full-book rewrite Ch.1-${totalChapters} with latest engine`)
                : t(`同时重编细纲并连带重写第 ${chapterNum}～${totalChapters} 章`, `Cascade replan & rewrite Ch.${chapterNum}-${totalChapters}`)}
            </span>
          </label>
        ) : (
          <span className="text-[11px] text-[var(--studio-text-muted)]">
            {t("重写将按前文累积硬事实账本走完整穿帮审计与盲读门控。", "Runs full v3.1.1 continuity & blind-read loop.")}
          </span>
        )}

        <button
          type="button"
          disabled={Boolean(busyLabel)}
          onClick={() => void handleRewrite()}
          className="ui-btn ui-btn--primary text-xs shrink-0"
        >
          <Sparkles className="w-3.5 h-3.5" />
          <span>{cascade ? t("备份并连带重写", "Backup & Cascade Rewrite") : t("备份并重写本章", "Backup & Rewrite")}</span>
        </button>
      </div>

      {revisions.length > 0 && (
        <div className="pt-2 border-t border-[var(--studio-border)] space-y-1.5">
          <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[var(--studio-text-muted)]">
            <History className="w-3.5 h-3.5" />
            <span>{t(`本章历史备份（${revisions.length} 版，点即可恢复）`, `Saved Snapshots (${revisions.length})`)}</span>
          </div>
          <div className="space-y-1">
            {revisions.map((rev) => (
              <div
                key={rev.fileName}
                className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded bg-[var(--studio-surface)] border border-[var(--studio-border)]"
              >
                <div className="min-w-0 truncate text-[11px] text-[var(--studio-text-secondary)]">
                  <span className="font-mono mr-2">{formatTime(rev.createdAtTs)}</span>
                  <span className="mr-2">{rev.charCount} 字</span>
                  <span className="text-[var(--studio-text-muted)]">{rev.preview}</span>
                </div>
                <button
                  type="button"
                  disabled={Boolean(busyLabel)}
                  onClick={() => void handleRestore(rev.fileName)}
                  className="ui-btn py-0.5 px-2 text-[11px] shrink-0"
                >
                  <span>{t("↩ 恢复此版", "↩ Restore")}</span>
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
