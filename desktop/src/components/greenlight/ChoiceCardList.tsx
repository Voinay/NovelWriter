/**
 * ChoiceCardList.tsx —— 立项室单题 A/B/C 具象拍板选择卡组件。
 *
 * 严格保持每轮只问 1 个核心分歧点，支持点选推荐方案或补充自定义口令。
 */

import React, { useState } from "react";

import { Check, Sparkles } from "lucide-react";

import type { GreenlightOption, GreenlightQuestion } from "../../types";

interface OptionItemProps {
  option: GreenlightOption;
  selected: boolean;
  onSelect: (key: string) => void;
}

const OptionItem = React.memo(({ option, selected, onSelect }: OptionItemProps) => (
  <button
    type="button"
    onClick={() => onSelect(option.key)}
    className={`w-full text-left p-3.5 ui-card ui-card--interactive ${
      selected ? "ui-card--selected" : ""
    }`}
  >
    <div className="flex items-center justify-between gap-2">
      <div className="flex items-center gap-2">
        <span className="ui-badge ui-badge--accent font-semibold">方案 {option.key}</span>
        <span className="font-semibold text-sm">{option.title}</span>
      </div>
      {option.recommended && (
        <span className="ui-badge ui-badge--success">总编推荐</span>
      )}
    </div>
    <p className="mt-2 mb-1.5 text-xs leading-relaxed text-[var(--studio-text)]">
      {option.concrete_detail}
    </p>
    <div className="text-[11.5px] text-[var(--studio-text-muted)]">
      双轨权衡：{option.tradeoff_note}
    </div>
  </button>
));
OptionItem.displayName = "OptionItem";

interface ChoiceCardListProps {
  question: GreenlightQuestion;
  disabled: boolean;
  onSubmitAnswer: (choiceText: string, chaptersCount: number) => void;
}

export const ChoiceCardList: React.FC<ChoiceCardListProps> = ({
  question,
  disabled,
  onSubmitAnswer,
}) => {
  const [selectedKey, setSelectedKey] = useState<string>(question.options[0]?.key ?? "A");
  const [customNote, setCustomNote] = useState("");
  const [chaptersCount, setChaptersCount] = useState(3);

  const isFinalRound = question.round >= question.total_planned_rounds;

  const handleConfirm = () => {
    const picked = question.options.find((o) => o.key === selectedKey);
    const base = picked ? `${picked.key}: ${picked.title}（${picked.concrete_detail}）` : selectedKey;
    const merged = customNote.trim() ? `${base}；补充要求：${customNote.trim()}` : base;
    onSubmitAnswer(merged, chaptersCount);
    setCustomNote("");
  };

  return (
    <div className="ui-card p-4 space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Sparkles className="w-4 h-4 text-[var(--studio-accent)]" />
          <span className="font-semibold text-sm">
            制片人拍板卡（第 {question.round}/{question.total_planned_rounds} 轮 · {question.focus_gap}）
          </span>
        </div>
      </div>

      <p className="m-0 text-sm font-medium leading-relaxed">{question.question_to_user}</p>

      <div className="grid grid-cols-1 gap-2.5">
        {question.options.map((opt) => (
          <OptionItem
            key={opt.key}
            option={opt}
            selected={selectedKey === opt.key}
            onSelect={setSelectedKey}
          />
        ))}
      </div>

      <div className="pt-1 flex flex-col sm:flex-row items-stretch sm:items-center gap-2.5">
        <input
          type="text"
          value={customNote}
          onChange={(e) => setCustomNote(e.target.value)}
          placeholder="可选：补充一句你的微调想法（留空则直接采用所选方案）"
          className="ui-input flex-1"
        />

        {isFinalRound && (
          <select
            value={chaptersCount}
            onChange={(e) => setChaptersCount(Number(e.target.value))}
            className="ui-select sm:w-36"
            aria-label="首批发书章数"
          >
            <option value={2}>直出前 2 章</option>
            <option value={3}>直出前 3 章</option>
            <option value={4}>直出前 4 章</option>
          </select>
        )}

        <button
          type="button"
          disabled={disabled}
          onClick={handleConfirm}
          className="ui-btn ui-btn--primary shrink-0"
        >
          <Check className="w-4 h-4" />
          <span>{isFinalRound ? "拍板定调并开写正文" : "确认选择，进入下一题"}</span>
        </button>
      </div>
    </div>
  );
};
