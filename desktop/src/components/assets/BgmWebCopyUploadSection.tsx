/**
 * BgmWebCopyUploadSection.tsx —— 外部网页生曲提示词复制包（含 Google Flow Music 纯英文包）+ 成品音频上传回传区块。
 */

import React, { useRef } from "react";

import { Copy, FileAudio, Languages, Loader2, Upload } from "lucide-react";

import { type ModelFamilyMeta } from "./bgmModelRouting";
import { LyriaFlowCopyCard } from "./LyriaFlowCopyCard";

import { useStudioStore } from "../../store/useStudioStore";

import type {
  CompiledMusicPrompt,
  GeneratedMusicTrack,
  LyriaEnglishPack,
  MusicPromptIntent,
} from "../../types/music";

interface BgmWebCopyUploadSectionProps {
  familyMeta: ModelFamilyMeta;
  intent: MusicPromptIntent;
  lyriaPack: LyriaEnglishPack | null;
  lyriaLoading: boolean;
  compiled: CompiledMusicPrompt | null;
  compiling: boolean;
  uploading: boolean;
  existingTrack?: GeneratedMusicTrack | null;
  onTranslateLyria: () => void;
  onUploadFile: (e: React.ChangeEvent<HTMLInputElement>) => void;
}

export const BgmWebCopyUploadSection: React.FC<BgmWebCopyUploadSectionProps> = ({
  familyMeta,
  intent,
  lyriaPack,
  lyriaLoading,
  compiled,
  compiling,
  uploading,
  existingTrack,
  onTranslateLyria,
  onUploadFile,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const uploadRef = useRef<HTMLInputElement | null>(null);

  const copyText = (text: string, label: string) => {
    void navigator.clipboard.writeText(text);
    pushToast("success", `已复制 ${label}`);
  };

  return (
    <div className="space-y-3">
      {familyMeta.id === "lyria" ? (
        !lyriaPack ? (
          <div className="rounded-lg border border-dashed border-[var(--studio-border)] p-5 text-center space-y-2.5">
            <p className="m-0 text-xs text-[var(--studio-text-secondary)]">{familyMeta.webHint}</p>
            <button
              type="button"
              disabled={lyriaLoading}
              onClick={onTranslateLyria}
              className="ui-btn ui-btn--primary text-xs"
            >
              {lyriaLoading ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Languages className="w-3.5 h-3.5" />}
              <span>{lyriaLoading ? "正在转译纯英文..." : "生成纯英文 Flow Music 复制包"}</span>
            </button>
          </div>
        ) : (
          <LyriaFlowCopyCard pack={lyriaPack} loading={lyriaLoading} onRefresh={onTranslateLyria} />
        )
      ) : (
        <div className="space-y-2.5">
          <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-semibold text-[var(--studio-accent)]">
                📋 {familyMeta.webLabel} 专属提示词包
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={lyriaLoading}
                  onClick={onTranslateLyria}
                  className="ui-btn py-0.5 px-2 text-[11px]"
                  title="将中文曲风、设置与歌词整体改写为地道纯英文版本"
                >
                  {lyriaLoading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Languages className="w-3 h-3" />}
                  <span>{lyriaPack ? "刷新纯英文版 (EN)" : "生成纯英文版 (EN)"}</span>
                </button>
                {compiled && (
                  <button
                    type="button"
                    onClick={() =>
                      copyText(
                        intent.isInstrumental
                          ? compiled.stylePrompt
                          : `Style:\n${compiled.stylePrompt}\n\nLyrics:\n${compiled.lyrics}`,
                        `${familyMeta.label} 完整包`,
                      )
                    }
                    className="ui-btn ui-btn--primary py-0.5 px-2.5 text-[11px]"
                  >
                    <Copy className="w-3 h-3" /> 一键复制全部
                  </button>
                )}
              </div>
            </div>
            <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
              {compiling ? "正在按模型语法整理..." : (compiled?.notes || familyMeta.webHint)}
            </p>
            {compiled && (
              <>
                <div className="space-y-1">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium">Style Prompt</span>
                    <button type="button" onClick={() => copyText(compiled.stylePrompt, "Style Prompt")} className="ui-btn py-0.5 px-1.5 text-[10px]">
                      <Copy className="w-2.5 h-2.5" /> 复制
                    </button>
                  </div>
                  <textarea readOnly rows={2} value={compiled.stylePrompt} className="ui-textarea text-[11px]" />
                </div>
                {!intent.isInstrumental && compiled.lyrics && (
                  <div className="space-y-1">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-medium">Lyrics</span>
                      <button type="button" onClick={() => copyText(compiled.lyrics, "Lyrics")} className="ui-btn py-0.5 px-1.5 text-[10px]">
                        <Copy className="w-2.5 h-2.5" /> 复制
                      </button>
                    </div>
                    <textarea readOnly rows={4} value={compiled.lyrics} className="ui-textarea text-[11px] font-mono" />
                  </div>
                )}
                {intent.referenceAudioRelPath && (
                  <div className="flex items-center justify-between gap-2 rounded bg-[var(--studio-surface)] px-2 py-1 border border-[var(--studio-border)] text-[11px]">
                    <span className="flex items-center gap-1.5 truncate text-[var(--studio-text-secondary)]">
                      <FileAudio className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
                      <span className="truncate">角色参考干声：{intent.referenceAudioRelPath}</span>
                    </span>
                    <button type="button" onClick={() => copyText(intent.referenceAudioRelPath ?? "", "参考音路径")} className="ui-btn py-0.5 px-1.5 text-[10px] shrink-0">
                      <Copy className="w-2.5 h-2.5" /> 复制
                    </button>
                  </div>
                )}
              </>
            )}
          </div>

          {lyriaPack && (
            <LyriaFlowCopyCard pack={lyriaPack} loading={lyriaLoading} onRefresh={onTranslateLyria} />
          )}
        </div>
      )}

      {/* 统一上传回传栏 */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 flex flex-wrap items-center justify-between gap-2">
        <div className="space-y-0.5">
          <div className="font-semibold text-xs">在外部生成并下载完成后，直接上传绑回本曲目</div>
          <div className="text-[11px] text-[var(--studio-text-muted)]">
            {existingTrack ? `当前已绑定：${existingTrack.fileName}` : "支持 MP3 / WAV / M4A / FLAC / OGG（自动存入 drama/music/）"}
          </div>
        </div>
        <button
          type="button"
          disabled={uploading}
          onClick={() => uploadRef.current?.click()}
          className="ui-btn ui-btn--primary text-xs shrink-0"
        >
          {uploading ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Upload className="w-3.5 h-3.5" />}
          <span>{uploading ? "上传中..." : "上传成品音频回本书"}</span>
        </button>
        <input
          ref={uploadRef}
          type="file"
          accept="audio/*,.mp3,.wav,.m4a,.flac,.ogg,.aac"
          className="hidden"
          onChange={onUploadFile}
        />
      </div>
    </div>
  );
};
