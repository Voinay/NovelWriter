/**
 * AudiobookLineRow.tsx —— 单句有声剧本精修行（光标拆分/插行/合并/删除、双语情绪模糊搜索、音效句首/句尾/纯音效与即时试听）。
 */

import React, { useRef } from "react";

import { ArrowUpToLine, Check, Loader2, Play, Plus, RotateCcw, Scissors, Square, Trash2, X } from "lucide-react";

import { EmotionTagPicker } from "./EmotionTagPicker";

import type { AudiobookLine } from "../../types/audiobook";

const CUE_OPTIONS = [
  { value: "normal", label: "BGM：正常" },
  { value: "climax_mute", label: "🔇 高潮硬静音" },
  { value: "scene_break_silence", label: "🎬 转场留白" },
  { value: "ending_return", label: "🎵 尾声拉起" },
];

const SPEED_OPTIONS = [
  { value: 0.85, label: "0.85x 慢" },
  { value: 0.92, label: "0.92x 舒缓" },
  { value: 1.0, label: "1.0x 原速" },
  { value: 1.08, label: "1.08x 略快" },
  { value: 1.15, label: "1.15x 紧凑" },
  { value: 1.25, label: "1.25x 快" },
];

interface AudiobookLineRowProps {
  idx: number;
  total: number;
  line: AudiobookLine;
  speakerNames: string[];
  sfxNames: string[];
  highlighted: boolean;
  isPlayingLine?: boolean;
  isRerollingLine?: boolean;
  isRemixingLine?: boolean;
  hasPendingRemix?: boolean;
  rowRef: (el: HTMLDivElement | null) => void;
  onUpdate: (patch: Partial<AudiobookLine>) => void;
  onSplitAt: (cursorPos: number | null) => void;
  onInsertBelow: () => void;
  onMergeUp: () => void;
  onDelete: () => void;
  onPreviewSfx: (sfxName: string) => void;
  onPlayLine?: () => void;
  onRerollLine?: () => void;
  onApplyRemixLine?: () => void;
}

export const AudiobookLineRow: React.FC<AudiobookLineRowProps> = ({
  idx, total, line, speakerNames, sfxNames, highlighted,
  isPlayingLine, isRerollingLine, isRemixingLine, hasPendingRemix,
  rowRef, onUpdate, onSplitAt, onInsertBelow, onMergeUp, onDelete, onPreviewSfx,
  onPlayLine, onRerollLine, onApplyRemixLine,
}) => {
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const isNarr = line.speaker === "旁白";
  const curSpeed = line.speed && line.speed > 0.1 ? line.speed : 1.0;
  const curSfx = line.sfxCue ?? "";
  const hasSfx = curSfx.trim().length > 0;
  const sfxInList = curSfx === "" || sfxNames.includes(curSfx);
  const sfxMode = line.sfxOnly
    ? "only"
    : line.sfxPosition === "start" || line.sfxPosition === "middle" || line.sfxPosition === "end"
      ? line.sfxPosition
      : "auto";
  const textRows = Math.min(5, Math.max(2, Math.ceil((line.text.length || 1) / 26)));

  const handleSplitClick = () => {
    const pos = inputRef.current?.selectionStart ?? null;
    onSplitAt(pos);
  };

  return (
    <div
      ref={rowRef}
      className={`grid grid-cols-12 gap-2 items-start p-2.5 rounded-lg border text-xs transition ${
        highlighted
          ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]"
          : hasSfx
            ? "border-[var(--studio-accent)]/60 bg-[var(--studio-surface)]"
            : "border-[var(--studio-border)] bg-[var(--studio-surface)]"
      }`}
    >
      {/* 第 1 列：说话人切换 + 场景/内心标记 + 行操作工具条 */}
      <div className="col-span-3 space-y-1.5">
        <div className="flex items-center gap-1">
          <span className="text-[10.5px] font-mono text-[var(--studio-text-muted)] shrink-0">#{idx + 1}</span>
          <select
            value={line.speaker}
            onChange={(e) => onUpdate({ speaker: e.target.value })}
            className={`ui-select text-[11.5px] py-0.5 flex-1 min-w-0 font-semibold ${
              isNarr ? "text-[var(--studio-text-secondary)]" : "text-[var(--studio-accent)]"
            }`}
            title="切换这一句由哪位角色/音色朗读"
          >
            {!speakerNames.includes(line.speaker) && <option value={line.speaker}>{line.speaker}</option>}
            {speakerNames.map((sp) => (
              <option key={sp} value={sp}>
                {sp}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1 flex-wrap text-[10px]">
          <span className="text-[var(--studio-text-muted)]">场{line.scene}</span>
          {onPlayLine && (
            <button
              type="button"
              onClick={onPlayLine}
              disabled={Boolean(isRerollingLine || isRemixingLine)}
              className="px-1.5 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-accent)] text-[var(--studio-text-secondary)] inline-flex items-center gap-0.5 cursor-pointer"
              title="试听第本句当前缓存音频"
            >
              {isPlayingLine ? <Square className="w-2.5 h-2.5 text-[var(--studio-danger)]" /> : <Play className="w-2.5 h-2.5 text-[var(--studio-accent)]" />}
              <span>{isPlayingLine ? "停" : "听"}</span>
            </button>
          )}
          {onRerollLine && !line.sfxOnly && (
            <button
              type="button"
              onClick={onRerollLine}
              disabled={Boolean(isRerollingLine || isRemixingLine)}
              className="px-1.5 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-accent)] text-[var(--studio-accent)] inline-flex items-center gap-0.5 cursor-pointer"
              title="保持原角色音色不变，换新随机种子重读这一句并自动试听"
            >
              {isRerollingLine ? <Loader2 className="w-2.5 h-2.5 animate-spin" /> : <RotateCcw className="w-2.5 h-2.5" />}
              <span>{isRerollingLine ? "重读中" : "重读"}</span>
            </button>
          )}
          {hasPendingRemix && onApplyRemixLine && (
            <button
              type="button"
              onClick={onApplyRemixLine}
              disabled={Boolean(isRerollingLine || isRemixingLine)}
              className="px-1.5 py-0.5 rounded border border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] font-semibold inline-flex items-center gap-0.5 cursor-pointer"
              title="不重录其他句，直接用刚重读好的本句快速复混替换进整章成品"
            >
              {isRemixingLine ? <Loader2 className="w-2.5 h-2.5 animate-spin" /> : <Check className="w-2.5 h-2.5" />}
              <span>{isRemixingLine ? "替换中" : "替换进整章"}</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => onUpdate({ innerThought: !line.innerThought })}
            className={`px-1.5 py-0.5 rounded border text-[10px] cursor-pointer ${
              line.innerThought
                ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] font-semibold"
                : "border-[var(--studio-border)] text-[var(--studio-text-muted)]"
            }`}
            title="点亮后作为角色心里话/独白，混音叠轻近场空间感"
          >
            {line.innerThought ? "✓ 内心" : "内心"}
          </button>

          <button
            type="button"
            onClick={handleSplitClick}
            className="px-1 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-accent)] text-[var(--studio-text-secondary)] inline-flex items-center gap-0.5 cursor-pointer"
            title="先在右侧文本框里点一下光标位置，再点此按钮按光标一分为二"
          >
            <Scissors className="w-2.5 h-2.5" />
            <span>拆分</span>
          </button>

          <button
            type="button"
            onClick={onInsertBelow}
            className="px-1 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-accent)] text-[var(--studio-text-secondary)] inline-flex items-center cursor-pointer"
            title="在下方插入新的一句"
          >
            <Plus className="w-2.5 h-2.5" />
          </button>

          {idx > 0 && (
            <button
              type="button"
              onClick={onMergeUp}
              className="px-1 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-accent)] text-[var(--studio-text-secondary)] inline-flex items-center cursor-pointer"
              title="将本句合并回上一句"
            >
              <ArrowUpToLine className="w-2.5 h-2.5" />
            </button>
          )}

          {total > 1 && (
            <button
              type="button"
              onClick={onDelete}
              className="px-1 py-0.5 rounded border border-[var(--studio-border)] hover:border-[var(--studio-danger)] text-[var(--studio-danger)] inline-flex items-center cursor-pointer"
              title="删除本句"
            >
              <Trash2 className="w-2.5 h-2.5" />
            </button>
          )}
        </div>
      </div>

      {/* 第 2 列：多行自适应台词正文（完整显示长句不截断）+ 中英双语情绪模糊搜索多选 */}
      <div className="col-span-5 space-y-1.5">
        <textarea
          ref={inputRef}
          rows={textRows}
          value={line.text}
          onChange={(e) => onUpdate({ text: e.target.value })}
          placeholder={line.sfxOnly ? "纯音效行说明（如 咚。）" : "输入台词内容，鼠标点在任意字中间再点左侧「拆分」"}
          className="ui-input text-xs py-1.5 px-2 w-full leading-relaxed resize-y"
        />
        {!isNarr && !line.sfxOnly ? (
          <EmotionTagPicker tags={line.tags} onChange={(nextTags) => onUpdate({ tags: nextTags })} />
        ) : isNarr && !line.sfxOnly ? (
          <div className="text-[10px] text-[var(--studio-text-muted)]">
            旁白为防重呼吸默认不加情绪标签（左侧切换为角色即可选双语情绪）
          </div>
        ) : (
          <div className="text-[10px] text-[var(--studio-accent)] font-medium">
            🔊 当前为「纯音效直替」行：渲染时不念文字，直接播放右侧选中的物理音效
          </div>
        )}
      </div>

      {/* 第 3 列：第一行 语速 + 句尾停顿(ms)；第二行 BGM 节点；第三行 独立宽幅音效控制 */}
      <div className="col-span-4 space-y-1">
        <div className="flex items-center justify-between gap-1.5 text-[10.5px] text-[var(--studio-text-muted)]">
          <select
            value={curSpeed}
            onChange={(e) => onUpdate({ speed: Number(e.target.value) || 1.0 })}
            className="ui-select text-[11px] py-0.5 flex-1 min-w-0"
            title="单句朗读语速"
          >
            {SPEED_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>

          <div className="flex items-center gap-1 shrink-0">
            <span>停顿</span>
            <input
              type="number"
              min={50}
              max={1400}
              step={20}
              value={line.gapAfterMs}
              onChange={(e) => onUpdate({ gapAfterMs: Number(e.target.value) || 220 })}
              className="ui-input text-[11px] py-0.5 px-1 w-14 font-mono"
              title="念完这一句后的静音停顿时间（毫秒，1000ms = 1秒）"
            />
            <span>ms</span>
          </div>
        </div>

        <select
          value={line.bgmCue}
          onChange={(e) => onUpdate({ bgmCue: e.target.value })}
          className="ui-select text-[11px] py-0.5 w-full"
          title="这一句的 BGM 混音节点"
        >
          {CUE_OPTIONS.map((opt) => (
            <option key={opt.value} value={opt.value}>
              {opt.label}
            </option>
          ))}
        </select>

        <div
          className={`flex items-center gap-1.5 px-1.5 py-1 rounded border text-[11px] ${
            hasSfx
              ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]"
              : "border-[var(--studio-border)] bg-[var(--studio-elevated)]"
          }`}
        >
          <span className={`shrink-0 font-semibold ${hasSfx ? "text-[var(--studio-accent)]" : "text-[var(--studio-text-secondary)]"}`}>
            🔊 音效
          </span>
          {sfxNames.length > 0 ? (
            <select
              value={curSfx}
              onChange={(e) => {
                const v = e.target.value;
                onUpdate({ sfxCue: v, sfxOnly: v ? line.sfxOnly : false });
              }}
              className="ui-select text-[11px] py-0.5 flex-1 min-w-0"
              title="从本地标准音效库中直接选用或清除音效"
            >
              <option value="">无音效（取消）</option>
              {!sfxInList && <option value={curSfx}>{curSfx}</option>}
              {sfxNames.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
            </select>
          ) : (
            <input
              value={curSfx}
              onChange={(e) => onUpdate({ sfxCue: e.target.value })}
              placeholder="点「刷新环境」加载70条音效"
              className="ui-input text-[11px] py-0.5 px-1.5 flex-1 min-w-0"
            />
          )}

          {hasSfx && (
            <>
              <button
                type="button"
                onClick={() => onPreviewSfx(curSfx)}
                className="ui-btn text-[10px] py-0.5 px-1.5 shrink-0"
                title={`试听「${curSfx}」音效`}
              >
                <Play className="w-2.5 h-2.5 text-[var(--studio-accent)]" />
              </button>
              <select
                value={sfxMode}
                onChange={(e) => {
                  const m = e.target.value;
                  if (m === "only") {
                    onUpdate({ sfxOnly: true, sfxPosition: "start", text: line.text.trim() || curSfx });
                  } else {
                    onUpdate({ sfxOnly: false, sfxPosition: m });
                  }
                }}
                className="ui-select text-[10.5px] py-0.5 px-1 w-16 shrink-0"
                title="智能：按台词动作词自动对齐；也可手动指定句首、句中、句尾或纯音效"
              >
                <option value="auto">智能</option>
                <option value="start">句首</option>
                <option value="middle">句中</option>
                <option value="end">句尾</option>
                <option value="only">纯音效</option>
              </select>
              <button
                type="button"
                onClick={() => onUpdate({ sfxCue: "", sfxOnly: false, sfxPosition: "auto", sfxAnchor: "" })}
                className="ui-btn text-[10px] py-0.5 px-1 shrink-0 text-[var(--studio-danger)]"
                title="取消/清除本句音效"
              >
                <X className="w-3 h-3" />
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
