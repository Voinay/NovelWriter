/**
 * BgmBedCard.tsx —— 单首纯音乐循环底床（BGM）可编辑卡片（支持改曲名、AI 重写提示词、删改与生成试听）。
 */

import React, { useState } from "react";

import { Copy, Loader2, RefreshCw, Sparkles, Trash2 } from "lucide-react";

import { BgmTrackCardFooter } from "./BgmTrackCardFooter";
import { BgmTrackGenerateBar, type SelectedMusicTarget } from "./BgmTrackGenerateBar";

import { regenerateBgmBed } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

import type { GeneratedMusicTrack, MusicDirection } from "../../types";

type BedEntry = NonNullable<MusicDirection["pure_instrumental_beds"]>[number];

interface BgmBedCardProps {
  slug: string;
  direction: MusicDirection;
  bedIndex: number;
  bed: BedEntry;
  target: SelectedMusicTarget | null;
  existingTrack?: GeneratedMusicTrack | null;
  hideGenerateBar?: boolean;
  onOpenStudio?: () => void;
  onChangeBed: (next: BedEntry) => void;
  onDeleteBed: () => void;
  onGenerated: (track: GeneratedMusicTrack) => void;
}

export const BgmBedCard: React.FC<BgmBedCardProps> = ({
  slug,
  direction,
  bedIndex,
  bed,
  target,
  existingTrack,
  hideGenerateBar = false,
  onOpenStudio,
  onChangeBed,
  onDeleteBed,
  onGenerated,
}) => {
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [regenOpen, setRegenOpen] = useState(false);
  const [regenNote, setRegenNote] = useState("");
  const [regening, setRegening] = useState(false);

  const trackId = bed.track_id || `dir_${direction.direction_id}_bed_${bedIndex + 1}`;
  const styleStr = bed.suno_api?.payload?.style ?? bed.minimax_music_api?.payload?.prompt ?? "";

  const updateStyle = (val: string) => {
    onChangeBed({
      ...bed,
      suno_api: { payload: { ...bed.suno_api?.payload, style: val } },
      minimax_music_api: { payload: { ...bed.minimax_music_api?.payload, prompt: val } },
    });
  };

  const handleRegenerateBed = async () => {
    setRegening(true);
    try {
      const { data, timestamp } = await regenerateBgmBed({
        slug,
        directionId: direction.direction_id,
        bedIndex,
        userNote: regenNote.trim(),
      });
      applyUpdatedDetail(data, timestamp);
      setRegenOpen(false);
      setRegenNote("");
      pushToast("success", "已按要求 AI 重写该首纯音乐底曲提示词！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setRegening(false);
    }
  };

  return (
    <div className="p-3 rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-1.5">
        <div className="flex items-center gap-1.5 flex-1 min-w-0">
          <input
            value={bed.title}
            onChange={(e) => onChangeBed({ ...bed, title: e.target.value })}
            placeholder="曲目名称"
            className="ui-input py-1 px-2 text-xs font-semibold flex-1 min-w-0"
          />
          <input
            type="number"
            value={bed.bpm ?? direction.musical_dna?.default_bpm ?? 108}
            onChange={(e) => onChangeBed({ ...bed, bpm: Number(e.target.value) })}
            title="BPM 节拍"
            className="ui-input py-1 px-1.5 text-xs font-mono text-center w-16 shrink-0"
          />
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => setRegenOpen((v) => !v)}
            className="ui-btn py-1 px-2 text-[11px]"
            title="输入新风格要求，让 AI 重写这首 BGM 的曲名与生曲提示词"
          >
            <Sparkles className="w-3 h-3 text-[var(--studio-accent)]" />
            <span>{regenOpen ? "收起" : "AI 重写提示词"}</span>
          </button>
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard.writeText(JSON.stringify(bed, null, 2));
              pushToast("success", `已复制 ${bed.title} API 参数`);
            }}
            className="ui-btn py-1 px-2 text-[11px]"
            title="复制 API JSON 参数"
          >
            <Copy className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={onDeleteBed}
            className="ui-btn ui-btn--ghost p-1 text-[var(--studio-danger)]"
            title="删除该首底曲"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <input
        value={bed.usage_scenario ?? ""}
        onChange={(e) => onChangeBed({ ...bed, usage_scenario: e.target.value })}
        placeholder="适用剧情场景（如：开篇日常喜剧铺底 / 深夜调查悬疑张力）"
        className="ui-input py-1 px-2 text-[11px]"
      />

      {regenOpen && (
        <div className="flex items-center gap-1.5 p-2 rounded-md bg-[var(--studio-surface)] border border-[var(--studio-accent)]">
          <input
            value={regenNote}
            onChange={(e) => setRegenNote(e.target.value)}
            placeholder="输入想换的 BGM 风格（如：改为深夜低频悬疑弦乐，去掉民俗唢呐，偏冷峻克制）"
            className="ui-input py-1 px-2 text-xs flex-1 min-w-0"
          />
          <button
            type="button"
            disabled={regening}
            onClick={() => void handleRegenerateBed()}
            className="ui-btn ui-btn--primary py-1 px-2.5 text-xs shrink-0"
          >
            {regening ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
            <span>{regening ? "重写中..." : "立即重写"}</span>
          </button>
        </div>
      )}

      <textarea
        rows={2}
        value={styleStr}
        onChange={(e) => updateStyle(e.target.value)}
        placeholder="纯器乐生曲提示词（乐器、节奏、质感；可直接手改）"
        className="ui-textarea text-xs"
      />

      {onOpenStudio ? (
        <BgmTrackCardFooter
          slug={slug}
          existingTrack={existingTrack}
          onOpenStudio={onOpenStudio}
          onLoadedAudio={onGenerated}
        />
      ) : !hideGenerateBar ? (
        <BgmTrackGenerateBar
          slug={slug}
          trackId={trackId}
          target={target}
          existingTrack={existingTrack}
          onGenerated={onGenerated}
          intent={{
            title: bed.title,
            styleDescription: styleStr,
            instruments: direction.musical_dna?.lead_instruments ?? [],
            mood: bed.usage_scenario ?? direction.direction_name,
            bpm: bed.bpm ?? direction.musical_dna?.default_bpm ?? 108,
            keyAndMode: direction.musical_dna?.key_and_mode ?? "",
            isInstrumental: true,
            lyrics: "",
            vocalPersona: "",
            durationSec: 45,
          }}
        />
      ) : null}
    </div>
  );
};
