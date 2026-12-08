/**
 * AuditRailAiCard.tsx —— 阅读台右侧「AI 味量化体检 + 一键深度去 AI 味 + 投稿错别字与敏感词校对」闭环卡片。
 */

import React, { useEffect, useState } from "react";
import { AlertTriangle, Check, ChevronDown, ChevronRight, ShieldCheck, Sparkles } from "lucide-react";

import { useI18n } from "../../i18n";
import { deAiPolishChapter, proofreadChapter, saveOrPolishChapter } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { ChapterFull, DeAiPolishMode, ProofreadPlatform, ProofreadReport } from "../../types";

interface Props {
  chapter: ChapterFull;
}

const PLATFORMS: Array<{ id: ProofreadPlatform; zh: string; en: string }> = [
  { id: "general", zh: "通用", en: "General" },
  { id: "tomato", zh: "番茄", en: "Tomato" },
  { id: "qidian", zh: "起点", en: "Qidian" },
  { id: "zhihu", zh: "盐选", en: "Zhihu" },
];

export const AuditRailAiCard: React.FC<Props> = ({ chapter }) => {
  const { t } = useI18n();
  const activeSlug = useStudioStore((s) => s.activeSlug);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [mode, setMode] = useState<DeAiPolishMode>("deep");
  const [platform, setPlatform] = useState<ProofreadPlatform>("tomato");
  const [showHints, setShowHints] = useState(false);
  const [lastDiff, setLastDiff] = useState<{ before: number; after: number; note: string } | null>(null);
  const [proofread, setProofread] = useState<ProofreadReport | null>(null);

  useEffect(() => {
    setLastDiff(null);
    setProofread(null);
    setShowHints(false);
  }, [chapter.chapterNum, activeSlug]);

  const scan = chapter.readability;
  const score = scan.aiFlavorScore ?? 0;
  const hints = scan.aiRiskHints ?? [];
  const uniformPct = Math.round((scan.paraUniformityRatio ?? 0) * 100);
  const tierBadge =
    score <= 3.0
      ? { label: t("像真人", "Human-like"), cls: "ui-badge--success" }
      : score <= 6.0
        ? { label: t("轻中度 AI 痕", "Moderate AI"), cls: "ui-badge--warn" }
        : { label: t("浓 AI 味", "Heavy AI"), cls: "ui-badge--danger" };

  const handleDeAiPolish = async () => {
    if (!activeSlug || busyLabel) return;
    setBusyLabel(
      mode === "deep"
        ? `正在对第 ${chapter.chapterNum} 章执行深度去 AI 味（旧版自动备份）...`
        : `正在对第 ${chapter.chapterNum} 章执行轻度去 AI 味...`,
    );
    try {
      const { data, timestamp } = await deAiPolishChapter(activeSlug, chapter.chapterNum, mode);
      applyUpdatedDetail(data.detail, timestamp);
      setLastDiff({ before: data.beforeScore, after: data.afterScore, note: data.summary });
      pushToast(data.keptOriginal ? "info" : "success", data.summary);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const handleProofread = async () => {
    if (!activeSlug || busyLabel) return;
    setBusyLabel(`正在对第 ${chapter.chapterNum} 章执行投稿错别字与合规体检...`);
    try {
      const { data } = await proofreadChapter(activeSlug, chapter.chapterNum, platform);
      setProofread(data);
      const total = data.typos.length + data.sensitiveFlags.length;
      pushToast(
        total === 0 ? "success" : "info",
        total === 0
          ? `第 ${chapter.chapterNum} 章未发现明显错别字与敏感风险！`
          : `检出 ${data.typos.length} 处错别字/标点、${data.sensitiveFlags.length} 处疑似合规提醒`,
      );
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const handleReplaceTypo = async (orig: string, sugg: string) => {
    if (!activeSlug || busyLabel || !chapter.text.includes(orig)) return;
    setBusyLabel("正在应用一键替换并保存...");
    try {
      const nextText = chapter.text.replace(orig, sugg);
      const { data, timestamp } = await saveOrPolishChapter({
        slug: activeSlug,
        chapterNum: chapter.chapterNum,
        newText: nextText,
      });
      applyUpdatedDetail(data, timestamp);
      setProofread((prev) =>
        prev ? { ...prev, typos: prev.typos.filter((x) => !(x.original === orig && x.suggested === sugg)) } : prev,
      );
      pushToast("success", `已替换「${orig}」→「${sugg}」`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
    }
  };

  return (
    <div className="ui-card p-3 space-y-2.5 text-xs">
      <div className="flex items-center justify-between gap-1.5">
        <span className="font-semibold flex items-center gap-1.5 min-w-0 truncate">
          <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
          <span className="truncate">{t("AI 味体检 & 校对", "AI & Proofread")}</span>
        </span>
        <span className={`ui-badge ${tierBadge.cls} whitespace-nowrap shrink-0`}>
          {score.toFixed(1)}/10 · {tierBadge.label}
        </span>
      </div>

      <div className="grid grid-cols-2 gap-1.5 text-[11px] text-[var(--studio-text-secondary)]">
        <div className="px-2 py-1 rounded bg-[var(--studio-elevated)] flex justify-between">
          <span>3–5 句均匀段</span>
          <span className={uniformPct >= 72 ? "text-[var(--studio-warn)] font-semibold" : ""}>{uniformPct}%</span>
        </div>
        <div className="px-2 py-1 rounded bg-[var(--studio-elevated)] flex justify-between">
          <span>防电报体</span>
          <span className={scan.telegraphicWarning ? "text-[var(--studio-warn)] font-semibold" : "text-[var(--studio-success)]"}>
            {scan.telegraphicWarning ? "偏碎句" : "正常"}
          </span>
        </div>
      </div>

      {hints.length > 0 && (
        <div>
          <button
            type="button"
            onClick={() => setShowHints((v) => !v)}
            className="w-full flex items-center justify-between text-[11px] text-[var(--studio-warn)] bg-transparent border-0 p-0 cursor-pointer"
          >
            <span>查看 {hints.length} 处 AI 味定位提示</span>
            {showHints ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
          </button>
          {showHints && (
            <ul className="mt-1.5 pl-4 space-y-1 text-[11px] text-[var(--studio-text-secondary)] list-disc">
              {hints.map((h, i) => (
                <li key={i}>{h}</li>
              ))}
            </ul>
          )}
        </div>
      )}

      <div className="pt-1.5 border-t border-[var(--studio-border)] space-y-1.5">
        <div className="flex items-center gap-1">
          {(["gentle", "deep"] as DeAiPolishMode[]).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => setMode(m)}
              className={`flex-1 ui-btn py-0.5 text-[11px] justify-center ${mode === m ? "ui-btn--primary" : "ui-btn--ghost"}`}
            >
              {m === "gentle" ? t("轻度保原貌", "Gentle") : t("深度去 AI 味", "Deep Humanize")}
            </button>
          ))}
        </div>
        <button
          type="button"
          disabled={Boolean(busyLabel)}
          onClick={() => void handleDeAiPolish()}
          className="ui-btn ui-btn--primary w-full justify-center text-[11.5px]"
        >
          <Sparkles className="w-3.5 h-3.5" />
          <span>{t("一键降 AI 味精修（自动备份）", "One-Click De-AI Polish")}</span>
        </button>
        {lastDiff && (
          <div className="rounded px-2 py-1.5 bg-[var(--studio-elevated)] text-[11px] text-[var(--studio-text-secondary)]">
            AI 味指数：<span className="font-mono font-semibold">{lastDiff.before.toFixed(1)}</span> →{" "}
            <span className="font-mono font-semibold text-[var(--studio-success)]">{lastDiff.after.toFixed(1)}</span>
            <div className="text-[10.5px] opacity-80 mt-0.5">{lastDiff.note}</div>
          </div>
        )}
      </div>

      <div className="pt-1.5 border-t border-[var(--studio-border)] space-y-1.5">
        <div className="flex items-center gap-1">
          {PLATFORMS.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => setPlatform(p.id)}
              className={`flex-1 ui-btn py-0.5 px-1 text-[10.5px] justify-center ${
                platform === p.id ? "ui-btn--primary" : "ui-btn--ghost"
              }`}
            >
              {t(p.zh, p.en)}
            </button>
          ))}
        </div>
        <button
          type="button"
          disabled={Boolean(busyLabel)}
          onClick={() => void handleProofread()}
          className="ui-btn w-full justify-center text-[11.5px]"
        >
          <ShieldCheck className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>{t("投稿前错别字与敏感词体检", "Pre-Publish Proofread & Check")}</span>
        </button>

        {proofread && (
          <div className="space-y-2 pt-1">
            {proofread.typos.length === 0 && proofread.sensitiveFlags.length === 0 ? (
              <div className="text-[11px] text-[var(--studio-success)] flex items-center gap-1">
                <Check className="w-3.5 h-3.5" />
                <span>未检出明显错别字或敏感词风险</span>
              </div>
            ) : (
              <>
                {proofread.typos.map((tp, i) => (
                  <div key={`tp-${i}`} className="p-2 rounded bg-[var(--studio-elevated)] text-[11px] space-y-1">
                    <div className="flex items-center justify-between gap-1">
                      <span className="font-mono">
                        <span className="text-[var(--studio-danger)] line-through">{tp.original}</span> →{" "}
                        <span className="text-[var(--studio-success)] font-semibold">{tp.suggested}</span>
                      </span>
                      <button
                        type="button"
                        disabled={Boolean(busyLabel)}
                        onClick={() => void handleReplaceTypo(tp.original, tp.suggested)}
                        className="ui-btn py-0.5 px-1.5 text-[10px]"
                      >
                        一键替换
                      </button>
                    </div>
                    <div className="text-[10.5px] text-[var(--studio-text-muted)]">{tp.reason}</div>
                  </div>
                ))}
                {proofread.sensitiveFlags.map((sf, i) => (
                  <div key={`sf-${i}`} className="p-2 rounded bg-[var(--studio-elevated)] border border-[var(--studio-warn)] text-[11px] space-y-0.5">
                    <div className="flex items-center gap-1 font-semibold text-[var(--studio-warn)]">
                      <AlertTriangle className="w-3 h-3 shrink-0" />
                      <span>{sf.category} · {sf.riskLevel}</span>
                    </div>
                    <div className="text-[var(--studio-text-secondary)]">原文：「{sf.snippet}」</div>
                    <div>建议：{sf.suggestion}</div>
                  </div>
                ))}
              </>
            )}
            <div className="text-[10px] text-[var(--studio-text-muted)] leading-snug">{proofread.disclaimer}</div>
          </div>
        )}
      </div>
    </div>
  );
};
