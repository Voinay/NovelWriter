/**
 * BgmTrackStudioModal.tsx —— 专注的单曲生曲与上传弹窗（主页面直接阅读/编辑曲风、参数与歌词，弹窗内专注选择五大家族模型直接生成或网页复制包 + 上传回传）。
 */

import React, { useEffect, useMemo } from "react";

import { Music, X } from "lucide-react";

import { BgmModelStudioPanel } from "./BgmModelStudioPanel";

import type {
  CharacterVoiceEntry,
  GeneratedMusicTrack,
  MaskedMusicSettings,
  MusicDirection,
  MusicPromptIntent,
} from "../../types";

type BedEntry = NonNullable<MusicDirection["pure_instrumental_beds"]>[number];
type VocalSongEntry = NonNullable<MusicDirection["character_vocal_songs"]>[number];

export interface ActiveTrackModalTarget {
  kind: "bed" | "song";
  directionIndex: number;
  itemIndex: number;
  durationSec?: number;
}

interface BgmTrackStudioModalProps {
  slug: string;
  direction: MusicDirection;
  kind: "bed" | "song";
  itemIndex: number;
  durationSec?: number;
  bed?: BedEntry;
  song?: VocalSongEntry;
  voiceCharacters: CharacterVoiceEntry[];
  musicCfg: MaskedMusicSettings | null;
  existingTrack?: GeneratedMusicTrack | null;
  onClose: () => void;
  onGenerated: (track: GeneratedMusicTrack) => void;
}

export const BgmTrackStudioModal: React.FC<BgmTrackStudioModalProps> = ({
  slug,
  direction,
  kind,
  itemIndex,
  durationSec,
  bed,
  song,
  voiceCharacters,
  musicCfg,
  existingTrack,
  onClose,
  onGenerated,
}) => {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const trackId =
    kind === "bed"
      ? (bed?.track_id || `dir_${direction.direction_id}_bed_${itemIndex + 1}`)
      : `dir_${direction.direction_id}_song_${itemIndex + 1}`;
  const title =
    kind === "bed"
      ? (bed?.title ?? `BGM #${itemIndex + 1}`)
      : (song?.title ?? song?.song_title ?? `主题曲 #${itemIndex + 1}`);
  const singerName = (song?.singer_character ?? song?.vocal_character ?? "").trim();

  const intent: MusicPromptIntent = useMemo(() => {
    if (kind === "bed" && bed) {
      return {
        title: bed.title,
        styleDescription: bed.suno_api?.payload?.style ?? bed.minimax_music_api?.payload?.prompt ?? "",
        instruments: direction.musical_dna?.lead_instruments ?? [],
        mood: bed.usage_scenario ?? direction.direction_name,
        bpm: bed.bpm ?? direction.musical_dna?.default_bpm ?? 108,
        keyAndMode: direction.musical_dna?.key_and_mode ?? "",
        isInstrumental: true,
        lyrics: "",
        vocalPersona: "",
        durationSec: durationSec ?? 45,
      };
    }
    const matched = voiceCharacters.find((c) => c.name.trim() === singerName) ?? null;
    const persona = matched
      ? [matched.singing_vocal_tags, matched.voice_design_prompt, matched.gender].filter(Boolean).join(", ")
      : singerName;
    return {
      title,
      styleDescription:
        song?.suno_api?.payload?.style ??
        song?.minimax_music_api?.payload?.prompt ??
        direction.musical_dna?.style_anchor_en ??
        direction.direction_name,
      instruments: direction.musical_dna?.lead_instruments ?? [],
      mood: direction.direction_name,
      bpm: direction.musical_dna?.default_bpm ?? 108,
      keyAndMode: direction.musical_dna?.key_and_mode ?? "",
      isInstrumental: false,
      lyrics: song?.lyrics ?? song?.lyrics_structured ?? "",
      vocalPersona: persona,
      durationSec: durationSec ?? 60,
      vocalLanguage: matched?.language_or_dialect ?? matched?.dialect_tag ?? "",
      referenceAudioRelPath:
        matched?.singing_reference_audio?.rel_path || matched?.local_reference_audio?.rel_path || "",
    };
  }, [kind, bed, song, title, singerName, durationSec, direction, voiceCharacters]);

  return (
    <div
      className="fixed inset-0 z-50 bg-black/55 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-3xl max-h-[86vh] flex flex-col rounded-xl bg-[var(--studio-surface)] border border-[var(--studio-border)] shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between gap-2 px-4 py-3 border-b border-[var(--studio-border)] bg-[var(--studio-elevated)]">
          <div className="flex items-center gap-2 min-w-0">
            <Music className="w-4 h-4 text-[var(--studio-accent)] shrink-0" />
            <span className="font-bold text-sm truncate">{title}</span>
            <span className="ui-badge text-[10px] shrink-0">方向 {direction.direction_id}</span>
            <span className="text-[11px] text-[var(--studio-text-muted)] truncate">
              {kind === "bed" ? `纯音乐 · ${intent.bpm ?? 108} BPM` : `人声主题曲${singerName ? ` · ${singerName}` : ""}`}
            </span>
          </div>
          <button type="button" onClick={onClose} className="ui-btn ui-btn--ghost p-1.5" title="关闭弹窗 (Esc)">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="ui-scroll flex-1 p-4">
          <BgmModelStudioPanel
            slug={slug}
            trackId={trackId}
            intent={intent}
            musicCfg={musicCfg}
            existingTrack={existingTrack}
            onGenerated={onGenerated}
          />
        </div>
      </div>
    </div>
  );
};
