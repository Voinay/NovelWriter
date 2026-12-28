/**
 * BgmTrackGenerateBar.tsx —— 单首 BGM / 主题曲的「按模型预览适配词 → 一键生成 → 试听 → 入库 ⑤ BGM 库」控件。
 */

import React, { useLayoutEffect, useRef, useState } from "react";

import { Eye, FolderPlus, Languages, Loader2, Play, Sparkles, Upload } from "lucide-react";

import { LyriaFlowCopyCard } from "./LyriaFlowCopyCard";
import {
  buildLyriaEnglishPack,
  generateProjectMusic,
  importProjectMusic,
  previewCompiledMusicPrompt,
  promoteProjectMusicToBgm,
  readProjectMusicAudio,
} from "../../services/musicService";
import { useLatestRead } from "../../lib/useLatestRead";
import { useStudioStore } from "../../store/useStudioStore";

import type { CompiledMusicPrompt, GeneratedMusicTrack, LyriaEnglishPack, MusicPromptIntent } from "../../types/music";

export interface SelectedMusicTarget {
  kind: "cloud" | "local" | "google_ai_studio" | "flow_copy";
  endpointId?: string;
  modelId: string;
  protocolOrEngine: string;
  label: string;
}

interface BgmTrackGenerateBarProps {
  slug: string;
  trackId: string;
  intent: MusicPromptIntent;
  target: SelectedMusicTarget | null;
  existingTrack?: GeneratedMusicTrack | null;
  onGenerated: (track: GeneratedMusicTrack) => void;
}

export const BgmTrackGenerateBar: React.FC<BgmTrackGenerateBarProps> = ({
  slug,
  trackId,
  intent,
  target,
  existingTrack,
  onGenerated,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [generating, setGenerating] = useState(false);
  const [promoting, setPromoting] = useState(false);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [compiled, setCompiled] = useState<CompiledMusicPrompt | null>(null);
  const [styleDraft, setStyleDraft] = useState("");
  const [lyricsDraft, setLyricsDraft] = useState("");
  const [lyriaPack, setLyriaPack] = useState<LyriaEnglishPack | null>(null);
  const [lyriaLoading, setLyriaLoading] = useState(false);
  const [uploading, setUploading] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [audioUrl, setAudioUrl] = useState<string | null>(existingTrack?.audioDataUrl ?? null);

  const beginGeneration = useLatestRead(JSON.stringify([slug, trackId]));
  const beginRead = useLatestRead(JSON.stringify([slug, trackId, existingTrack?.fileName]));
  useLayoutEffect(() => setAudioUrl(existingTrack?.audioDataUrl ?? null),
    [slug, trackId, existingTrack?.fileName, existingTrack?.audioDataUrl]);

  const handleTogglePreview = async () => {
    if (previewOpen) {
      setPreviewOpen(false);
      return;
    }
    try {
      const { data } = await previewCompiledMusicPrompt({
        intent,
        modelId: target?.modelId ?? "",
        protocolOrEngine: target?.protocolOrEngine ?? "auto",
      });
      setCompiled(data);
      setStyleDraft(data.stylePrompt);
      setLyricsDraft(data.lyrics);
      setPreviewOpen(true);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handleBuildLyriaEn = async () => {
    setLyriaLoading(true);
    try {
      const { data } = await buildLyriaEnglishPack(slug, intent);
      setLyriaPack(data);
      pushToast("success", `Translated "${data.titleEn}" into English for Google Lyria 4 / Flow Music`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLyriaLoading(false);
    }
  };

  const handleGenerate = async () => {
    if (!target) {
      pushToast("info", "请先在上方选择（或在设置中配置）一个云端或本地音乐引擎");
      return;
    }
    if (target.kind === "flow_copy") {
      await handleBuildLyriaEn();
      return;
    }
    const current = beginGeneration();
    setGenerating(true);
    try {
      const { data } = await generateProjectMusic({
        slug,
        trackId,
        targetKind: target.kind,
        endpointId: target.endpointId ?? null,
        modelOverride: target.modelId || null,
        intent,
        styleOverride: previewOpen && styleDraft.trim() ? styleDraft : null,
        lyricsOverride: previewOpen ? lyricsDraft : null,
      });
      if (!current()) return;
      beginRead();
      if (data.audioDataUrl) setAudioUrl(data.audioDataUrl);
      onGenerated(data);
      pushToast("success", `「${intent.title}」已生成并保存至 ${data.relPath}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setGenerating(false);
    }
  };

  const handleUploadAudioFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 50 * 1024 * 1024) {
      pushToast("error", "音频文件超过 50 MB 上限，请先压缩为 MP3/M4A");
      return;
    }
    setUploading(true);
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
        reader.onerror = () => reject(new Error("读取本地音频文件失败"));
        reader.readAsDataURL(file);
      });
      const { data } = await importProjectMusic({
        slug,
        trackId,
        title: intent.title,
        fileName: file.name,
        audioBase64: dataUrl,
      });
      beginRead();
      if (data.audioDataUrl) setAudioUrl(data.audioDataUrl);
      onGenerated(data);
      pushToast("success", `已上传并绑定「${file.name}」至 ${data.relPath}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  const handleLoadExisting = async () => {
    if (!existingTrack) return;
    const current = beginRead();
    try {
      const { data } = await readProjectMusicAudio(slug, existingTrack.fileName);
      if (current()) setAudioUrl(data);
    } catch (err) {
      if (!current()) return;
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handlePromote = async () => {
    if (!existingTrack) return;
    setPromoting(true);
    try {
      await promoteProjectMusicToBgm(slug, existingTrack.fileName, intent.mood || "custom");
      pushToast("success", `已加入 ⑤ 有声工坊全局 BGM 库（${existingTrack.fileName}）`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setPromoting(false);
    }
  };

  return (
    <div className="pt-2 border-t border-[var(--studio-border)] space-y-2">
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          disabled={generating || lyriaLoading}
          onClick={() => void handleGenerate()}
          className="ui-btn ui-btn--primary py-0.5 px-2.5 text-[11px]"
        >
          {generating || lyriaLoading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Sparkles className="w-3 h-3" />}
          <span>
            {target?.kind === "flow_copy"
              ? lyriaLoading
                ? "翻译英文中..."
                : "🎹 生成 Flow Music 英文包"
              : generating
                ? target?.kind === "google_ai_studio"
                  ? "AI Studio 生曲中..."
                  : "生成中..."
                : target?.kind === "google_ai_studio"
                  ? "✨ AI Studio 一键生曲"
                  : "🎵 生成这首"}
          </span>
        </button>

        {target?.kind === "google_ai_studio" && (
          <button
            type="button"
            disabled={lyriaLoading}
            onClick={() => void handleBuildLyriaEn()}
            className="ui-btn py-0.5 px-2 text-[11px]"
            title="Preview pure English translation before sending to Google AI Studio"
          >
            {lyriaLoading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Languages className="w-3 h-3" />}
            <span>{lyriaPack ? "刷新英文预览" : "预览英文"}</span>
          </button>
        )}

        <button
          type="button"
          onClick={() => void handleTogglePreview()}
          className="ui-btn py-0.5 px-2 text-[11px]"
        >
          <Eye className="w-3 h-3" />
          <span>{previewOpen ? "收起适配词" : "预览适配词"}</span>
        </button>

        <button
          type="button"
          disabled={uploading}
          onClick={() => fileInputRef.current?.click()}
          className="ui-btn py-0.5 px-2 text-[11px]"
          title="上传从 Google Flow Music / Suno 等外部工具下载的 MP3/WAV/M4A 音乐并绑定到本曲目"
        >
          {uploading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Upload className="w-3 h-3" />}
          <span>{uploading ? "上传中..." : "上传音频"}</span>
        </button>
        <input
          ref={fileInputRef}
          type="file"
          accept="audio/*,.mp3,.wav,.m4a,.flac,.ogg,.aac"
          className="hidden"
          onChange={(e) => void handleUploadAudioFile(e)}
        />

        {existingTrack && !audioUrl && (
          <button
            type="button"
            onClick={() => void handleLoadExisting()}
            className="ui-btn py-0.5 px-2 text-[11px]"
          >
            <Play className="w-3 h-3" /> 试听已生成 ({existingTrack.fileName})
          </button>
        )}

        {existingTrack && (
          <button
            type="button"
            disabled={promoting}
            onClick={() => void handlePromote()}
            className="ui-btn py-0.5 px-2 text-[11px]"
          >
            <FolderPlus className="w-3 h-3" />
            <span>{promoting ? "入库中..." : "加入 ⑤ BGM库"}</span>
          </button>
        )}
      </div>

      {lyriaPack && (
        <LyriaFlowCopyCard
          pack={lyriaPack}
          loading={lyriaLoading}
          onRefresh={() => void handleBuildLyriaEn()}
          onUseForApi={
            target && target.kind !== "flow_copy"
              ? (styleEn, lyricsEn) => {
                  setStyleDraft(styleEn);
                  setLyricsDraft(lyricsEn);
                  setPreviewOpen(true);
                  if (!compiled) {
                    setCompiled({
                      family: "lyria",
                      familyLabel: "Google Lyria 4 (English)",
                      stylePrompt: styleEn,
                      lyrics: lyricsEn,
                      isInstrumental: intent.isInstrumental,
                      notes: "Loaded from Lyria 4 English translator",
                    });
                  }
                }
              : undefined
          }
        />
      )}

      {previewOpen && compiled && (
        <div className="rounded-md bg-[var(--studio-surface)] border border-[var(--studio-border)] p-2.5 space-y-1.5 text-[11px]">
          <div className="text-[var(--studio-text-muted)]">
            自动匹配：<strong className="text-[var(--studio-text)]">{compiled.familyLabel}</strong> · {compiled.notes}
          </div>
          <textarea
            rows={2}
            value={styleDraft}
            onChange={(e) => setStyleDraft(e.target.value)}
            className="ui-textarea text-[11px]"
            placeholder="最终发送的风格提示词..."
          />
          {!intent.isInstrumental && (
            <textarea
              rows={3}
              value={lyricsDraft}
              onChange={(e) => setLyricsDraft(e.target.value)}
              className="ui-textarea text-[11px]"
              placeholder="最终发送的歌词..."
            />
          )}
        </div>
      )}

      {audioUrl && (
        <audio controls src={audioUrl} className="w-full h-8" preload="none" />
      )}
    </div>
  );
};
