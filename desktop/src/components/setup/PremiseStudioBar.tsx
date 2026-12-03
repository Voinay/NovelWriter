/**
 * PremiseStudioBar.tsx —— 2×2 普通人设定工坊前置辅助条（7 大爽感配方点选 + 零幻觉对标 IP 自检）。
 *
 * 解决普通创作者“空白框写不出设定”与“对标冷门短剧时 AI 瞎编”两大痛点。
 */

import React, { useEffect, useState } from "react";

import { AlertTriangle, CheckCircle2, Search, Sparkles } from "lucide-react";

import { useI18n } from "../../i18n";
import { checkReferenceIp, fetchFlavorMenu } from "../../services/studioService";

import type { FlavorMenuItem, ReferenceCheckResult } from "../../types";

interface PremiseStudioBarProps {
  selectedFlavorIds: string[];
  onToggleFlavor: (id: string, genreId?: string) => void;
  refTitle: string;
  onRefTitleChange: (val: string) => void;
  disabled: boolean;
}

export const PremiseStudioBar: React.FC<PremiseStudioBarProps> = ({
  selectedFlavorIds,
  onToggleFlavor,
  refTitle,
  onRefTitleChange,
  disabled,
}) => {
  const { t } = useI18n();
  const [menu, setMenu] = useState<FlavorMenuItem[]>([]);
  const [checking, setChecking] = useState(false);
  const [refResult, setRefResult] = useState<ReferenceCheckResult | null>(null);

  useEffect(() => {
    void fetchFlavorMenu()
      .then(({ data }) => setMenu(data))
      .catch(() => setMenu([]));
  }, []);

  const handleCheckRef = async () => {
    const clean = refTitle.trim();
    if (!clean || checking || disabled) return;
    setChecking(true);
    try {
      const { data } = await checkReferenceIp(clean);
      setRefResult(data);
    } catch {
      setRefResult(null);
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3.5 space-y-3">
      <div className="space-y-1.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>
              {t(
                "爽感口味快捷选（没灵感？点 1～2 个你爱看的味道，下面直接生成方案）",
                "Quick Flavor Tags (No idea yet? Pick 1-2 tastes below to generate story plans)",
              )}
            </span>
          </span>
          {selectedFlavorIds.length > 0 && (
            <span className="text-[11px] text-[var(--studio-accent)] font-medium">
              {t(`已选 ${selectedFlavorIds.length} 项`, `${selectedFlavorIds.length} selected`)}
            </span>
          )}
        </div>

        <div className="flex flex-wrap gap-1.5">
          {menu.map((item) => {
            const active = selectedFlavorIds.includes(item.id);
            return (
              <button
                key={item.id}
                type="button"
                disabled={disabled}
                title={item.hint}
                onClick={() => onToggleFlavor(item.id, item.genre_id)}
                className={`px-2.5 py-1 rounded-full text-xs border transition-colors cursor-pointer ${
                  active
                    ? "border-[var(--studio-accent)] bg-[var(--studio-accent)] text-white font-semibold"
                    : "border-[var(--studio-border)] bg-[var(--studio-surface)] text-[var(--studio-text-secondary)] hover:border-[var(--studio-accent)]"
                }`}
              >
                {item.label}
              </button>
            );
          })}
        </div>
      </div>

      <div className="pt-2 border-t border-[var(--studio-border)] space-y-2">
        <div className="flex flex-col sm:flex-row gap-2">
          <input
            type="text"
            value={refTitle}
            onChange={(e) => {
              onRefTitleChange(e.target.value);
              if (refResult) setRefResult(null);
            }}
            disabled={disabled}
            placeholder={t(
              "可选：想参考某部知名作品的节奏/氛围（如《诡秘之主》《盗墓笔记》）？输入书名先测 AI 是否真读过...",
              "Optional: Enter a reference title to check if AI actually knows it...",
            )}
            className="ui-input text-xs flex-1"
          />
          <button
            type="button"
            disabled={disabled || checking || !refTitle.trim()}
            onClick={() => void handleCheckRef()}
            className="ui-btn text-xs shrink-0"
          >
            <Search className="w-3.5 h-3.5" />
            <span>{checking ? t("核验中...", "Checking...") : t("检查 AI 是否真读过", "Verify Reference IP")}</span>
          </button>
        </div>

        {refResult && !refResult.known && (
          <div className="rounded-md border border-[var(--studio-warn)] bg-[var(--studio-surface)] p-2.5 text-xs text-[var(--studio-text-secondary)] flex items-start gap-2">
            <AlertTriangle className="w-4 h-4 text-[var(--studio-warn)] shrink-0 mt-0.5" />
            <div className="space-y-1">
              <div className="font-semibold text-[var(--studio-text)]">
                {t(`坦诚提示：未确证《${refResult.ref_title}》原著（拒绝瞎编）`, `Unverified IP: ${refResult.ref_title}`)}
              </div>
              <p className="m-0 leading-relaxed">{refResult.honest_reply}</p>
            </div>
          </div>
        )}

        {refResult && refResult.known && (
          <div className="rounded-md border border-[var(--studio-success)] bg-[var(--studio-surface)] p-2.5 text-xs space-y-1.5">
            <div className="flex items-center gap-1.5 font-semibold text-[var(--studio-success)]">
              <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
              <span>{t(`已核验《${refResult.ref_title}》底层爽感基因（防照搬保护已开启）`, `Verified IP DNA: ${refResult.ref_title}`)}</span>
            </div>
            {refResult.confirm_one_liner && (
              <p className="m-0 text-[var(--studio-text)]">{refResult.confirm_one_liner}</p>
            )}
            {refResult.extracted_dna && refResult.extracted_dna.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {refResult.extracted_dna.map((dna, idx) => (
                  <span key={idx} className="ui-badge ui-badge--accent text-[11px]">
                    {dna}
                  </span>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
