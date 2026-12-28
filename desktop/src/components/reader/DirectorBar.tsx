/**
 * DirectorBar.tsx —— 小说连载台底部导演传声筒（支持常规续写、混搭大改向与本批字数微调）。
 */

import React, { useState } from "react";

import { BookMarked, ChevronDown, ChevronUp, Clapperboard, FastForward, Shuffle } from "lucide-react";

import { useI18n } from "../../i18n";
import { runContinueOrPivot } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

export const DirectorBar: React.FC = () => {
  const openVault = useStudioStore(s => s.setIpVaultModalOpen);
  const activeSlug = useStudioStore((s) => s.activeSlug);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const [mode, setMode] = useState<"continue" | "pivot">("continue");
  const [count, setCount] = useState(2);
  const [wordsOverride, setWordsOverride] = useState<number>(
    activeDetail?.creationProfile.targetChapterWords ?? 3000,
  );
  const [brief, setBrief] = useState("");
  const [collapsed, setCollapsed] = useState(false);

  const handleRun = async () => {
    if (!activeSlug || busyLabel) return;
    if (mode === "pivot" && !brief.trim()) {
      pushToast("info", "中途混搭改向模式下，请输入你想加入的新元素或转折方向。");
      return;
    }

    setBusyLabel(mode === "pivot" ? "正在执行中途混搭改向续写..." : "正在顺接续写新章节...");
    try {
      const { data, timestamp } = await runContinueOrPivot({
        slug: activeSlug,
        mode,
        numNewChapters: count,
        userBrief: brief,
        targetWordsOverride: wordsOverride,
      });
      applyUpdatedDetail(data, timestamp);
      setBrief("");
      pushToast("success", `续写完成！已连载至第 ${data.chapters.length} 章。`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  if (collapsed) {
    return (
      <div className="border-t border-[var(--studio-border)] bg-[var(--studio-surface)] px-5 py-1.5 shrink-0 flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setCollapsed(false)}
          className="ui-btn ui-btn--ghost py-0.5 px-2 text-xs"
        >
          <ChevronUp className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>{t("展开底部导演续写栏", "Expand Director Continue Bar")}</span>
        </button>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setBibleDrawerOpen(true)}
            className="ui-btn ui-btn--ghost py-0.5 px-2 text-xs"
          >
            <BookMarked className="w-3.5 h-3.5" />
            <span>{t("改设定", "Bible")}</span>
          </button>
          <button
            type="button"
            onClick={() => setActiveStage("script")}
            className="ui-btn ui-btn--ghost py-0.5 px-2 text-xs"
          >
            <Clapperboard className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>{t("去剧本台", "Scripts")}</span>
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="border-t border-[var(--studio-border)] bg-[var(--studio-surface)] px-5 py-3 shrink-0">
      <div className="max-w-5xl mx-auto flex flex-wrap items-center gap-2">
        <div className="ui-tabs" role="tablist" aria-label="续写模式选择">
          <button
            type="button"
            role="tab"
            aria-selected={mode === "continue"}
            onClick={() => setMode("continue")}
            className="ui-tab"
          >
            <FastForward className="w-3.5 h-3.5" />
            <span>{t("常规续写", "Continue")}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "pivot"}
            onClick={() => setMode("pivot")}
            className="ui-tab"
          >
            <Shuffle className="w-3.5 h-3.5" />
            <span>{t("混搭大改向", "Plot Pivot")}</span>
          </button>
        </div>

        <button type="button" className="ui-btn text-xs px-3 py-1.5" disabled={!!busyLabel || !activeSlug}
          onClick={() => openVault(true, "guest")}>下集客串</button>
        <input
          type="text"
          value={brief}
          onChange={(e) => setBrief(e.target.value)}
          placeholder={
            mode === "continue"
              ? t(
                  "可选导演口令（可用中文/英文输入，按作品目标语种顺接续写）",
                  "Optional director prompt (Chinese or English; outputs in book's target language)",
                )
              : t(
                  "输入混搭新脑洞（中/英均可），自动与前文账本无吃书咬合...",
                  "Enter plot twist / mashup brief (Chinese or English)...",
                )
          }
          className="ui-input flex-1 min-w-48 text-xs"
        />

        <select
          value={wordsOverride}
          onChange={(e) => setWordsOverride(Number(e.target.value))}
          className="ui-select w-28 text-xs"
          aria-label="Chapter Size"
        >
          <option value={2000}>{t("~2000字/章", "~1400w / 2k ch")}</option>
          <option value={2800}>{t("~2800字/章", "~1900w / 2.8k")}</option>
          <option value={3500}>{t("~3500字/章", "~2400w / 3.5k")}</option>
        </select>

        <select
          value={count}
          onChange={(e) => setCount(Number(e.target.value))}
          className="ui-select w-24 text-xs"
          aria-label="Chapters"
        >
          <option value={1}>{t("+1 章", "+1 Ch")}</option>
          <option value={2}>{t("+2 章", "+2 Ch")}</option>
          <option value={3}>{t("+3 章", "+3 Ch")}</option>
        </select>

        <button
          type="button"
          disabled={Boolean(busyLabel)}
          onClick={() => void handleRun()}
          className="ui-btn ui-btn--primary"
        >
          <span>{t("开写下一批", "Write Next")}</span>
        </button>

        <button
          type="button"
          onClick={() => setBibleDrawerOpen(true)}
          className="ui-btn text-xs"
        >
          <BookMarked className="w-3.5 h-3.5" />
          <span>{t("改设定", "Bible")}</span>
        </button>

        <button
          type="button"
          onClick={() => setActiveStage("script")}
          className="ui-btn text-xs"
        >
          <Clapperboard className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>{t("去剧本台", "Scripts")}</span>
        </button>

        <button
          type="button"
          onClick={() => setCollapsed(true)}
          className="ui-btn ui-btn--ghost p-1.5"
          title={t("收起底部续写栏以增大阅读高度", "Collapse director bar")}
          aria-label={t("收起底部续写栏", "Collapse director bar")}
        >
          <ChevronDown className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
};
