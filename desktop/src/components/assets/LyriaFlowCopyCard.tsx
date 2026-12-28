/**
 * LyriaFlowCopyCard.tsx —— Google Lyria 4 / Google Flow Music 纯英文分块复制卡片。
 *
 * 将风格提示词、参数设置、参考音色说明（含本地参考干声路径）与英文分段歌词拆分为独立的一键复制区，
 * 方便直接粘贴到 Google Flow Music（免费每日额度 + 支持上传参考人声）或用于 Lyria 4 API。
 */

import React from "react";

import { Copy, FileAudio, Loader2, RefreshCw } from "lucide-react";

import { useStudioStore } from "../../store/useStudioStore";

import type { LyriaEnglishPack } from "../../types/music";

interface LyriaFlowCopyCardProps {
  pack: LyriaEnglishPack;
  loading: boolean;
  onRefresh: () => void;
  onUseForApi?: (styleEn: string, lyricsEn: string) => void;
}

export const LyriaFlowCopyCard: React.FC<LyriaFlowCopyCardProps> = ({
  pack,
  loading,
  onRefresh,
  onUseForApi,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);

  const copyText = (text: string, label: string) => {
    void navigator.clipboard.writeText(text);
    pushToast("success", `Copied ${label} (English)`);
  };

  return (
    <div className="rounded-md bg-[var(--studio-surface)] border border-[var(--studio-accent)]/40 p-2.5 space-y-2 text-[11px]">
      <div className="flex flex-wrap items-center justify-between gap-1.5 pb-1 border-b border-[var(--studio-border)]">
        <span className="font-semibold text-[var(--studio-accent)]">
          🎹 Google Lyria 4 / Flow Music (English Pack) · {pack.titleEn}
        </span>
        <div className="flex items-center gap-1">
          {onUseForApi && (
            <button
              type="button"
              onClick={() => onUseForApi(pack.stylePromptEn, pack.isInstrumental ? "" : pack.lyricsEn)}
              className="ui-btn py-0.5 px-2 text-[10.5px]"
              title="Fill translated English prompt & lyrics into the API draft"
            >
              Use in API
            </button>
          )}
          <button
            type="button"
            disabled={loading}
            onClick={onRefresh}
            className="ui-btn py-0.5 px-2 text-[10.5px]"
          >
            {loading ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
            <span>Re-translate</span>
          </button>
          <button
            type="button"
            onClick={() => copyText(pack.fullCopyBundleEn, "Full Flow Music Bundle")}
            className="ui-btn ui-btn--primary py-0.5 px-2 text-[10.5px]"
          >
            <Copy className="w-3 h-3" /> Copy All
          </button>
        </div>
      </div>

      {/* 1. Style & Production Prompt */}
      <div className="space-y-1">
        <div className="flex items-center justify-between">
          <span className="font-semibold text-[var(--studio-text)]">1. Style & Production Prompt (EN)</span>
          <button type="button" onClick={() => copyText(pack.stylePromptEn, "Style Prompt")} className="ui-btn py-0.5 px-1.5 text-[10px]">
            <Copy className="w-2.5 h-2.5" /> Copy
          </button>
        </div>
        <textarea readOnly rows={2} value={pack.stylePromptEn} className="ui-textarea text-[11px] font-sans" />
      </div>

      {/* 2. Settings + 3. Reference Voice */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
        <div className="space-y-1">
          <div className="flex items-center justify-between">
            <span className="font-semibold text-[var(--studio-text)]">2. Settings (EN)</span>
            <button type="button" onClick={() => copyText(pack.settingsEn, "Settings")} className="ui-btn py-0.5 px-1.5 text-[10px]">
              <Copy className="w-2.5 h-2.5" /> Copy
            </button>
          </div>
          <textarea readOnly rows={3} value={pack.settingsEn} className="ui-textarea text-[10.5px] font-mono" />
        </div>

        <div className="space-y-1">
          <div className="flex items-center justify-between">
            <span className="font-semibold text-[var(--studio-text)]">3. Reference Voice (EN)</span>
            <button type="button" onClick={() => copyText(pack.referenceVoiceEn, "Reference Voice")} className="ui-btn py-0.5 px-1.5 text-[10px]">
              <Copy className="w-2.5 h-2.5" /> Copy
            </button>
          </div>
          <textarea readOnly rows={3} value={pack.referenceVoiceEn} className="ui-textarea text-[10.5px]" />
        </div>
      </div>

      {pack.referenceAudioAbsPath && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded bg-[var(--studio-elevated)] px-2 py-1 border border-[var(--studio-border)]">
          <span className="flex items-center gap-1.5 truncate text-[10.5px] text-[var(--studio-text-secondary)]" title={pack.referenceAudioAbsPath}>
            <FileAudio className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
            <span className="truncate">Upload to Flow Music: {pack.referenceAudioRelPath}</span>
          </span>
          <button
            type="button"
            onClick={() => copyText(pack.referenceAudioAbsPath, "Reference Audio File Path")}
            className="ui-btn py-0.5 px-1.5 text-[10px] shrink-0"
          >
            <Copy className="w-2.5 h-2.5" /> Copy Path
          </button>
        </div>
      )}

      {/* 4. English Lyrics */}
      {!pack.isInstrumental && (
        <div className="space-y-1">
          <div className="flex items-center justify-between">
            <span className="font-semibold text-[var(--studio-text)]">4. Lyrics (EN)</span>
            <button type="button" onClick={() => copyText(pack.lyricsEn, "English Lyrics")} className="ui-btn py-0.5 px-1.5 text-[10px]">
              <Copy className="w-2.5 h-2.5" /> Copy
            </button>
          </div>
          <textarea readOnly rows={5} value={pack.lyricsEn} className="ui-textarea text-[11px] font-mono leading-relaxed" />
        </div>
      )}
    </div>
  );
};
