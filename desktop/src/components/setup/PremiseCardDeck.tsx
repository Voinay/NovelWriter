/**
 * PremiseCardDeck.tsx —— 2×2 设定工坊四象限诊断与 3 档防坍塌设定卡拍板台。
 *
 * 展示完整度×俗套度智能分流象限、3 档带 150 字开篇实景切片的设定卡，
 * 支持“换一批（跨界种子排重）”、跨卡混搭补充与选定后静默 5 毒刺红队排雷直出正文。
 */

import React, { useMemo, useState } from "react";

import { AlertTriangle, Check, RefreshCw, ShieldCheck, Sparkles, Wand2 } from "lucide-react";

import { useI18n } from "../../i18n";

import type { PremiseCard, PremiseSession } from "../../types";

const QUADRANT_META: Record<string, { label: string; desc: string; badge: string }> = {
  Q1_VAGUE_GENERATE: {
    label: "灵感拓展模式",
    desc: "根据你的简短想法，已生成 3 套机制完全不同的候选故事方案（附开篇试读）",
    badge: "ui-badge--accent",
  },
  Q2_CLICHE_MUTATE: {
    label: "防撞车升级模式",
    desc: "保留你喜欢的经典爽点：方案 A 稳妥精修 / 方案 B 微创新升级 / 方案 C 彻底反套路",
    badge: "ui-badge--warn",
  },
  Q3_SHARP_SPARK_EXPAND: {
    label: "原创脑洞多风味展开",
    desc: "锁死你的原创亮点，分别展开轻喜 / 悬疑 / 暗黑规则 3 种切入风格",
    badge: "ui-badge--success",
  },
  Q4_PRESERVE_ORIGINAL: {
    label: "成熟原稿直通保护",
    desc: "你的设定已经非常丰满且原创度极高，默认 100% 保留原味直接开写，绝不乱改",
    badge: "ui-badge--success",
  },
};

interface PremiseCardDeckProps {
  session: PremiseSession;
  disabled: boolean;
  onRefreshCards: (feedback: string) => void;
  onConfirmAndWrite: (selectedTier: string, mixNote: string, numChapters: number) => void;
}

export const PremiseCardDeck: React.FC<PremiseCardDeckProps> = ({
  session,
  disabled,
  onRefreshCards,
  onConfirmAndWrite,
}) => {
  const { t } = useI18n();
  const cards: PremiseCard[] = useMemo(
    () => session.cards_pack?.cards ?? [],
    [session.cards_pack],
  );
  const defaultTier = useMemo(() => {
    const rec = cards.find((c) => c.recommended);
    return rec?.tier ?? cards[1]?.tier ?? cards[0]?.tier ?? "B";
  }, [cards]);

  const [selectedTier, setSelectedTier] = useState<string>(defaultTier);
  const [mixNote, setMixNote] = useState("");
  const [numChapters, setNumChapters] = useState(3);

  const route = session.route;
  const qKey = route?.quadrant ?? "Q1_VAGUE_GENERATE";
  const qMeta = QUADRANT_META[qKey] ?? QUADRANT_META.Q1_VAGUE_GENERATE;
  const activeTier = cards.some((c) => c.tier === selectedTier) ? selectedTier : defaultTier;

  return (
    <div className="ui-card p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--studio-border)] pb-3">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <Sparkles className="w-4 h-4 text-[var(--studio-accent)]" />
            <span className="font-bold text-sm">
              {t("故事方案工坊 · 3 选 1 拍板台", "Story Plans · Pick 1 of 3")}
            </span>
            <span className={`ui-badge ${qMeta.badge}`}>{qMeta.label}</span>
            {route?.degraded && (
              <span className="ui-badge ui-badge--warn inline-flex items-center gap-1">
                <AlertTriangle className="w-3 h-3" /> 快速规则分流
              </span>
            )}
          </div>
          <p className="m-0 text-xs text-[var(--studio-text-secondary)]">{qMeta.desc}</p>
        </div>

        {route && (
          <div className="flex items-center gap-3 text-[11px] font-mono text-[var(--studio-text-muted)]">
            <span>完整度 {route.completeness.toFixed(2)}</span>
            <span>俗套风险 {(route.cliche_mass_market_prob * 100).toFixed(0)}%</span>
            <span>火花 {route.distinctive_spark_score.toFixed(2)}</span>
          </div>
        )}
      </div>

      {session.status === "PRESERVE_READY" || cards.length === 0 ? (
        <div className="rounded-lg border border-[var(--studio-success)] bg-[var(--studio-elevated)] p-4 space-y-3">
          <div className="flex items-center gap-2 text-sm font-semibold text-[var(--studio-success)]">
            <ShieldCheck className="w-4 h-4" />
            <span>{t("已锁定高原创成熟原稿，绝不胡乱魔改！", "High-originality manuscript locked for direct writing!")}</span>
          </div>
          <p className="m-0 text-xs leading-relaxed text-[var(--studio-text-secondary)]">
            {t(
              "系统判定你的输入已具备清晰人物、规则与高原创火花，建议直接进入 v3.1 故事圣经与防剧透主笔管线；如果你想看看 3 档跨界变体，也可点右侧强行抽卡。",
              "Your premise already has strong originality and concrete detail. Proceed directly to v3.1 drafting or force-generate 3 variant cards.",
            )}
          </p>
          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <button type="button" disabled={disabled} onClick={() => onRefreshCards(mixNote.trim())} className="ui-btn text-xs">
              <RefreshCw className="w-3.5 h-3.5" />
              <span>{t("我仍想看 3 套备选方案", "Still Show 3 Variant Plans")}</span>
            </button>
            <div className="flex items-center gap-2">
              <select value={numChapters} onChange={(e) => setNumChapters(Number(e.target.value))} className="ui-select w-32 text-xs">
                <option value={1}>直出 1 章</option>
                <option value={3}>直出 3 章</option>
                <option value={5}>直出 5 章</option>
                <option value={10}>整季 10 章</option>
              </select>
              <button
                type="button"
                disabled={disabled}
                onClick={() => onConfirmAndWrite("ORIGINAL", mixNote, numChapters)}
                className="ui-btn ui-btn--primary text-xs"
              >
                <Check className="w-3.5 h-3.5" />
                <span>{t("100% 保留原味直接开写", "Keep Original & Write")}</span>
              </button>
            </div>
          </div>
        </div>
      ) : (
        <>
          {session.cards_pack?.friendly_opening_note && (
            <div className="text-xs leading-relaxed px-3 py-2 rounded bg-[var(--studio-elevated)] text-[var(--studio-text-secondary)]">
              <strong className="text-[var(--studio-text)]">总编拆解：</strong>
              {session.cards_pack.friendly_opening_note}
            </div>
          )}

          <div className="grid grid-cols-1 gap-3">
            {cards.map((card) => {
              const selected = activeTier === card.tier;
              return (
                <button
                  key={card.tier}
                  type="button"
                  onClick={() => setSelectedTier(card.tier)}
                  className={`w-full text-left p-4 ui-card ui-card--interactive space-y-2.5 ${
                    selected ? "ui-card--selected" : ""
                  }`}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="ui-badge ui-badge--accent font-semibold">{card.tier_label || card.tier}</span>
                      <span className="font-bold text-sm text-[var(--studio-text)]">《{card.working_title}》</span>
                      {card.engine_dna && (
                        <span className="ui-badge text-[10.5px] font-mono">{card.engine_dna}</span>
                      )}
                    </div>
                    {card.recommended && <span className="ui-badge ui-badge--success">主编首推</span>}
                  </div>

                  <p className="m-0 text-xs font-medium text-[var(--studio-accent)]">{card.one_line_irony}</p>

                  <div className="grid grid-cols-1 md:grid-cols-3 gap-2 text-[11.5px] text-[var(--studio-text-secondary)]">
                    <div className="p-2 rounded bg-[var(--studio-elevated)]">
                      <div className="font-semibold text-[var(--studio-text)] mb-0.5">主角职业与处境</div>
                      <div>{card.protagonist_job_and_plight}</div>
                    </div>
                    <div className="p-2 rounded bg-[var(--studio-elevated)]">
                      <div className="font-semibold text-[var(--studio-text)] mb-0.5">带牙齿与死角的规则</div>
                      <div>{card.rule_teeth_and_loophole}</div>
                    </div>
                    <div className="p-2 rounded bg-[var(--studio-elevated)]">
                      <div className="font-semibold text-[var(--studio-text)] mb-0.5">冰山底牌（前3章禁说破）</div>
                      <div>{card.iceberg_secret_do_not_dump_early}</div>
                    </div>
                  </div>

                  <div className="rounded border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-1">
                    <div className="text-[11px] font-semibold text-[var(--studio-text-muted)]">
                      第 1 章开篇 150 字实景切片（直观试读文风）
                    </div>
                    <p className="m-0 text-xs leading-relaxed text-[var(--studio-text)] whitespace-pre-wrap">
                      {card.opening_150_scene_slice}
                    </p>
                  </div>

                  {card.future_3_distinct_cases && card.future_3_distinct_cases.length > 0 && (
                    <div className="text-[11px] text-[var(--studio-text-muted)]">
                      后续 3 个独立单元：{card.future_3_distinct_cases.join(" ｜ ")}
                    </div>
                  )}
                </button>
              );
            })}
          </div>

          <div className="pt-2 border-t border-[var(--studio-border)] flex flex-col gap-2">
            <label className="text-[11.5px] font-medium text-[var(--studio-text-secondary)]">
              {t(
                "想换一批或微调？可选告诉 AI 你的想法（换一批时会自动继承你原来的设定，不用重输）：",
                "Want to refresh or tweak? Optional note for AI (your original idea is preserved automatically):",
              )}
            </label>
            <input
              type="text"
              value={mixNote}
              onChange={(e) => setMixNote(e.target.value)}
              disabled={disabled}
              placeholder={t(
                "换一批可填不满之处，如“上一批太沉重，想要更搞笑/换成古玩行当”；直接开写可填混搭要求，如“方案 B 的职业 + 方案 C 的规则”",
                "For refresh: e.g. 'too dark, make it funnier'; For writing: e.g. 'Plan B job + Plan C twist'",
              )}
              className="ui-input text-xs"
            />
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                disabled={disabled}
                onClick={() => {
                  const fb = mixNote.trim();
                  setMixNote("");
                  onRefreshCards(fb);
                }}
                className="ui-btn text-xs"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                <span>
                  {mixNote.trim()
                    ? t(`按意见换一批（第 ${(session.batch_no ?? 1) + 1} 批）`, `Refresh with Feedback (Batch ${(session.batch_no ?? 1) + 1})`)
                    : t(`换一批全新方案（第 ${(session.batch_no ?? 1) + 1} 批）`, `Refresh Fresh Plans (Batch ${(session.batch_no ?? 1) + 1})`)}
                </span>
              </button>

              <div className="flex items-center gap-2">
                <select value={numChapters} onChange={(e) => setNumChapters(Number(e.target.value))} className="ui-select w-32 text-xs">
                  <option value={1}>连写 1 章</option>
                  <option value={3}>连写 3 章</option>
                  <option value={5}>连写 5 章</option>
                  <option value={10}>整季 10 章</option>
                </select>
                <button
                  type="button"
                  disabled={disabled}
                  onClick={() => onConfirmAndWrite(activeTier, mixNote, numChapters)}
                  className="ui-btn ui-btn--primary text-xs"
                >
                  <Wand2 className="w-3.5 h-3.5" />
                  <span>{t("选定此方案 · 自动排雷并开写", "Confirm · Auto-Check & Write")}</span>
                </button>
              </div>
            </div>
          </div>
        </>
      )}
    </div>
  );
};
