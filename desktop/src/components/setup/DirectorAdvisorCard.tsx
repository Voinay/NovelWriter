/**
 * DirectorAdvisorCard.tsx —— 「AI 导演定调 & Skills 智能推荐」卡片组件。
 *
 * 把全部可用 Skills 的详细描述与方法论资料交由 LLM 审阅，先为用户推荐叙事骨架、开篇入戏法、
 * 读者零门槛落地计划、建议完结章数与 3~5 个最匹配的 Skills（附人话理由），再由用户一键采纳或增删微调。
 */

import React, { useState } from "react";

import { Check, Loader2, Sparkles } from "lucide-react";

import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile, DirectorRecommendation } from "../../types";

const ENDING_LABELS: Record<string, string> = {
  ongoing: "无限连载",
  season_stinger: "告一段落 · 美剧式季终彩蛋",
  season_warm: "告一段落 · 温情开放收束",
  final_ending: "彻底大结局（100% 收完）",
};

interface DirectorAdvisorCardProps {
  rawIdea: string;
  profile: CreationProfile;
  flavorIds: string[];
  selectedSkillIds: string[];
  onApplySkills: (ids: string[]) => void;
  onApplyProfile?: (next: CreationProfile) => void;
  disabled?: boolean;
}

export const DirectorAdvisorCard: React.FC<DirectorAdvisorCardProps> = ({
  rawIdea,
  profile,
  flavorIds,
  selectedSkillIds,
  onApplySkills,
  onApplyProfile,
  disabled,
}) => {
  const { t } = useI18n();
  const pushToast = useStudioStore((s) => s.pushToast);
  const [loading, setLoading] = useState(false);
  const [rec, setRec] = useState<DirectorRecommendation | null>(profile.directorPlan ?? null);

  const handleRecommend = async () => {
    const trimmed = rawIdea.trim();
    if (!trimmed && profile.genreId === "auto" && flavorIds.length === 0) {
      pushToast("error", t("请先写两句故事脑洞或选一个题材，AI 导演才能精准定调和推荐 Skills。", "Please enter a brief story idea or pick a genre first."));
      return;
    }
    setLoading(true);
    try {
      const ideaText = trimmed || `题材：${profile.genreLabel}；风味：${flavorIds.join("、")}`;
      const data = await skillsService.recommendDirectorSetup(ideaText, profile, flavorIds);
      setRec(data);
      pushToast("success", t(`AI 导演已完成定调，并精选了 ${data.recommendedSkills.length} 个创作 Skills！`, `AI Director curated ${data.recommendedSkills.length} skills!`));
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const handleAdoptAll = () => {
    if (!rec) return;
    const recIds = rec.recommendedSkills.map((s) => s.id);
    onApplySkills(recIds);
    if (onApplyProfile) {
      onApplyProfile({
        ...profile,
        genreId: profile.genreId === "auto" ? rec.recommendedGenreId : profile.genreId,
        genreLabel: profile.genreId === "auto" ? rec.recommendedGenreLabel : profile.genreLabel,
        subFlavors: rec.recommendedSubFlavors.length > 0 ? rec.recommendedSubFlavors : profile.subFlavors,
        endingMode: rec.suggestedEndingMode,
        plannedTotalChapters: rec.suggestedEndingMode === "ongoing" ? 0 : rec.suggestedTotalChapters,
        directorPlan: rec,
      });
    }
    pushToast("success", t("已采纳 AI 导演定调方案并勾选推荐 Skills（下方仍可随时增删）", "Adopted AI Director plan & skills"));
  };

  const toggleSingleRec = (id: string) => {
    const next = selectedSkillIds.includes(id)
      ? selectedSkillIds.filter((x) => x !== id)
      : [...selectedSkillIds, id];
    onApplySkills(next);
  };

  return (
    <div className="rounded-md border border-[var(--studio-accent)]/35 bg-[var(--studio-surface)] p-2.5 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-[11.5px] font-semibold flex items-center gap-1.5 text-[var(--studio-accent)]">
          <Sparkles className="w-3.5 h-3.5 shrink-0" />
          <span>{t("AI 导演定调 & 智能推荐 Skills（由 LLM 阅读灵感与全部 Skills 资料后推荐）", "AI Director & Smart Skill Recommender")}</span>
        </div>
        <button
          type="button"
          disabled={disabled || loading}
          onClick={() => void handleRecommend()}
          className="ui-btn ui-btn--primary py-1 px-2.5 text-[11px]"
        >
          {loading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Sparkles className="w-3 h-3" />}
          <span>{loading ? t("AI 导演分析中...", "Analyzing...") : rec ? t("重新定调推荐", "Re-Analyze") : t("让 AI 导演先定调并推荐", "Ask AI Director")}</span>
        </button>
      </div>

      {rec && (
        <div className="space-y-2 pt-1 border-t border-[var(--studio-border)] text-[11px]">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-[var(--studio-text-secondary)]">
            <div><strong className="text-[var(--studio-text-primary)]">{t("叙事骨架：", "Framework: ")}</strong>{rec.narrativeFrameworkLabel}</div>
            <div><strong className="text-[var(--studio-text-primary)]">{t("开篇入戏：", "Opening: ")}</strong>{rec.openingStrategyLabel}</div>
            <div><strong className="text-[var(--studio-text-primary)]">{t("建议完结：", "Ending: ")}</strong>{ENDING_LABELS[rec.suggestedEndingMode] ?? rec.suggestedEndingMode}{rec.suggestedTotalChapters > 0 ? `（约 ${rec.suggestedTotalChapters} 章）` : ""}</div>
            <div><strong className="text-[var(--studio-text-primary)]">{t("定调建议：", "Tone: ")}</strong>{rec.toneSummary}</div>
          </div>

          <div className="rounded bg-[var(--studio-elevated)] p-2 space-y-1 text-[var(--studio-text-secondary)]">
            <div><strong className="text-[var(--studio-text-primary)]">{t("零门槛落地：", "Onboarding: ")}</strong>{rec.readerOnboardingPlan}</div>
            <div><strong className="text-[var(--studio-text-primary)]">{t("阻力与反转：", "Conflict/Twist: ")}</strong>{rec.coreConflictAndTwistSeed}</div>
          </div>

          <div className="space-y-1">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-[var(--studio-text-primary)]">
                {t(`精选推荐 ${rec.recommendedSkills.length} 个 Skills（可点击单独增删）：`, `Recommended ${rec.recommendedSkills.length} Skills:`)}
              </span>
              <button type="button" onClick={handleAdoptAll} className="ui-btn ui-btn--primary py-0.5 px-2 text-[11px]">
                <Check className="w-3 h-3" /> {t("一键采纳方案与推荐 Skills", "Adopt All")}
              </button>
            </div>
            <div className="grid grid-cols-1 gap-1">
              {rec.recommendedSkills.map((sk) => {
                const picked = selectedSkillIds.includes(sk.id);
                return (
                  <button
                    key={sk.id}
                    type="button"
                    onClick={() => toggleSingleRec(sk.id)}
                    className={`text-left rounded border px-2 py-1 flex items-start gap-2 transition-colors cursor-pointer ${
                      picked
                        ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/10"
                        : "border-[var(--studio-border)] bg-[var(--studio-elevated)] opacity-80"
                    }`}
                  >
                    <span className="mt-0.5 shrink-0">{picked ? <Check className="w-3 h-3 text-[var(--studio-accent)]" /> : <span className="inline-block w-3 h-3 rounded-sm border border-[var(--studio-border)]" />}</span>
                    <span>
                      <strong className="text-[var(--studio-text-primary)]">{sk.name}</strong>
                      <span className="text-[var(--studio-text-muted)]"> — {sk.reason}</span>
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
