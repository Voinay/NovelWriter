/**
 * BibleRulesTab.tsx —— 全局设定抽屉子面板：创作语种、基础基调、呈现导向与「只演不讲」红线规则编辑。
 */

import React from "react";

import { Plus, Trash2 } from "lucide-react";

import { useI18n } from "../../i18n";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile, StoryBible } from "../../types";

interface BibleRulesTabProps {
  bible: StoryBible;
  profile: CreationProfile;
  onChangeBible: (next: StoryBible) => void;
  onChangeProfile: (next: CreationProfile) => void;
}

export const BibleRulesTab: React.FC<BibleRulesTabProps> = ({
  bible,
  profile,
  onChangeBible,
  onChangeProfile,
}) => {
  const contentLanguages = useStudioStore((s) => s.contentLanguages);
  const { isEn, t } = useI18n();
  const rules = bible.show_dont_tell_playbook ?? [];

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div>
          <label className="block font-semibold mb-1">{t("作品书名", "Series Title")}</label>
          <input
            value={bible.series_title ?? ""}
            onChange={(e) => onChangeBible({ ...bible, series_title: e.target.value })}
            className="ui-input text-xs"
          />
        </div>
        <div>
          <label className="block font-semibold mb-1">{t("题材标签", "Genre Label")}</label>
          <input
            value={profile.genreLabel}
            onChange={(e) => {
              onChangeProfile({ ...profile, genreLabel: e.target.value });
              onChangeBible({ ...bible, genre_and_tone: e.target.value });
            }}
            className="ui-input text-xs"
          />
        </div>
        <div>
          <label className="block font-semibold mb-1 text-[var(--studio-accent)]">
            {t("🌍 作品输出语种", "🌍 Content Language")}
          </label>
          <select
            value={profile.contentLanguage ?? "zh-CN"}
            onChange={(e) => onChangeProfile({ ...profile, contentLanguage: e.target.value })}
            className="ui-select text-xs font-semibold"
          >
            {contentLanguages.map((lang) => (
              <option key={lang.code} value={lang.code}>
                {isEn ? lang.labelEn : lang.labelZh}
              </option>
            ))}
          </select>
        </div>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div>
          <label className="block font-semibold mb-1">{t("叙事与呈现导向", "Orientation")}</label>
          <select
            value={profile.orientation}
            onChange={(e) => onChangeProfile({ ...profile, orientation: e.target.value })}
            className="ui-select text-xs"
          >
            <option value="ai_visual">{t("🌌 AI 视觉奇观导向", "🌌 AI Visual Spectacle")}</option>
            <option value="human_novel">{t("🎭 真人细腻小说导向", "🎭 Character Nuance")}</option>
          </select>
        </div>
        <div>
          <label className="block font-semibold mb-1">{t("叙事视角", "POV")}</label>
          <select
            value={profile.perspective}
            onChange={(e) => onChangeProfile({ ...profile, perspective: e.target.value })}
            className="ui-select text-xs"
          >
            <option value="third">{t("第三人称限制视角", "3rd-Person Limited")}</option>
            <option value="first">{t("第一人称（“我”）", "1st-Person ('I')")}</option>
          </select>
        </div>
        <div>
          <label className="block font-semibold mb-1">{t("单章基准体量", "Base Chapter Size")}</label>
          <input
            type="number"
            min={1500}
            max={5000}
            step={200}
            value={profile.targetChapterWords}
            onChange={(e) =>
              onChangeProfile({ ...profile, targetChapterWords: Number(e.target.value) })
            }
            className="ui-input text-xs"
          />
        </div>
      </div>

      <div>
        <label className="block font-semibold mb-1">{t("一句话主线卖点 (Logline)", "Logline")}</label>
        <textarea
          rows={2}
          value={bible.logline ?? ""}
          onChange={(e) => onChangeBible({ ...bible, logline: e.target.value })}
          className="ui-textarea text-xs"
        />
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <div>
          <label className="block font-semibold mb-1">
            {t("首章前段禁词（逗号分隔）", "Ch.1 Opening Forbidden Terms")}
          </label>
          <input
            value={(bible.ch1_opening_forbidden_terms ?? []).join("，")}
            onChange={(e) =>
              onChangeBible({
                ...bible,
                ch1_opening_forbidden_terms: e.target.value
                  .split(/[,，]/)
                  .map((s) => s.trim())
                  .filter(Boolean),
              })
            }
            className="ui-input text-xs"
          />
        </div>
        <div>
          <label className="block font-semibold mb-1">
            {t("防提前剧透底牌词（逗号分隔）", "Premature Spoiler Blacklist")}
          </label>
          <input
            value={(bible.forbidden_premature_spoilers ?? []).join("，")}
            onChange={(e) =>
              onChangeBible({
                ...bible,
                forbidden_premature_spoilers: e.target.value
                  .split(/[,，]/)
                  .map((s) => s.trim())
                  .filter(Boolean),
              })
            }
            className="ui-input text-xs"
          />
        </div>
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <span className="font-semibold">
            {t(`只演不讲纪律卡 (${rules.length})`, `Show-Don't-Tell Rules (${rules.length})`)}
          </span>
          <button
            type="button"
            onClick={() =>
              onChangeBible({
                ...bible,
                show_dont_tell_playbook: [
                  ...rules,
                  {
                    rule_name: t("新规则", "New Rule"),
                    forbid_wiki_tell: t("禁止直接科普", "No exposition dump"),
                    must_act_out_as: t("用具体动作表现", "Act out physically"),
                  },
                ],
              })
            }
            className="ui-btn py-1 px-2 text-xs"
          >
            <Plus className="w-3 h-3" /> {t("新增规则", "Add Rule")}
          </button>
        </div>

        {rules.map((r, i) => (
          <div key={i} className="ui-card p-2.5 space-y-1.5">
            <div className="flex items-center gap-2">
              <input
                value={r.rule_name}
                onChange={(e) => {
                  const next = [...rules];
                  next[i] = { ...r, rule_name: e.target.value };
                  onChangeBible({ ...bible, show_dont_tell_playbook: next });
                }}
                className="ui-input text-xs font-semibold flex-1"
              />
              <button
                type="button"
                onClick={() =>
                  onChangeBible({
                    ...bible,
                    show_dont_tell_playbook: rules.filter((_, idx) => idx !== i),
                  })
                }
                className="ui-btn ui-btn--ghost p-1"
              >
                <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
              </button>
            </div>
            <input
              value={r.must_act_out_as}
              onChange={(e) => {
                const next = [...rules];
                next[i] = { ...r, must_act_out_as: e.target.value };
                onChangeBible({ ...bible, show_dont_tell_playbook: next });
              }}
              placeholder={t("必须如何演出来...", "How to dramatize on screen...")}
              className="ui-input text-xs"
            />
          </div>
        ))}
      </div>
    </div>
  );
};
