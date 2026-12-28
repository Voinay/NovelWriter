/**
 * BgmTrackCardFooter.tsx —— 每首曲目卡片底部的极简 1-2 按钮栏（仅「生成 / 导入音频」+ 已有音频时的快速试听，告别多按钮堆砌）。
 */

import React, { useLayoutEffect, useState } from "react";

import { CheckCircle2, Loader2, Play, Sparkles } from "lucide-react";

import { readProjectMusicAudio } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

import type { GeneratedMusicTrack } from "../../types/music";

interface BgmTrackCardFooterProps {
  slug: string;
  existingTrack?: GeneratedMusicTrack | null;
  onOpenStudio: () => void;
  onLoadedAudio: (track: GeneratedMusicTrack) => void;
}

export const BgmTrackCardFooter: React.FC<BgmTrackCardFooterProps> = ({
  slug,
  existingTrack,
  onOpenStudio,
  onLoadedAudio,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [loadingAudio, setLoadingAudio] = useState(false);
  const [audioUrl, setAudioUrl] = useState<string | null>(existingTrack?.audioDataUrl ?? null);

  useLayoutEffect(() => {
    setAudioUrl(existingTrack?.audioDataUrl ?? null);
  }, [slug, existingTrack?.fileName, existingTrack?.audioDataUrl]);

  const handleLoadAudio = async () => {
    if (!existingTrack) return;
    setLoadingAudio(true);
    try {
      const { data } = await readProjectMusicAudio(slug, existingTrack.fileName);
      setAudioUrl(data);
      onLoadedAudio({ ...existingTrack, audioDataUrl: data });
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingAudio(false);
    }
  };

  return (
    <div className="pt-2 border-t border-[var(--studio-border)] space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          {existingTrack ? (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 text-emerald-600 dark:text-emerald-400 px-2 py-0.5 text-[11px] font-medium truncate">
              <CheckCircle2 className="w-3 h-3 shrink-0" />
              <span className="truncate">已就绪 · {existingTrack.fileName}</span>
            </span>
          ) : (
            <span className="text-[11px] text-[var(--studio-text-muted)]">
              尚未生成音频 · 支持 Lyria / Suno / MiniMax / ACE-Step / YuE
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {existingTrack && !audioUrl && (
            <button
              type="button"
              disabled={loadingAudio}
              onClick={() => void handleLoadAudio()}
              className="ui-btn py-1 px-2.5 text-[11px]"
            >
              {loadingAudio ? <Loader2 className="w-3 h-3 animate-spin" /> : <Play className="w-3 h-3" />}
              <span>试听</span>
            </button>
          )}
          <button
            type="button"
            onClick={onOpenStudio}
            className="ui-btn ui-btn--primary py-1 px-3 text-[11px]"
          >
            <Sparkles className="w-3 h-3" />
            <span>{existingTrack ? "更换模型 / 重新生成 / 上传" : "选择模型生成 / 上传音频"}</span>
          </button>
        </div>
      </div>

      {audioUrl && <audio controls src={audioUrl} className="w-full h-8" />}
    </div>
  );
};
