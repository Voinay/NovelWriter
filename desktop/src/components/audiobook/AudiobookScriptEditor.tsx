/**
 * AudiobookScriptEditor.tsx —— 有声读物配音表、音效全透明总览与逐句精修器（支持光标拆分/插行/合并/删除与双语情绪）。
 */

import React, { useCallback, useRef, useState } from "react";

import { ChevronDown, ChevronRight, Gauge, Maximize2, Minimize2, Save, ShieldCheck } from "lucide-react";

import { measureTextHeight } from "../../lib/pretextLayout";
import { previewAudiobookSfx } from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";
import { PretextVirtualList, type VirtualScrollTarget } from "../ui/PretextVirtualList";

import { AudiobookCastBar } from "./AudiobookCastBar";
import { AudiobookLineRow } from "./AudiobookLineRow";
import { SfxImportAndOverviewBar } from "./SfxImportAndOverviewBar";
import { useLineAudition } from "./useLineAudition";

import type {
  AudioTtsProvider,
  AudiobookCatalogView,
  AudiobookLine,
  AudiobookWorkspaceBundle,
  VoiceCastEntry,
} from "../../types/audiobook";

interface AudiobookScriptEditorProps {
  workspace: AudiobookWorkspaceBundle;
  provider: AudioTtsProvider;
  catalog: AudiobookCatalogView | null;
  saving: boolean;
  hasUnsaved?: boolean;
  lastSavedAt?: string;
  upperCollapsed?: boolean;
  onToggleUpperCollapsed?: () => void;
  onChangeWorkspace: (next: AudiobookWorkspaceBundle) => void;
  onCatalogUpdated: (next: AudiobookCatalogView) => void;
  onChapterRemixed?: (outputMp3: string, durationSec: number) => void;
  onSave: () => void;
}

const SPEED_OPTIONS = [
  { value: 0.85, label: "0.85x 慢" }, { value: 0.92, label: "0.92x 舒缓" },
  { value: 1.0, label: "1.0x 原速" }, { value: 1.08, label: "1.08x 略快" },
  { value: 1.15, label: "1.15x 紧凑" }, { value: 1.25, label: "1.25x 快" },
];

function reindexLines(lines: AudiobookLine[]): AudiobookLine[] {
  return lines.map((ln, i) => ({ ...ln, index: i }));
}

function smartSplitIndex(text: string, cursorPos: number | null): number {
  if (cursorPos !== null && cursorPos > 0 && cursorPos < text.length) {
    return cursorPos;
  }
  const mid = Math.floor(text.length / 2);
  let best = mid;
  let bestDist = text.length;
  for (let i = 1; i < text.length - 1; i += 1) {
    if ("。！？；，、：".includes(text[i])) {
      const d = Math.abs(i + 1 - mid);
      if (d < bestDist) {
        bestDist = d;
        best = i + 1;
      }
    }
  }
  return Math.max(1, Math.min(text.length - 1, best));
}

export const AudiobookScriptEditor: React.FC<AudiobookScriptEditorProps> = ({
  workspace, provider, catalog, saving, hasUnsaved, lastSavedAt,
  upperCollapsed, onToggleUpperCollapsed, onChangeWorkspace, onCatalogUpdated, onChapterRemixed, onSave,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const { script, cast } = workspace;
  const lineAud = useLineAudition({
    slug: script.projectSlug, chapterNum: script.chapterNum, provider, onChapterRemixed,
  });
  const sfxNames = catalog?.sfxNames ?? [];
  const speakerNames = Array.from(new Set(["旁白", ...script.characters.map((c) => c.name)]));
  const sfxAudioRef = useRef<HTMLAudioElement | null>(null);
  const [highlightIdx, setHighlightIdx] = useState<number | null>(null);
  const [scrollTarget, setScrollTarget] = useState<VirtualScrollTarget | null>(null);
  const [castCollapsed, setCastCollapsed] = useState(false);

  const estimateLineHeight = useCallback((ln: AudiobookLine, containerW: number) => {
    const textColW = Math.max(160, containerW * (5 / 12) - 24);
    const { height } = measureTextHeight(ln.text || "", "400 12px -apple-system, BlinkMacSystemFont, 'PingFang SC', sans-serif", textColW, 19.5, "pre-wrap");
    return Math.max(118, Math.ceil(height) + 64);
  }, []);

  const commitLines = (nextLines: AudiobookLine[]) =>
    onChangeWorkspace({ ...workspace, script: { ...script, lines: reindexLines(nextLines) } });

  const updateCastVoice = (speaker: string, voiceId: string, voiceName: string) => {
    const nextCast: Record<string, VoiceCastEntry> = {
      ...cast,
      [speaker]: { voiceId, voiceName, provider, reason: "用户手动选择" },
    };
    onChangeWorkspace({ ...workspace, cast: nextCast });
  };

  const updateLine = (idx: number, patch: Partial<AudiobookLine>) => {
    commitLines(script.lines.map((ln, i) => (i === idx ? { ...ln, ...patch } : ln)));
  };

  const splitLineAt = (idx: number, cursorPos: number | null) => {
    const cur = script.lines[idx];
    if (!cur || cur.text.trim().length < 2) {
      pushToast("info", "本句文字过短，无法继续拆分");
      return;
    }
    const splitAt = smartSplitIndex(cur.text, cursorPos);
    const left = cur.text.slice(0, splitAt).trim();
    const right = cur.text.slice(splitAt).trim();
    if (!left || !right) {
      pushToast("info", "请先将光标点在句子中间，再点击「拆分」");
      return;
    }
    const first: AudiobookLine = { ...cur, text: left, gapAfterMs: Math.min(cur.gapAfterMs, 180) };
    const second: AudiobookLine = {
      ...cur,
      text: right,
      sfxCue: cur.sfxPosition === "end" ? cur.sfxCue : "",
      sfxOnly: false,
    };
    if (cur.sfxPosition === "end") first.sfxCue = "";
    const next = [...script.lines];
    next.splice(idx, 1, first, second);
    commitLines(next);
    pushToast("success", `已将第 #${idx + 1} 句拆分为两句，可独立修改说话人与情绪`);
  };

  const insertLineBelow = (idx: number) => {
    const cur = script.lines[idx];
    const blank: AudiobookLine = {
      index: idx + 1,
      scene: cur?.scene ?? 1,
      speaker: "旁白",
      text: "",
      tags: [],
      bgmCue: "normal",
      sfxCue: "",
      sfxPosition: "auto",
      sfxAnchor: "",
      sfxOnly: false,
      innerThought: false,
      speed: cur?.speed && cur.speed > 0.1 ? cur.speed : 1.0,
      gapAfterMs: 220,
    };
    const next = [...script.lines];
    next.splice(idx + 1, 0, blank);
    commitLines(next);
  };

  const mergeLineUp = (idx: number) => {
    if (idx <= 0) return;
    const prev = script.lines[idx - 1];
    const cur = script.lines[idx];
    const merged: AudiobookLine = {
      ...prev,
      text: `${prev.text}${cur.text}`,
      sfxCue: prev.sfxCue || cur.sfxCue,
      gapAfterMs: cur.gapAfterMs,
    };
    const next = [...script.lines];
    next.splice(idx - 1, 2, merged);
    commitLines(next);
  };

  const deleteLine = (idx: number) => {
    if (script.lines.length <= 1) return;
    commitLines(script.lines.filter((_, i) => i !== idx));
  };

  const applyAllSpeed = (speed: number, narratorOnly: boolean) => {
    commitLines(
      script.lines.map((ln) => {
        if (ln.sfxOnly) return ln;
        if (narratorOnly && ln.speaker !== "旁白") return ln;
        return { ...ln, speed };
      }),
    );
  };

  const handleJumpToLine = (idx: number) => {
    setScrollTarget({ index: idx, nonce: Date.now() });
    setHighlightIdx(idx);
    window.setTimeout(() => setHighlightIdx((cur) => (cur === idx ? null : cur)), 2000);
  };

  const handlePreviewSfx = async (sfxName: string) => {
    try {
      if (sfxAudioRef.current) {
        sfxAudioRef.current.pause();
        sfxAudioRef.current = null;
      }
      const { data } = await previewAudiobookSfx(sfxName);
      const el = new Audio(data);
      sfxAudioRef.current = el;
      await el.play();
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <section className="ui-card p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--studio-border)] pb-3">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="serif-heading text-base font-bold m-0">
              有声剧本 & 角色配音表（{script.lines.length} 句）
            </h2>
            <span className="ui-badge text-[11px] inline-flex items-center gap-1">
              <ShieldCheck className="w-3 h-3 text-[var(--studio-success)]" />
              {script.mode === "teaser" ? "旁白零标签 · ≤22字短句" : "整句自然语调 · 光标拆分 · 双语情绪 · 透明拟音"}
            </span>
          </div>
          <p className="m-0 mt-1 text-xs text-[var(--studio-text-muted)]">
            光标点进句子中间点「拆分」即可一分为二换角色；每句支持选库内已有音效（句首/句尾/纯音效）并即时试听。
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <label className="inline-flex items-center gap-1 text-xs text-[var(--studio-text-secondary)]">
            <Gauge className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <select
              defaultValue=""
              onChange={(e) => {
                const v = Number(e.target.value);
                if (v > 0) applyAllSpeed(v, false);
              }}
              className="ui-select text-[11px] py-1 w-28"
            >
              <option value="" disabled>全章一键调速</option>
              {SPEED_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>{opt.label}</option>
              ))}
            </select>
          </label>

          <select
            defaultValue=""
            onChange={(e) => {
              const v = Number(e.target.value);
              if (v > 0) applyAllSpeed(v, true);
            }}
            className="ui-select text-[11px] py-1 w-24"
            title="仅批量修改旁白语速"
          >
            <option value="" disabled>仅调旁白</option>
            {SPEED_OPTIONS.map((opt) => (
              <option key={`n-${opt.value}`} value={opt.value}>{opt.label}</option>
            ))}
          </select>

          <button type="button" disabled={saving} onClick={onSave} className="ui-btn ui-btn--primary text-xs shrink-0">
            <Save className="w-3.5 h-3.5" />
            <span>保存修改</span>
          </button>

          {onToggleUpperCollapsed && (
            <button
              type="button"
              onClick={() => {
                const next = !upperCollapsed;
                onToggleUpperCollapsed();
                setCastCollapsed(next);
              }}
              className="ui-btn text-xs shrink-0"
              title="一键折叠/展开上方控制台、播放器与角色配音表，全屏专心精修台词"
            >
              {upperCollapsed ? <Minimize2 className="w-3.5 h-3.5" /> : <Maximize2 className="w-3.5 h-3.5" />}
              <span>{upperCollapsed ? "展开上方区" : "专注精修"}</span>
            </button>
          )}

          {/* 固定宽度状态位，杜绝自动保存时按钮跳动引起整页抖动 */}
          <span className="text-[10.5px] w-24 text-right font-mono shrink-0 text-[var(--studio-text-muted)]">
            {saving ? "保存中..." : hasUnsaved ? "● 待保存" : lastSavedAt ? `✓ ${lastSavedAt}` : ""}
          </span>
        </div>
      </div>

      {/* 可折叠角色配音表 */}
      <div className="space-y-2">
        <button
          type="button"
          onClick={() => setCastCollapsed((v) => !v)}
          className="flex items-center gap-1 text-xs font-semibold text-[var(--studio-text-secondary)] hover:text-[var(--studio-text)] cursor-pointer"
        >
          {castCollapsed ? <ChevronRight className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          <span>{castCollapsed ? `展开角色配音表（${script.characters.length} 位角色）` : "收起角色配音表"}</span>
        </button>
        {!castCollapsed && (
          <AudiobookCastBar
            characters={script.characters}
            lines={script.lines}
            cast={cast}
            provider={provider}
            catalog={catalog}
            onUpdateVoice={updateCastVoice}
          />
        )}
      </div>

      <SfxImportAndOverviewBar
        lines={script.lines}
        sfxCount={catalog?.sfxFileCount ?? sfxNames.length}
        onJumpToLine={handleJumpToLine}
        onPreviewSfx={(name) => void handlePreviewSfx(name)}
        onRemoveSfx={(idx) => updateLine(idx, { sfxCue: "", sfxOnly: false, sfxPosition: "auto", sfxAnchor: "" })}
        onCatalogUpdated={onCatalogUpdated}
      />

      <PretextVirtualList
        items={script.lines}
        gap={8}
        overscanPx={480}
        scrollToTarget={scrollTarget}
        getKey={(_, idx) => idx}
        estimateHeight={estimateLineHeight}
        className={`overflow-y-auto pr-1 border-t border-[var(--studio-border)] pt-3 ${upperCollapsed ? "max-h-[76vh]" : "max-h-[58vh]"}`}
        renderItem={(ln, idx) => (
          <AudiobookLineRow
            idx={idx}
            total={script.lines.length}
            line={ln}
            speakerNames={speakerNames}
            sfxNames={sfxNames}
            highlighted={highlightIdx === idx}
            isPlayingLine={lineAud.playingIdx === idx}
            isRerollingLine={lineAud.rerollingIdx === idx}
            isRemixingLine={lineAud.remixingIdx === idx}
            hasPendingRemix={lineAud.pendingRemixSet.has(idx)}
            rowRef={() => {}}
            onUpdate={(patch) => updateLine(idx, patch)}
            onSplitAt={(pos) => splitLineAt(idx, pos)}
            onInsertBelow={() => insertLineBelow(idx)}
            onMergeUp={() => mergeLineUp(idx)}
            onDelete={() => deleteLine(idx)}
            onPreviewSfx={(name) => void handlePreviewSfx(name)}
            onPlayLine={() => void lineAud.playLine(idx)}
            onRerollLine={() => void lineAud.rerollLine(idx, ln)}
            onApplyRemixLine={() => void lineAud.applyRemixLine(idx, ln)}
          />
        )}
      />
    </section>
  );
};
