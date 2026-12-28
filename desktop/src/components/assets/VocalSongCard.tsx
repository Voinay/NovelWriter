/**
 * VocalSongCard.tsx —— 角色音色主题曲编辑与生成卡片（统一工作台主题 + AI 重写曲风歌词 + 20s 长参考干声合成）。
 */

import React, { useMemo, useState } from "react";

import { CheckCircle2, Info, Loader2, Mic, RefreshCw, Sparkles } from "lucide-react";

import { BgmTrackCardFooter } from "./BgmTrackCardFooter";
import { BgmTrackGenerateBar, type SelectedMusicTarget } from "./BgmTrackGenerateBar";

import { regenerateVocalSong, synthesizeLongVocalReference } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

import type {
  CharacterVoiceEntry,
  GeneratedMusicTrack,
  MusicDirection,
} from "../../types";

type VocalSongEntry = NonNullable<MusicDirection["character_vocal_songs"]>[number];

interface VocalSongCardProps {
  slug: string;
  direction: MusicDirection;
  songIndex: number;
  song: VocalSongEntry;
  voiceCharacters: CharacterVoiceEntry[];
  target: SelectedMusicTarget | null;
  existingTrack?: GeneratedMusicTrack | null;
  hideGenerateBar?: boolean;
  onOpenStudio?: (durationSec: number) => void;
  onChangeSong: (next: VocalSongEntry) => void;
  onGenerated: (track: GeneratedMusicTrack) => void;
}

const DURATION_OPTIONS = [30, 45, 60, 90, 120];

export const VocalSongCard: React.FC<VocalSongCardProps> = ({
  slug,
  direction,
  songIndex,
  song,
  voiceCharacters,
  target,
  existingTrack,
  hideGenerateBar = false,
  onOpenStudio,
  onChangeSong,
  onGenerated,
}) => {
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [durationSec, setDurationSec] = useState(60);
  const [regenOpen, setRegenOpen] = useState(false);
  const [regenNote, setRegenNote] = useState("");
  const [regening, setRegening] = useState(false);
  const [extendingRef, setExtendingRef] = useState(false);

  const singerName = (song.singer_character ?? song.vocal_character ?? "").trim();
  const matchedChar = useMemo(() => {
    if (!singerName) return null;
    return (
      voiceCharacters.find((c) => c.name.trim() === singerName) ??
      voiceCharacters.find(
        (c) => singerName.includes(c.name.trim()) || c.name.trim().includes(singerName),
      ) ??
      null
    );
  }, [singerName, voiceCharacters]);

  const lyr = song.lyrics ?? song.lyrics_structured ?? "";
  const styleStr =
    song.suno_api?.payload?.style ??
    song.minimax_music_api?.payload?.prompt ??
    direction.musical_dna?.style_anchor_en ??
    direction.direction_name;

  const longRefRel = matchedChar?.singing_reference_audio?.rel_path ?? "";
  const shortRefRel = matchedChar?.local_reference_audio?.rel_path ?? "";
  const refRelPath = longRefRel || shortRefRel;
  const longRefSec = matchedChar?.singing_reference_audio?.duration_sec ?? 20;

  const resolvedVocalPersona = useMemo(() => {
    if (!matchedChar) return singerName;
    const parts = [
      matchedChar.singing_vocal_tags?.trim(),
      matchedChar.voice_design_prompt?.trim(),
      matchedChar.gender?.trim(),
      matchedChar.language_or_dialect?.trim() || matchedChar.dialect_tag?.trim(),
    ].filter(Boolean);
    return parts.length > 0 ? parts.join("，") : matchedChar.name;
  }, [matchedChar, singerName]);

  const vocalLang = matchedChar?.language_or_dialect ?? matchedChar?.dialect_tag ?? "";
  const selectVal = matchedChar ? matchedChar.character_id : "__custom__";

  const updateStyle = (val: string) => {
    onChangeSong({
      ...song,
      suno_api: { payload: { ...song.suno_api?.payload, style: val } },
      minimax_music_api: { payload: { ...song.minimax_music_api?.payload, prompt: val } },
    });
  };

  const handleRegenerateLyrics = async () => {
    setRegening(true);
    try {
      const { data, timestamp } = await regenerateVocalSong({
        slug,
        directionId: direction.direction_id,
        songIndex,
        singerName: matchedChar?.name ?? singerName,
        userNote: regenNote.trim(),
      });
      applyUpdatedDetail(data, timestamp);
      setRegenOpen(false);
      setRegenNote("");
      pushToast("success", "已重新创作曲风与歌词（原生英文 [...] 动态标签，绝不误唱）！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setRegening(false);
    }
  };

  const handleSynthesizeLongRef = async () => {
    if (!matchedChar) return;
    setExtendingRef(true);
    try {
      const { data, timestamp } = await synthesizeLongVocalReference(slug, matchedChar.character_id);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", `已为「${matchedChar.name}」合成 ~20s 长参考干声 WAV（ACE-Step / Suno Persona 可用）！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setExtendingRef(false);
    }
  };

  return (
    <div className="p-3 rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 pb-1.5 border-b border-[var(--studio-border)]">
        <span className="font-semibold text-xs text-[var(--studio-text)]">
          主题曲 #{songIndex + 1} · {song.title ?? song.song_title ?? "未命名"}
        </span>
        <button
          type="button"
          onClick={() => setRegenOpen((v) => !v)}
          className="ui-btn py-1 px-2.5 text-[11px]"
        >
          <Sparkles className="w-3 h-3 text-[var(--studio-accent)]" />
          <span>{regenOpen ? "收起重写" : "✨ AI 重写歌词与曲风"}</span>
        </button>
      </div>

      {regenOpen && (
        <div className="flex items-center gap-1.5 p-2 rounded-md bg-[var(--studio-surface)] border border-[var(--studio-accent)]">
          <input
            value={regenNote}
            onChange={(e) => setRegenNote(e.target.value)}
            placeholder="输入想换的主题曲风格或改词要求（如：副歌更燃、改成港片烟嗓摇滚、加吐槽反讽感）"
            className="ui-input py-1 px-2 text-xs flex-1 min-w-0"
          />
          <button
            type="button"
            disabled={regening}
            onClick={() => void handleRegenerateLyrics()}
            className="ui-btn ui-btn--primary py-1 px-2.5 text-xs shrink-0"
          >
            {regening ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
            <span>{regening ? "重写中..." : "立即重写"}</span>
          </button>
        </div>
      )}

      <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
        <input
          value={song.title ?? song.song_title ?? ""}
          onChange={(e) => onChangeSong({ ...song, title: e.target.value })}
          placeholder="歌曲标题"
          className="ui-input py-1 text-xs sm:col-span-5"
        />
        <select
          value={selectVal}
          onChange={(e) => {
            const picked = voiceCharacters.find((c) => c.character_id === e.target.value);
            onChangeSong({ ...song, singer_character: picked ? picked.name : "" });
          }}
          className="ui-select py-1 text-xs sm:col-span-4"
          title="从 ④ 角色音色库选择演唱角色，自动绑定声线与参考音频"
        >
          {voiceCharacters.map((c) => (
            <option key={c.character_id} value={c.character_id}>
              {c.singing_reference_audio?.rel_path ? "🌟 " : c.local_reference_audio?.rel_path ? "🟢 " : "🟡 "}
              {c.name}（{c.gender || "角色"}）
            </option>
          ))}
          <option value="__custom__">✏️ 自定义 / 临时演唱角色</option>
        </select>
        <select
          value={durationSec}
          onChange={(e) => setDurationSec(Number(e.target.value))}
          className="ui-select py-1 text-xs sm:col-span-3"
          title="目标生成时长（秒）"
        >
          {DURATION_OPTIONS.map((sec) => (
            <option key={sec} value={sec}>时长 {sec}s</option>
          ))}
        </select>
      </div>

      {selectVal === "__custom__" && (
        <input
          value={singerName}
          onChange={(e) => onChangeSong({ ...song, singer_character: e.target.value })}
          placeholder="输入自定义声线描述（如：清冷少年男声 / 微哑女声）"
          className="ui-input py-1 text-xs"
        />
      )}

      {/* 音色绑定状态 + 一键扩展 20s 长参考干声 */}
      <div className="rounded-md bg-[var(--studio-surface)] border border-[var(--studio-border)] px-2.5 py-2 text-[11px] space-y-1">
        <div className="flex flex-wrap items-center justify-between gap-2">
          {matchedChar && longRefRel ? (
            <span className="text-emerald-600 dark:text-emerald-400 inline-flex items-center gap-1 font-medium">
              <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
              已就绪「{matchedChar.name}」{longRefSec}s 长参考干声（拉满 ACE-Step 20s & Suno Persona 门槛）
            </span>
          ) : matchedChar && shortRefRel ? (
            <span className="text-emerald-600 dark:text-emerald-400 inline-flex items-center gap-1 font-medium">
              <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
              已附带「{matchedChar.name}」短参考音（建议点右侧一键扩为 20s 长干声提升稳定度）
            </span>
          ) : matchedChar ? (
            <span className="text-amber-600 dark:text-amber-400 inline-flex items-center gap-1">
              <Info className="w-3.5 h-3.5 shrink-0" />
              当前仅文字声线描述，可点右侧用本地 Breeze 合成 20s 长参考干声
            </span>
          ) : (
            <span className="text-[var(--studio-text-muted)] inline-flex items-center gap-1">
              <Info className="w-3.5 h-3.5 shrink-0" />
              未匹配角色音色库成员，将按文字声线提示生成
            </span>
          )}

          {matchedChar && (
            <button
              type="button"
              disabled={extendingRef}
              onClick={() => void handleSynthesizeLongRef()}
              className="ui-btn py-0.5 px-2 text-[11px] shrink-0"
              title="复用本地 Breeze-TTS-2 念一段约 20 秒干净干声 WAV，供 ACE-Step 与 Suno Persona 参考"
            >
              {extendingRef ? <Loader2 className="w-3 h-3 animate-spin" /> : <Mic className="w-3 h-3" />}
              <span>{extendingRef ? "合成 20s 干声中..." : longRefRel ? "重录 20s 参考干声" : "合成 20s 长参考干声"}</span>
            </button>
          )}
        </div>
        {matchedChar && (
          <div className="text-[var(--studio-text-muted)] truncate">
            声线特征：{resolvedVocalPersona}
          </div>
        )}
      </div>

      {/* 曲风与编曲设定 */}
      <div className="space-y-1">
        <label className="text-[11px] font-medium text-[var(--studio-text-muted)] block">
          曲风与编曲提示词（乐器、节奏、情绪质感，可直接手改）：
        </label>

        <textarea
          rows={2}
          value={styleStr}
          onChange={(e) => updateStyle(e.target.value)}
          placeholder="例如：国风古韵电音流行，主奏古筝+电吉他，副歌情绪张力拉满..."
          className="ui-textarea text-xs"
        />
      </div>

      <div className="space-y-1">
        <label className="text-[11px] font-medium text-[var(--studio-text-muted)] block">
          歌词（推荐英文 [Verse]/[Chorus]/[Build-up - guitar swell]，中文演奏括号发送前也会自动转译防误唱）：
        </label>
        <textarea
          rows={5}
          value={lyr}
          onChange={(e) => onChangeSong({ ...song, lyrics: e.target.value })}
          className="ui-textarea text-xs"
        />
      </div>

      {onOpenStudio ? (
        <BgmTrackCardFooter
          slug={slug}
          existingTrack={existingTrack}
          onOpenStudio={() => onOpenStudio(durationSec)}
          onLoadedAudio={onGenerated}
        />
      ) : !hideGenerateBar ? (
        <BgmTrackGenerateBar
          slug={slug}
          trackId={`dir_${direction.direction_id}_song_${songIndex + 1}`}
          target={target}
          existingTrack={existingTrack}
          onGenerated={onGenerated}
          intent={{
            title: song.title ?? song.song_title ?? `主题曲${songIndex + 1}`,
            styleDescription: styleStr,
            instruments: direction.musical_dna?.lead_instruments ?? [],
            mood: direction.direction_name,
            bpm: direction.musical_dna?.default_bpm ?? 108,
            keyAndMode: direction.musical_dna?.key_and_mode ?? "",
            isInstrumental: false,
            lyrics: lyr,
            vocalPersona: resolvedVocalPersona,
            durationSec,
            vocalLanguage: vocalLang,
            referenceAudioRelPath: refRelPath,
          }}
        />
      ) : null}
    </div>
  );
};
