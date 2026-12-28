/**
 * ChapterEditorBox.tsx —— 阅读台手改、划词局部 Diff 精修与单章 AI 定向精修编辑区。
 */

import React, { useRef, useState } from "react";

import { Save, Scissors, Sparkles } from "lucide-react";

import { SelectionRefineDrawer } from "./SelectionRefineDrawer";

interface ChapterEditorBoxProps {
  slug: string;
  chapterNum: number;
  isCommercial?: boolean;
  noDialogue?: boolean;
  protectedTerms?: string[];
  draftText: string;
  polishPrompt: string;
  disabled: boolean;
  onDraftChange: (val: string) => void;
  onPolishPromptChange: (val: string) => void;
  onSave: (withAiPolish: boolean) => void;
}

export const ChapterEditorBox: React.FC<ChapterEditorBoxProps> = ({
  slug,
  chapterNum,
  isCommercial = false,
  noDialogue = false,
  protectedTerms = [],
  draftText,
  polishPrompt,
  disabled,
  onDraftChange,
  onPolishPromptChange,
  onSave,
}) => {
  const areaRef = useRef<HTMLTextAreaElement | null>(null);
  const [selection, setSelection] = useState<{ start: number; end: number; text: string } | null>(null);

  const openSelectionRefine = () => {
    const el = areaRef.current;
    if (!el) return;
    const start = el.selectionStart ?? 0;
    const end = el.selectionEnd ?? 0;
    if (end <= start) return;
    setSelection({ start, end, text: draftText.slice(start, end) });
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <input
          type="text"
          value={polishPrompt}
          onChange={(e) => onPolishPromptChange(e.target.value)}
          placeholder="可选 AI 精修指令：如「把结尾包袱改得更冷幽默一点」"
          className="ui-input flex-1"
        />
        <button type="button" disabled={disabled} onClick={openSelectionRefine} className="ui-btn" title="在下方框选一段正文后点击，只生成局部对照 Diff 不覆盖全文">
          <Scissors className="w-3.5 h-3.5" />
          <span>划词局部精修</span>
        </button>
        <button type="button" disabled={disabled} onClick={() => onSave(true)} className="ui-btn ui-btn--primary">
          <Sparkles className="w-3.5 h-3.5" />
          <span>AI 定向精修</span>
        </button>
        <button type="button" disabled={disabled} onClick={() => onSave(false)} className="ui-btn">
          <Save className="w-3.5 h-3.5" />
          <span>保存手改</span>
        </button>
      </div>
      {selection && (
        <SelectionRefineDrawer
          slug={slug}
          chapterNum={chapterNum}
          fullText={draftText}
          startUtf16={selection.start}
          endUtf16={selection.end}
          selectedText={selection.text}
          isCommercial={isCommercial}
          noDialogue={noDialogue}
          protectedTerms={protectedTerms}
          onClose={() => setSelection(null)}
          onApplied={(next) => onDraftChange(next)}
        />
      )}
      <textarea
        ref={areaRef}
        rows={22}
        value={draftText}
        onChange={(e) => onDraftChange(e.target.value)}
        className="ui-textarea font-serif text-base leading-loose"
      />
    </div>
  );
};
