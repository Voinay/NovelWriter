/**
 * HappyShrimpFormFields.tsx —— HappyShrimp MVP 音乐生成参数表单（模型、首数、纯音乐开关、提示词、歌词与可选高级参数）。
 */

import React from "react";

interface HappyShrimpFormFieldsProps {
  model: string;
  modelChoices: string[];
  batchSize: number;
  instrumental: boolean;
  prompt: string;
  lyrics: string;
  title: string;
  style: string;
  negativeTags: string;
  vocalGender: string;
  styleWeight: string;
  weirdness: string;
  showAdvanced: boolean;
  onModelChange: (v: string) => void;
  onBatchSizeChange: (v: number) => void;
  onInstrumentalChange: (v: boolean) => void;
  onPromptChange: (v: string) => void;
  onLyricsChange: (v: string) => void;
  onTitleChange: (v: string) => void;
  onStyleChange: (v: string) => void;
  onNegativeTagsChange: (v: string) => void;
  onVocalGenderChange: (v: string) => void;
  onStyleWeightChange: (v: string) => void;
  onWeirdnessChange: (v: string) => void;
  onToggleAdvanced: () => void;
}

export const HappyShrimpFormFields: React.FC<HappyShrimpFormFieldsProps> = ({
  model,
  modelChoices,
  batchSize,
  instrumental,
  prompt,
  lyrics,
  title,
  style,
  negativeTags,
  vocalGender,
  styleWeight,
  weirdness,
  showAdvanced,
  onModelChange,
  onBatchSizeChange,
  onInstrumentalChange,
  onPromptChange,
  onLyricsChange,
  onTitleChange,
  onStyleChange,
  onNegativeTagsChange,
  onVocalGenderChange,
  onStyleWeightChange,
  onWeirdnessChange,
  onToggleAdvanced,
}) => (
  <div className="space-y-2.5">
    <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 items-center">
      <select
        aria-label="HappyShrimp 模型"
        value={model}
        onChange={(e) => onModelChange(e.target.value)}
        className="ui-select py-1 text-xs font-mono sm:col-span-5"
      >
        {modelChoices.map((m) => <option key={m} value={m}>{m}</option>)}
      </select>
      <select
        aria-label="单次生成首数"
        value={batchSize}
        onChange={(e) => onBatchSizeChange(Number(e.target.value))}
        className="ui-select py-1 text-xs sm:col-span-3"
      >
        {[1, 2, 3, 4].map((n) => <option key={n} value={n}>生成 {n} 首</option>)}
      </select>
      <label className="inline-flex items-center gap-1.5 text-xs cursor-pointer sm:col-span-4">
        <input
          type="checkbox"
          checked={instrumental}
          onChange={(e) => onInstrumentalChange(e.target.checked)}
        />
        <span>纯音乐（无人声）</span>
      </label>
    </div>

    <div className="space-y-1">
      <label className="block text-[11px] font-medium">音乐提示词 Prompt（必填，≤5000 字）</label>
      <textarea
        rows={2}
        value={prompt}
        onChange={(e) => onPromptChange(e.target.value)}
        placeholder="描述曲风、情绪、乐器编排与节奏..."
        className="ui-textarea text-xs"
      />
    </div>

    {!instrumental && (
      <div className="space-y-1">
        <label className="block text-[11px] font-medium">歌词（留空时由模型创作，仅在提示词中描述曲风，不提交标题和独立曲风字段）</label>
        <textarea
          rows={3}
          value={lyrics}
          onChange={(e) => onLyricsChange(e.target.value)}
          placeholder="[Verse] ..."
          className="ui-textarea text-xs font-mono"
        />
      </div>
    )}

    <div>
      <button
        type="button"
        onClick={onToggleAdvanced}
        className="text-[11px] underline text-[var(--studio-text-secondary)]"
      >
        {showAdvanced ? "收起可选参数（歌名 / 曲风 / 排除标签 / 人声性别 / 权重）" : "展开可选参数（歌名 / 曲风 / 排除标签 / 人声性别 / 权重）"}
      </button>
      {showAdvanced && (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 mt-2">
          <input disabled={!instrumental && !lyrics.trim()} value={title} onChange={(e) => onTitleChange(e.target.value)} placeholder="歌曲标题（可选）" className="ui-input py-1 text-xs" />
          <input disabled={!instrumental && !lyrics.trim()} value={style} onChange={(e) => onStyleChange(e.target.value)} placeholder="曲风 Style（可选）" className="ui-input py-1 text-xs" />
          <input value={negativeTags} onChange={(e) => onNegativeTagsChange(e.target.value)} placeholder="排除标签 negativeTags（可选）" className="ui-input py-1 text-xs" />
          {!instrumental && (
            <select value={vocalGender} onChange={(e) => onVocalGenderChange(e.target.value)} className="ui-select py-1 text-xs">
              <option value="">人声性别：不限</option>
              <option value="female">女声 (female)</option>
              <option value="male">男声 (male)</option>
            </select>
          )}
          <input type="number" step="0.1" min="0" max="1" value={styleWeight} onChange={(e) => onStyleWeightChange(e.target.value)} placeholder="风格权重 styleWeight（可选 0–1）" className="ui-input py-1 text-xs" />
          <input type="number" step="0.1" min="0" max="1" value={weirdness} onChange={(e) => onWeirdnessChange(e.target.value)} placeholder="创意变化 weirdness（可选 0–1）" className="ui-input py-1 text-xs" />
        </div>
      )}
    </div>
  </div>
);
