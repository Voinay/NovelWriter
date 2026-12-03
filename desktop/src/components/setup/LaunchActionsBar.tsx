/**
 * LaunchActionsBar.tsx —— 立项台底部三选一开书操作卡（用人话清晰标注每种模式的适用场景）。
 */

import React from "react";

import { Compass, Sparkles, Zap } from "lucide-react";

import { useI18n } from "../../i18n";

interface LaunchActionsBarProps {
  disabled: boolean;
  expressCount: number;
  onExpressCountChange: (n: number) => void;
  onGeneratePlans: () => void;
  onDiagnoseQA: () => void;
  onExpressWrite: () => void;
}

export const LaunchActionsBar: React.FC<LaunchActionsBarProps> = ({
  disabled,
  expressCount,
  onExpressCountChange,
  onGeneratePlans,
  onDiagnoseQA,
  onExpressWrite,
}) => {
  const { t } = useI18n();

  return (
    <div className="space-y-2">
      <div className="text-xs font-semibold text-[var(--studio-text-secondary)]">
        {t("选择一种开书方式（不知道选哪个？优先选第一个）", "Choose how to start (unsure? pick the first one)")}
      </div>

      <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
        <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-elevated)] p-3 flex flex-col justify-between gap-2.5">
          <div className="space-y-1">
            <div className="flex items-center justify-between gap-1.5">
              <span className="text-xs font-bold flex items-center gap-1.5 text-[var(--studio-text)]">
                <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
                <span>{t("帮我出 3 套故事方案", "Generate 3 Story Plans")}</span>
              </span>
              <span className="ui-badge ui-badge--accent text-[10px]">{t("推荐", "Best")}</span>
            </div>
            <p className="m-0 text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)]">
              {t(
                "只有模糊想法、怕撞梗或还没想好？给你 3 套不同风格设定 + 150 字试读片段，不满意可换一批；若原稿已很完整则自动保护不乱改。",
                "Only have a rough idea? Get 3 distinct story cards with 150-char opening samples and free seed refreshes.",
              )}
            </p>
          </div>
          <button
            type="button"
            disabled={disabled}
            onClick={onGeneratePlans}
            className="ui-btn ui-btn--primary w-full justify-center text-xs"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>{t("生成 3 套方案并试读", "Generate 3 Plans")}</span>
          </button>
        </div>

        <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 flex flex-col justify-between gap-2.5">
          <div className="space-y-1">
            <div className="text-xs font-bold flex items-center gap-1.5 text-[var(--studio-text)]">
              <Compass className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
              <span>{t("先帮我把关定调 (问答)", "Editor Review (Q&A)")}</span>
            </div>
            <p className="m-0 text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)]">
              {t(
                "已经有明确大纲，不想大改设定？从「小说爽感 + 短剧画面」双角度先挑刺打分，再通过 2～3 道 A/B/C 选择题帮你定细节。",
                "Have a solid outline? Review both novel appeal & short-drama visuals, then finalize details via 2-3 A/B/C choices.",
              )}
            </p>
          </div>
          <button
            type="button"
            disabled={disabled}
            onClick={onDiagnoseQA}
            className="ui-btn w-full justify-center text-xs"
          >
            <Compass className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>{t("开始把关并做选择题", "Review & Answer A/B/C")}</span>
          </button>
        </div>

        <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 flex flex-col justify-between gap-2.5">
          <div className="space-y-1">
            <div className="text-xs font-bold flex items-center gap-1.5 text-[var(--studio-text)]">
              <Zap className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
              <span>{t("跳过讨论，直接开写", "Skip & Write Directly")}</span>
            </div>
            <p className="m-0 text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)]">
              {t(
                "设定和剧情已经敲定好了，不需要出方案也不用回答问题，直接按上面的内容一口气连写正文。",
                "Premise is already finalized. Skip ideation and write pilot chapters directly.",
              )}
            </p>
          </div>
          <div className="flex items-center gap-1.5">
            <select
              value={expressCount}
              onChange={(e) => onExpressCountChange(Number(e.target.value))}
              className="ui-select w-28 text-xs"
              aria-label={t("直出章数", "Chapters to write")}
            >
              <option value={1}>{t("连写 1 章", "1 Ch")}</option>
              <option value={3}>{t("连写 3 章", "3 Ch")}</option>
              <option value={5}>{t("连写 5 章", "5 Ch")}</option>
              <option value={10}>{t("整季 10 章", "10 Ch")}</option>
            </select>
            <button
              type="button"
              disabled={disabled}
              onClick={onExpressWrite}
              className="ui-btn flex-1 justify-center text-xs"
            >
              <Zap className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>{t("直接开写", "Write Now")}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
