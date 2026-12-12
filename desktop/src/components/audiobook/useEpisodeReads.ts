/** 章节目录、工作区与试听分别核对请求序号，切章后拒绝旧回包。 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { useLatestRead } from "../../lib/useLatestRead";
import {
  fetchAudiobookWorkspace, fetchProjectAudiobooks, previewAudiobookSfx, readAudiobookAudioUri,
} from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudioTtsProvider, AudiobookEpisodeSummary, AudiobookWorkspaceBundle } from "../../types/audiobook";

export function useEpisodeReads(slug: string, chapter: number, setProvider: (value: AudioTtsProvider) => void) {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [episodes, setEpisodes] = useState<AudiobookEpisodeSummary[]>([]);
  const [workspace, updateWorkspace] = useState<AudiobookWorkspaceBundle | null>(null);
  const release = useRef<(() => void) | null>(null);
  const [playing, setPlaying] = useState<{ src: string; label: string } | null>(null);
  const scope = JSON.stringify([slug, chapter]);
  const readWorkspace = useLatestRead(scope);
  const readAudio = useLatestRead(scope);
  const setWorkspace = useCallback((value: AudiobookWorkspaceBundle) => {
    const current = readWorkspace();
    if (current() && value.script.projectSlug === slug && value.script.chapterNum === chapter) updateWorkspace(value);
  }, [readWorkspace, slug, chapter]);

  const load = useCallback(async (path: string, label: string, current: () => boolean) => {
    if (!slug || !current()) return;
    try {
      const result = await readAudiobookAudioUri(slug, path);
      if (!current()) { result.release(); return; }
      release.current?.();
      release.current = result.release;
      setPlaying({ src: result.data, label });
    } catch (err) {
      if (current()) pushToast("error", err instanceof Error ? err.message : String(err));
    }
  }, [slug, pushToast]);

  const handleLoadAudio = useCallback((path: string, label: string) =>
    load(path, label, readAudio()), [load, readAudio]);

  const refreshProjectState = useCallback(async (autoPlay = true) => {
    const current = readWorkspace();
    const audio = autoPlay ? readAudio() : () => false;
    if (!slug || !current()) return;
    try {
      const [list, saved] = await Promise.all([fetchProjectAudiobooks(slug), fetchAudiobookWorkspace(slug, chapter)]);
      if (!current()) return;
      setEpisodes(list.data);
      updateWorkspace(saved.data);
      const ep = list.data.find((item) => item.chapterNum === chapter);
      if (ep?.provider && ["breeze", "fish", "doubao", "qwen", "custom"].includes(ep.provider)) {
        setProvider(ep.provider as AudioTtsProvider);
      }
      if (!audio()) return;
      if (ep?.hasMp3 && ep.outputMp3) {
        void load(ep.outputMp3, `${ep.title}（${ep.provider ?? "mp3"} · ${ep.durationSec ?? ""}s）`, audio);
      } else {
        release.current?.(); release.current = null;
        setPlaying(null);
      }
    } catch (err) {
      if (current()) pushToast("error", err instanceof Error ? err.message : String(err));
    }
  }, [slug, chapter, load, readAudio, readWorkspace, setProvider, pushToast]);

  useLayoutEffect(() => {
    updateWorkspace(null); setPlaying(null);
    return () => { release.current?.(); release.current = null; };
  }, [scope]);
  useLayoutEffect(() => { setEpisodes([]); }, [slug]);
  useEffect(() => { void refreshProjectState(); }, [refreshProjectState]);
  return {
    episodes, workspace, setWorkspace, refreshProjectState, handleLoadAudio,
    playingSrc: playing?.src ?? null, playingLabel: playing?.label ?? "",
  };
}

export function useSfxPreview(slug: string, chapter: number) {
  const scope = JSON.stringify([slug, chapter]);
  const begin = useLatestRead(scope);
  const audio = useRef<HTMLAudioElement | null>(null);
  const pushToast = useStudioStore((s) => s.pushToast);
  useLayoutEffect(() => () => { audio.current?.pause(); audio.current = null; }, [scope]);
  return async (name: string) => {
    const current = begin();
    audio.current?.pause();
    try {
      const { data } = await previewAudiobookSfx(name);
      if (!current()) return;
      const el = new Audio(data);
      audio.current = el;
      await el.play();
    } catch (err) {
      if (current()) pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };
}
