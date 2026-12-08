/**
 * AuditRail.tsx —— 阅读台右侧 v3.1 质检边栏（Decision 四维盲读 + Flash 穿帮审计 + 静态洁癖扫描 + 戏剧执行单）。
 *
 * 严格遵循零伪造分数原则：当 Decision 降级或缺失时，显式展示降级告警徽章而不伪造高分。
 */

import React, { useState } from "react";

import {
  AlertTriangle,
  Award,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  FileText,
  PanelRightClose,
  ShieldAlert,
  Sparkles,
  Wrench,
} from "lucide-react";

import { AuditRailAiCard } from "./AuditRailAiCard";
import { useI18n } from "../../i18n";
import { deAiPolishChapter, quickFixChapterBugs } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { ChapterFull, StoryBible } from "../../types";

interface AuditRailProps {
  chapter: ChapterFull;
  storyBible: StoryBible;
  compiledIntentSheet?: string | null;
  onCollapse?: () => void;
}

export const AuditRail: React.FC<AuditRailProps> = ({
  chapter,
  storyBible,
  compiledIntentSheet,
  onCollapse,
}) => {
  const { t } = useI18n();
  const [showIntent, setShowIntent] = useState(false);
  const [showBugs, setShowBugs] = useState(false);
  const activeSlug = useStudioStore((s) => s.activeSlug);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const handleQuickFixBugs = async () => {
    if (!activeSlug || busyLabel) return;
    setBusyLabel(`正在按穿帮清单定点修复第 ${chapter.chapterNum} 章...`);
    try {
      const { data, timestamp } = await quickFixChapterBugs(activeSlug, chapter.chapterNum);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", `第 ${chapter.chapterNum} 章穿帮已定点修复（旧版已自动备份）！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const handleQuickDeAi = async () => {
    if (!activeSlug || busyLabel) return;
    setBusyLabel(`正在一键消除第 ${chapter.chapterNum} 章套话与 AI 味（旧版自动备份）...`);
    try {
      const { data, timestamp } = await deAiPolishChapter(activeSlug, chapter.chapterNum, "deep");
      applyUpdatedDetail(data.detail, timestamp);
      pushToast(data.keptOriginal ? "info" : "success", data.summary);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const scan = chapter.readability;
  const dec = chapter.eval?.decision;
  const cont = chapter.eval?.continuity_audit;
  const highBugs = cont?.high_bugs ?? [];
  const isV31 = dec?.living_voice_and_immersion !== undefined;
  const isDegraded = !dec || dec.degraded === true;

  const voiceScore = dec?.living_voice_and_immersion ?? dec?.effortless_immersion;
  const logicScore = dec?.unpredictability_and_logic ?? dec?.charm_humor_and_payoff;
  const hookScore = dec?.page_turner_hook_pull;
  const riskProb = dec?.formulaic_or_loredump_risk ?? dec?.synopsis_summary_feel;
  const actionExcessTotal = Object.values(scan.actionTicExcess ?? {}).reduce((a, b) => a + b, 0);
  const jargonTotal = scan.wikiLectureCount + scan.camJargonCount + scan.strayEnglishWords.length;
  const spoilerTotal = (scan.spoilerHits?.length ?? 0) + (scan.openingPrematureTerms?.length ?? 0);

  const pendingReasons: string[] = [];
  if (highBugs.length > 0) pendingReasons.push(`章内高危穿帮 ${highBugs.length} 处`);
  if (scan.aiSlopCount > 0) pendingReasons.push(`AI 八股套话命中 ${scan.aiSlopCount} 处`);
  if ((scan.negationPivotCount ?? 0) > 1) pendingReasons.push(`“不是…而是…”否定转折 ${scan.negationPivotCount} 处（建议 ≤ 1）`);
  if ((scan.announcerLineCount ?? 0) > 1) pendingReasons.push(`报幕式单行句 ${scan.announcerLineCount} 处（建议 ≤ 1）`);
  if ((scan.mindMouthTicCount ?? 0) > 1) pendingReasons.push(`“心里…嘴上…”口癖 ${scan.mindMouthTicCount} 处（建议 ≤ 1）`);
  if (actionExcessTotal > 0) pendingReasons.push(`微动作复读超频 ${actionExcessTotal} 处`);
  if (jargonTotal > 0) pendingReasons.push(`说明书/镜头词/散落英文 ${jargonTotal} 处`);
  if (spoilerTotal > 0) pendingReasons.push(`越界剧透/过早专有名词 ${spoilerTotal} 处`);
  if (!scan.allClean && pendingReasons.length === 0) {
    pendingReasons.push(...(scan.aiRiskHints?.slice(0, 2) ?? ["存在轻微 AI 句式/结尾预告痕"]));
  }
  const allPassed = scan.allClean && highBugs.length === 0;

  return (
    <aside className="w-72 shrink-0 border-l border-[var(--studio-border)] bg-[var(--studio-sidebar)] flex flex-col min-h-0">
      <div className="px-3.5 py-2.5 border-b border-[var(--studio-border)] flex items-center justify-between gap-2 shrink-0">
        <span className="text-xs font-semibold text-[var(--studio-text-secondary)]">
          {t("审读与质检卡片", "Audit & Craft Cards")}
        </span>
        {onCollapse && (
          <button
            type="button"
            onClick={onCollapse}
            className="ui-btn ui-btn--ghost p-1"
            title={t("收起右侧卡片栏以增大阅读区域", "Collapse audit cards rail")}
            aria-label={t("收起右侧卡片栏", "Collapse audit cards rail")}
          >
            <PanelRightClose className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      <div className="flex-1 ui-scroll p-3.5 space-y-3.5">
        <div className="ui-card p-3 space-y-2.5">
        <div className="flex items-center justify-between gap-1.5">
          <span className="text-xs font-semibold flex items-center gap-1.5">
            <Award className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>主编盲读质检</span>
          </span>
          <span className={`ui-badge ${allPassed ? "ui-badge--success" : "ui-badge--warn"}`}>
            {allPassed ? "双审绿标" : `待微调 (${pendingReasons.length})`}
          </span>
        </div>

        <p className="m-0 text-[11px] text-[var(--studio-text-muted)] leading-snug">
          综合「主编盲读打分 + 穿帮审计 + 静态洁癖」判定本章是否达到直接连载标准。
        </p>

        {!allPassed && (
          <div className="rounded-lg p-2.5 bg-[var(--studio-elevated)] border border-[var(--studio-warn)] space-y-2 text-[11px]">
            <div className="font-semibold text-[var(--studio-warn)]">触发「待微调」的原因：</div>
            <ul className="m-0 pl-4 space-y-0.5 text-[var(--studio-text-secondary)] list-disc">
              {pendingReasons.map((r, idx) => (
                <li key={idx}>{r}</li>
              ))}
            </ul>
            <div className="flex flex-col gap-1.5 pt-1">
              {highBugs.length > 0 && (
                <button
                  type="button"
                  disabled={Boolean(busyLabel)}
                  onClick={() => void handleQuickFixBugs()}
                  className="ui-btn ui-btn--primary w-full justify-center text-[11px] py-1"
                >
                  <Wrench className="w-3 h-3" />
                  <span>⚡ 一键定点修复 {highBugs.length} 处穿帮</span>
                </button>
              )}
              {!scan.allClean && (
                <button
                  type="button"
                  disabled={Boolean(busyLabel)}
                  onClick={() => void handleQuickDeAi()}
                  className="ui-btn ui-btn--primary w-full justify-center text-[11px] py-1"
                >
                  <Sparkles className="w-3 h-3" />
                  <span>✨ 一键消除套话与 AI 味（自动备份）</span>
                </button>
              )}
            </div>
          </div>
        )}

        {isDegraded ? (
          <div className="rounded p-2 bg-[var(--studio-elevated)] border border-[var(--studio-border)] text-[11px] text-[var(--studio-text-secondary)] flex items-start gap-1.5">
            <AlertTriangle className="w-3.5 h-3.5 text-[var(--studio-warn)] shrink-0 mt-0.5" />
            <span>未启用独立概率评分模型（不伪造分数），当前由穿帮审计与静态洁癖把关；可在右上角设置中按需配置 ⑤ 概率门控模型。</span>
          </div>
        ) : (
          <>
            <div className="grid grid-cols-2 gap-2 text-xs">
              <div className="p-2 rounded bg-[var(--studio-elevated)]">
                <div className="text-[var(--studio-text-muted)]">{isV31 ? "活人声音/代入" : "丝滑代入感"}</div>
                <div className="text-sm font-bold mt-0.5">{(voiceScore ?? 0).toFixed(2)} / 3.0</div>
              </div>
              <div className="p-2 rounded bg-[var(--studio-elevated)]">
                <div className="text-[var(--studio-text-muted)]">{isV31 ? "反套路/逻辑" : "鲜活与爽感"}</div>
                <div className="text-sm font-bold mt-0.5">{(logicScore ?? 0).toFixed(2)} / 3.0</div>
              </div>
              {hookScore !== undefined && (
                <div className="p-2 rounded bg-[var(--studio-elevated)]">
                  <div className="text-[var(--studio-text-muted)]">章末钩子拉力</div>
                  <div className="text-sm font-bold mt-0.5">{hookScore.toFixed(2)} / 3.0</div>
                </div>
              )}
              {dec?.composite !== undefined && (
                <div className="p-2 rounded bg-[var(--studio-elevated)]">
                  <div className="text-[var(--studio-text-muted)]">v3.1 综合分</div>
                  <div className="text-sm font-bold mt-0.5">{dec.composite.toFixed(2)}</div>
                </div>
              )}
            </div>

            {riskProb !== undefined && (
              <div className="text-[11.5px] text-[var(--studio-text-secondary)] flex items-center justify-between">
                <span>{isV31 ? "制式味/设定灌水风险" : "AI 梗概流水账感"}</span>
                <span className="font-mono font-semibold">{(riskProb * 100).toFixed(1)}%</span>
              </div>
            )}
          </>
        )}
      </div>

      {cont && (
        <div className="ui-card p-3 space-y-2 text-xs">
          <button
            type="button"
            onClick={() => setShowBugs((v) => !v)}
            className="w-full flex items-center justify-between font-semibold bg-transparent border-0 p-0 cursor-pointer text-[var(--studio-text)]"
          >
            <span>Flash 章内穿帮审计</span>
            <span className={`ui-badge ${highBugs.length === 0 ? "ui-badge--success" : "ui-badge--warn"}`}>
              {highBugs.length === 0 ? "0 高危穿帮" : `${highBugs.length} 处高危`}
            </span>
          </button>
          {highBugs.length > 0 && (
            <button
              type="button"
              disabled={Boolean(busyLabel)}
              onClick={() => void handleQuickFixBugs()}
              className="ui-btn ui-btn--primary w-full justify-center text-[11.5px]"
            >
              <Wrench className="w-3.5 h-3.5" />
              <span>⚡ 一键按穿帮清单定点修复</span>
            </button>
          )}
          {highBugs.length > 0 && showBugs && (
            <div className="space-y-1.5 pt-1 border-t border-[var(--studio-border)]">
              {highBugs.map((bug, idx) => (
                <div key={idx} className="p-2 rounded bg-[var(--studio-elevated)] text-[11px] space-y-0.5">
                  <div className="font-semibold text-[var(--studio-warn)]">{bug.category || "连续性穿帮"}</div>
                  {bug.quote_or_loc && <div className="text-[var(--studio-text-secondary)]">位置：{bug.quote_or_loc}</div>}
                  {bug.fix_suggestion && <div className="text-[var(--studio-text)]">建议：{bug.fix_suggestion}</div>}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      <AuditRailAiCard chapter={chapter} />

      <div className="ui-card p-3 space-y-2 text-xs">
        <div className="font-semibold">v3.1 静态洁癖扫描明细</div>
        <div className="space-y-1 text-[var(--studio-text-secondary)]">
          <div className="flex justify-between">
            <span>本章净字数 / 段落</span>
            <span>{scan.charCount} 字 / {scan.paragraphCount} 段</span>
          </div>
          <div className="flex justify-between">
            <span>句长起伏标准差</span>
            <span>{scan.sentenceLenStd} 字</span>
          </div>
          <div className="flex justify-between">
            <span>AI 八股套话命中</span>
            <span className={scan.aiSlopCount === 0 ? "text-[var(--studio-success)]" : "text-[var(--studio-danger)]"}>
              {scan.aiSlopCount} 处
            </span>
          </div>
          <div className="flex justify-between">
            <span>否定转折（≤1） / 报幕行（≤1）</span>
            <span>{scan.negationPivotCount ?? 0} / {scan.announcerLineCount ?? 0}</span>
          </div>
          <div className="flex justify-between">
            <span>心里嘴上（≤1） / 微动作超频</span>
            <span>{scan.mindMouthTicCount ?? 0} / {actionExcessTotal}</span>
          </div>
          <div className="flex justify-between">
            <span>说明书 / 镜头词 / 散落英文</span>
            <span>{scan.wikiLectureCount + scan.camJargonCount + scan.strayEnglishWords.length} 处</span>
          </div>
        </div>

        {!scan.allClean ? (
          <div className="pt-1.5 border-t border-[var(--studio-border)] text-[11px] text-[var(--studio-warn)] flex items-start gap-1.5">
            <ShieldAlert className="w-3.5 h-3.5 shrink-0 mt-0.5" />
            <span>可在上方点击「编辑与 AI 精修」一键消除残留套话或微动作复读。</span>
          </div>
        ) : (
          <div className="pt-1.5 border-t border-[var(--studio-border)] text-[11px] text-[var(--studio-success)] flex items-center gap-1.5">
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            <span>全章零套话、零报幕、零越界剧透</span>
          </div>
        )}
      </div>

      {storyBible.show_dont_tell_playbook && storyBible.show_dont_tell_playbook.length > 0 && (
        <div className="ui-card p-3 space-y-2 text-xs">
          <div className="font-semibold">只演不讲纪律卡</div>
          <div className="space-y-2">
            {storyBible.show_dont_tell_playbook.slice(0, 3).map((rule, i) => (
              <div key={i} className="p-2 rounded bg-[var(--studio-elevated)] space-y-0.5">
                <div className="font-medium text-[var(--studio-accent)]">{rule.rule_name}</div>
                <div className="text-[11px] text-[var(--studio-text-secondary)]">演法：{rule.must_act_out_as}</div>
              </div>
            ))}
          </div>
        </div>
      )}

      {compiledIntentSheet && (
        <div className="ui-card p-3 text-xs">
          <button
            type="button"
            onClick={() => setShowIntent((v) => !v)}
            className="w-full flex items-center justify-between font-semibold bg-transparent border-0 p-0 cursor-pointer text-[var(--studio-text)]"
          >
            <span className="inline-flex items-center gap-1.5">
              <FileText className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>0+5 步戏剧执行单</span>
            </span>
            {showIntent ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
          </button>
          {showIntent && (
            <pre className="mt-2 whitespace-pre-wrap font-sans text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)] max-h-64 ui-scroll">
              {compiledIntentSheet}
            </pre>
          )}
        </div>
      )}
      </div>
    </aside>
  );
};
