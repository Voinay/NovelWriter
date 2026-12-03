/**
 * ChapterEditorBox.tsx —— 阅读台手改与单章 AI 定向精修编辑区。
 */

import React from "react";

import { Save, Sparkles } from "lucide-react";

interface ChapterEditorBoxProps {
  draftText: string;
  polishPrompt: string;
  disabled: boolean;
  onDraftChange: (val: string) => void;
  onPolishPromptChange: (val: string) => void;
  onSave: (withAiPolish: boolean) => void;
}

export const ChapterEditorBox: React.FC<ChapterEditorBoxProps> = ({
  draftText,
  polishPrompt,
  disabled,
  onDraftChange,
  onPolishPromptChange,
  onSave,
}) => (
  <div className="space-y-3">
    <div className="flex flex-wrap items-center gap-2">
      <input
        type="text"
        value={polishPrompt}
        onChange={(e) => onPolishPromptChange(e.target.value)}
        placeholder="可选 AI 精修指令：如「把结尾包袱改得更冷幽默一点」"
        className="ui-input flex-1"
      />
      <button type="button" disabled={disabled} onClick={() => onSave(true)} className="ui-btn ui-btn--primary">
        <Sparkles className="w-3.5 h-3.5" />
        <span>AI 定向精修</span>
      </button>
      <button type="button" disabled={disabled} onClick={() => onSave(false)} className="ui-btn">
        <Save className="w-3.5 h-3.5" />
        <span>保存手改</span>
      </button>
    </div>
    <textarea
      rows={22}
      value={draftText}
      onChange={(e) => onDraftChange(e.target.value)}
      className="ui-textarea font-serif text-base leading-loose"
    />
  </div>
);
