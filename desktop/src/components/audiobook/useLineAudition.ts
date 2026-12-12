/**
 * useLineAudition.ts —— 单句缓存回放、不换音色换种重读、与零配音复混替换整章 Hook。
 */

import { useCallback, useEffect, useRef, useState } from "react";

import { readAudiobookLineAudio, rerollAudiobookLine } from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudioTtsProvider, AudiobookLine } from "../../types/audiobook";

interface UseLineAuditionArgs {
  slug: string;
  chapterNum: number;
  provider: AudioTtsProvider;
  onChapterRemixed?: (outputMp3: string, durationSec: number) => void;
}

export function useLineAudition({ slug, chapterNum, provider, onChapterRemixed }: UseLineAuditionArgs) {
  const pushToast = useStudioStore((s) => s.pushToast);
  const sequence = useRef(0);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  const [playingIdx, setPlayingIdx] = useState<number | null>(null);
  const [rerollingIdx, setRerollingIdx] = useState<number | null>(null);
  const [remixingIdx, setRemixingIdx] = useState<number | null>(null);
  const [pendingRemixSet, setPendingRemixSet] = useState<Set<number>>(() => new Set());

  const stopPlayback = useCallback(() => {
    ++sequence.current;
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }
    setPlayingIdx(null);
  }, []);

  useEffect(() => stopPlayback, [stopPlayback, slug, chapterNum, provider]);

  const playDataUrl = useCallback(
    async (idx: number, dataUrl: string) => {
      stopPlayback();
      const el = new Audio(dataUrl);
      audioRef.current = el;
      setPlayingIdx(idx);
      el.onended = el.onerror = () => { if (audioRef.current === el) setPlayingIdx(null); };
      await el.play();
    },
    [stopPlayback],
  );

  const playLine = useCallback(
    async (idx: number) => {
      if (playingIdx === idx) {
        stopPlayback();
        return;
      }
      const request = ++sequence.current;
      try {
        const { data } = await readAudiobookLineAudio({ slug, chapterNum, lineIndex: idx, provider });
        if (request === sequence.current) await playDataUrl(idx, data.audioDataUrl);
      } catch (err) {
        pushToast("error", err instanceof Error ? err.message : String(err));
      }
    },
    [playingIdx, stopPlayback, slug, chapterNum, provider, playDataUrl, pushToast],
  );

  const rerollLine = useCallback(
    async (idx: number, line: AudiobookLine) => {
      if (rerollingIdx !== null || remixingIdx !== null) return;
      stopPlayback();
      const request = sequence.current;
      setRerollingIdx(idx);
      try {
        const { data } = await rerollAudiobookLine({
          slug,
          chapterNum,
          lineIndex: idx,
          updatedLine: line,
          provider,
          remixChapter: false,
          remixOnly: false,
        });
        setPendingRemixSet((prev) => {
          const next = new Set(prev);
          next.add(idx);
          return next;
        });
        pushToast("success", `第 #${idx + 1} 句已按原音色重读（seed ${data.seedUsed}），满意后点「替换进整章」`);
        if (request === sequence.current) await playDataUrl(idx, data.audioDataUrl);
      } catch (err) {
        pushToast("error", `[${provider}] 重读失败：${err instanceof Error ? err.message : String(err)}`);
      } finally {
        setRerollingIdx(null);
      }
    },
    [rerollingIdx, remixingIdx, stopPlayback, slug, chapterNum, provider, pushToast, playDataUrl],
  );

  const applyRemixLine = useCallback(
    async (idx: number, line: AudiobookLine) => {
      if (rerollingIdx !== null || remixingIdx !== null) return;
      stopPlayback();
      setRemixingIdx(idx);
      try {
        const { data } = await rerollAudiobookLine({
          slug,
          chapterNum,
          lineIndex: idx,
          updatedLine: line,
          provider,
          remixChapter: true,
          remixOnly: true,
        });
        setPendingRemixSet(new Set());
        if (data.remixedOutputMp3) {
          onChapterRemixed?.(data.remixedOutputMp3, data.remixedDurationSec ?? 0);
        }
        pushToast("success", `已将最新第 #${idx + 1} 句无损替换进整章成品（${data.remixedDurationSec ?? ""}s）`);
      } catch (err) {
        pushToast("error", `[${provider}] 重读失败：${err instanceof Error ? err.message : String(err)}`);
      } finally {
        setRemixingIdx(null);
      }
    },
    [rerollingIdx, remixingIdx, stopPlayback, slug, chapterNum, provider, onChapterRemixed, pushToast],
  );

  return {
    playingIdx,
    rerollingIdx,
    remixingIdx,
    pendingRemixSet,
    playLine,
    rerollLine,
    applyRemixLine,
  };
}
