/**
 * GenreOrientationPicker.tsx —— 新建作品「出海目标语种 + 11大题材 + AI视觉/真人细腻导向」正交选择器。
 *
 * 核心设计：
 * 1. 作品输出语种（`contentLanguage`：简中/繁中/英/日/韩/西/德）与软件界面语言完全独立；
 * 2. 创作者可用中文或英文输入脑洞，引擎直接用地道商业目标母语写出小说、剧本与歌词。
 */

import React, { useState } from "react";

import { Globe2, SlidersHorizontal, Sparkles, Users } from "lucide-react";

import { useI18n } from "../../i18n";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile, GenrePreset } from "../../types";

interface GenreOrientationPickerProps {
  genres: GenrePreset[];
  profile: CreationProfile;
  onChange: (next: CreationProfile) => void;
}

export const GenreOrientationPicker: React.FC<GenreOrientationPickerProps> = ({
  genres,
  profile,
  onChange,
}) => {
  const contentLanguages = useStudioStore((s) => s.contentLanguages);
  const { isEn, t, genreDisplay } = useI18n();
  const [showAdvanced, setShowAdvanced] = useState(false);

  const selectedGenre = genres.find((g) => g.id === profile.genreId);
  const recommended = selectedGenre?.recommendedOrientation ?? "human_novel";

  const handleSelectGenre = (g: GenrePreset) => {
    const isAiRec = g.recommendedOrientation === "ai_visual";
    onChange({
      ...profile,
      genreId: g.id,
      genreLabel: g.label,
      orientation: g.recommendedOrientation,
      targetChapterWords: isAiRec ? 2300 : 3000,
      pacingDensity: isAiRec ? "fast" : "balanced",
    });
  };

  const handleSelectOrientation = (ori: "ai_visual" | "human_novel") => {
    onChange({
      ...profile,
      orientation: ori,
      targetChapterWords: ori === "ai_visual" ? 2300 : 3000,
      pacingDensity: ori === "ai_visual" ? "fast" : "balanced",
    });
  };

  return (
    <div className="space-y-4">
      {/* 出海目标创作语种选择 */}
      <div className="p-3.5 rounded-lg bg-[var(--studio-elevated)] space-y-2 border border-[var(--studio-border)]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="text-xs font-bold flex items-center gap-1.5 text-[var(--studio-accent)]">
            <Globe2 className="w-4 h-4" />
            <span>
              {t(
                "🌍 作品创作与出海目标语言（小说正文、剧本台词与主题曲将使用该母语生成）",
                "🌍 Target Novel & Script Output Language (Overseas Edition)",
              )}
            </span>
          </label>
          <select
            value={profile.contentLanguage ?? "zh-CN"}
            onChange={(e) => onChange({ ...profile, contentLanguage: e.target.value })}
            className="ui-select text-xs font-semibold w-72"
          >
            {contentLanguages.map((lang) => (
              <option key={lang.code} value={lang.code}>
                {isEn ? lang.labelEn : lang.labelZh}
              </option>
            ))}
          </select>
        </div>
        <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
          {t(
            "提示：即使目标选为英语/日语/韩语/西语/德语，你依然可以直接用中文或英文写下方的故事脑洞与导演口令，引擎会自动按当地母语商业习惯创作，绝无机翻腔。",
            "Tip: You can write your story spark & director prompts in Chinese or English—the engine writes idiomatic native target-language chapters, scripts, and dialogue.",
          )}
        </p>
      </div>

      <div className="space-y-2">
        <div className="text-xs font-semibold text-[var(--studio-text-secondary)]">
          {t(
            "第一步：选择故事题材大类（全部平级开放，也可在右侧自定义）",
            "Step 1: Choose Story Genre (All genres unlocked, or customize)",
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          {genres.map((g) => {
            const active = profile.genreId === g.id;
            return (
              <button
                key={g.id}
                type="button"
                onClick={() => handleSelectGenre(g)}
                className={`ui-btn text-xs ${active ? "ui-btn--primary" : ""}`}
                title={g.summary}
              >
                <span>{genreDisplay(g.id, g.label)}</span>
              </button>
            );
          })}
          <button
            type="button"
            onClick={() => onChange({ ...profile, genreId: "custom", genreLabel: "" })}
            className={`ui-btn text-xs ${profile.genreId === "custom" ? "ui-btn--primary" : ""}`}
          >
            <span>{t("✏️ 自定义题材", "✏️ Custom Genre")}</span>
          </button>
        </div>

        {profile.genreId === "custom" && (
          <input
            value={profile.genreLabel}
            onChange={(e) => onChange({ ...profile, genreLabel: e.target.value })}
            placeholder={t(
              "输入自定义复合题材，如：狼人豪门契约 / 赛博修真",
              "Enter custom genre, e.g. Werewolf Billionaire Romance / Cyber Fantasy",
            )}
            className="ui-input text-xs mt-1.5"
          />
        )}
      </div>

      <div className="space-y-2">
        <div className="text-xs font-semibold text-[var(--studio-text-secondary)]">
          {t(
            "第二步：选择叙事与呈现导向（已按题材标出推荐项，但两边完全自由可切！）",
            "Step 2: Choose Narrative & Visual Orientation (Recommended badge shown, freely switchable)",
          )}
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <button
            type="button"
            onClick={() => handleSelectOrientation("ai_visual")}
            className={`text-left p-4 ui-card ui-card--interactive ${
              profile.orientation === "ai_visual" ? "ui-card--selected" : ""
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="font-bold text-sm flex items-center gap-1.5">
                <Sparkles className="w-4 h-4 text-[var(--studio-accent)]" />
                <span>{t("🌌 AI 视觉奇观导向", "🌌 AI Visual Spectacle")}</span>
              </span>
              {recommended === "ai_visual" && (
                <span className="ui-badge ui-badge--success">{t("推荐", "Recommended")}</span>
              )}
            </div>
            <p className="m-0 mt-2 text-xs leading-relaxed text-[var(--studio-text-secondary)]">
              {t(
                "突出快速密集转折、宏大空间奇观、异兽/生物/法器道具的具象外观细节与利落动作交锋，弱化慢热内耗。",
                "Emphasizes fast plot twists, grand visual spectacle, vivid creature/prop details, and crisp kinetic action.",
              )}
            </p>
          </button>

          <button
            type="button"
            onClick={() => handleSelectOrientation("human_novel")}
            className={`text-left p-4 ui-card ui-card--interactive ${
              profile.orientation === "human_novel" ? "ui-card--selected" : ""
            }`}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="font-bold text-sm flex items-center gap-1.5">
                <Users className="w-4 h-4 text-[var(--studio-accent)]" />
                <span>{t("🎭 真人细腻小说导向", "🎭 Character & Live-Action Nuance")}</span>
              </span>
              {recommended === "human_novel" && (
                <span className="ui-badge ui-badge--success">{t("推荐", "Recommended")}</span>
              )}
            </div>
            <p className="m-0 mt-2 text-xs leading-relaxed text-[var(--studio-text-secondary)]">
              {t(
                "突出人物细腻弧光、生活烟火气与利益算账、潜台词机锋及心理拉扯代入感（同样可写凡人流/诡秘流玄幻！）。",
                "Focuses on emotional depth, slice-of-life texture, subtext-rich dialogue, and psychological tension.",
              )}
            </p>
          </button>
        </div>
      </div>

      <div className="pt-1">
        <button
          type="button"
          onClick={() => setShowAdvanced((v) => !v)}
          className="ui-btn ui-btn--ghost text-xs px-2 py-1"
        >
          <SlidersHorizontal className="w-3.5 h-3.5" />
          <span>
            {showAdvanced
              ? t("收起细项参数", "Hide Advanced")
              : t("展开细项参数微调", "Advanced Pacing & POV")}
          </span>
        </button>

        {showAdvanced && (
          <div className="mt-2 p-3.5 rounded-lg bg-[var(--studio-elevated)] grid grid-cols-1 sm:grid-cols-4 gap-3 text-xs">
            <div>
              <label className="block font-semibold mb-1">{t("叙事视角", "POV")}</label>
              <select
                value={profile.perspective}
                onChange={(e) => onChange({ ...profile, perspective: e.target.value })}
                className="ui-select text-xs"
              >
                <option value="third">{t("第三人称限制", "3rd-Person Limited")}</option>
                <option value="first">{t("第一人称代入", "1st-Person ('I')")}</option>
              </select>
            </div>
            <div>
              <label className="block font-semibold mb-1">
                {t("单章基准体量", "Chapter Length")}
              </label>
              <select
                value={profile.targetChapterWords}
                onChange={(e) => onChange({ ...profile, targetChapterWords: Number(e.target.value) })}
                className="ui-select text-xs"
              >
                <option value={1800}>{t("短快 (~1800字 / 1200词)", "Fast (~1200w / 1800ch)")}</option>
                <option value={2300}>{t("紧凑 (~2300字 / 1600词)", "Compact (~1600w / 2300ch)")}</option>
                <option value={3000}>{t("标准 (~3000字 / 2000词)", "Standard (~2000w / 3000ch)")}</option>
                <option value={3800}>{t("长章 (~3800字 / 2600词)", "Long (~2600w / 3800ch)")}</option>
              </select>
            </div>
            <div>
              <label className="block font-semibold mb-1">{t("情绪/幽默比重", "Tone & Wit")}</label>
              <select
                value={profile.humorWeight}
                onChange={(e) => onChange({ ...profile, humorWeight: e.target.value })}
                className="ui-select text-xs"
              >
                <option value="serious">{t("严肃正剧冷峻", "Serious & Intense")}</option>
                <option value="witty">{t("适度冷幽默反差", "Balanced Wit")}</option>
                <option value="dense">{t("密集包袱爽感", "High Comedy & Payoff")}</option>
              </select>
            </div>
            <div className="flex items-end pb-1">
              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={profile.sceneConvergence}
                  onChange={(e) => onChange({ ...profile, sceneConvergence: e.target.checked })}
                />
                <span>{t("收敛常驻主场景 (3~5个)", "Converge to 3-5 Core Locations")}</span>
              </label>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
