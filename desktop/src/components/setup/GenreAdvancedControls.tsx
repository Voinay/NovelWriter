/**
 * GenreAdvancedControls.tsx —— 新建作品「叙事视角 / 单章体量 / 幽默比重 / 三档完结规划」细项微调面板。
 */

import React from "react";

import { useI18n } from "../../i18n";

import type { CreationProfile } from "../../types";

interface GenreAdvancedControlsProps {
  profile: CreationProfile;
  onChange: (next: CreationProfile) => void;
}

export const GenreAdvancedControls: React.FC<GenreAdvancedControlsProps> = ({
  profile,
  onChange,
}) => {
  const { t } = useI18n();
  const endingVal = profile.endingMode || (profile.plannedTotalChapters ? "season_stinger" : "ongoing");

  return (
    <div className="mt-2 p-3.5 rounded-lg bg-[var(--studio-elevated)] grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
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
        <label className="block font-semibold mb-1">{t("单章基准体量", "Chapter Length")}</label>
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
      <div>
        <label className="block font-semibold mb-1">{t("完结档位与模式", "Ending Mode")}</label>
        <select
          value={endingVal}
          onChange={(e) => {
            const mode = e.target.value;
            onChange({
              ...profile,
              endingMode: mode,
              plannedTotalChapters: mode === "ongoing" ? 0 : (profile.plannedTotalChapters || 10),
            });
          }}
          className="ui-select text-xs"
        >
          <option value="ongoing">{t("无限连载（不设终点）", "Open-Ended Serial")}</option>
          <option value="season_stinger">{t("告一段落·美剧式季终彩蛋", "Season Pause + TV Stinger")}</option>
          <option value="season_warm">{t("告一段落·温情开放收束", "Season Pause (Warm)")}</option>
          <option value="final_ending">{t("彻底大结局（100% 收完）", "Final Ending")}</option>
        </select>
      </div>
      {endingVal !== "ongoing" && (
        <div>
          <label className="block font-semibold mb-1">{t("计划收官章数", "Target Chapters")}</label>
          <select
            value={profile.plannedTotalChapters || 10}
            onChange={(e) => onChange({ ...profile, plannedTotalChapters: Number(e.target.value) })}
            className="ui-select text-xs"
          >
            <option value={6}>6 章精炼短季</option>
            <option value={10}>10 章完整季</option>
            <option value={12}>12 章完整季</option>
            <option value={20}>20 章中篇</option>
            <option value={30}>30 章长季</option>
          </select>
        </div>
      )}
      <div className="flex items-end pb-1">
        <label className="inline-flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            checked={profile.sceneConvergence}
            onChange={(e) => onChange({ ...profile, sceneConvergence: e.target.checked })}
          />
          <span>{t("优先聚焦常驻主场景", "Prefer Core Locations")}</span>
        </label>
      </div>
    </div>
  );
};
