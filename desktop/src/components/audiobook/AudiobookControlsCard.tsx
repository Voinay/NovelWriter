/**
 * AudiobookControlsCard.tsx —— 4 大 TTS 引擎切换、实时进度中断栏、错误提示与一键出片主控卡片。
 */

import React from "react";

import { AlertCircle, CheckCircle2, Headphones, Loader2, Square, Wand2, X } from "lucide-react";

import { BgmImportButton } from "./BgmImportButton";

import type {
  AudioTtsProvider,
  AudiobookCatalogView,
  AudiobookMode,
  AudiobookWorkspaceBundle,
  BreezeStatusView,
  MaskedAudioSettings,
} from "../../types/audiobook";
import type { StudioProgressEvent } from "../../types/ipc";
import type { ChapterFull } from "../../types/novel";

interface AudiobookControlsCardProps {
  chapters: ChapterFull[];
  chapterNum: number;
  provider: AudioTtsProvider;
  mode: AudiobookMode;
  bgmSelection: string;
  enableSfx: boolean;
  targetSec: number;
  enableQa: boolean;
  busyAction: string | null;
  cancelling: boolean;
  elapsedSec: number;
  progressEvent: StudioProgressEvent | null;
  lastError: string | null;
  catalog: AudiobookCatalogView | null;
  audioSettings: MaskedAudioSettings | null;
  breezeStatus: BreezeStatusView | null;
  workspace: AudiobookWorkspaceBundle | null;
  onChapterChange: (n: number) => void;
  onProviderChange: (p: AudioTtsProvider) => void;
  onModeChange: (m: AudiobookMode) => void;
  onBgmChange: (v: string) => void;
  onBgmImported: (savedPath: string, nextCatalog: AudiobookCatalogView) => void;
  onEnableSfxChange: (v: boolean) => void;
  onTargetSecChange: (s: number) => void;
  onEnableQaChange: (v: boolean) => void;
  onRender: () => void;
  onCompileOnly: () => void;
  onCancel: () => void;
  onDismissError: () => void;
}

export const AudiobookControlsCard: React.FC<AudiobookControlsCardProps> = ({
  chapters,
  chapterNum,
  provider,
  mode,
  bgmSelection,
  enableSfx,
  targetSec,
  enableQa,
  busyAction,
  cancelling,
  elapsedSec,
  progressEvent,
  lastError,
  catalog,
  audioSettings,
  breezeStatus,
  workspace,
  onChapterChange,
  onProviderChange,
  onModeChange,
  onBgmChange,
  onBgmImported,
  onEnableSfxChange,
  onTargetSecChange,
  onEnableQaChange,
  onRender,
  onCompileOnly,
  onCancel,
  onDismissError,
}) => {
  const pct = progressEvent?.percent ?? (busyAction === "compiling" ? 15 : 8);
  const statusMsg =
    progressEvent?.message ||
    (busyAction === "compiling" ? "正在调用模型编译去重呼吸剧本..." : "正在初始化有声读物渲染...");

  const providers: Array<{ id: AudioTtsProvider; title: string; desc: string; ready: boolean }> = [
    {
      id: "fish",
      title: "🐟 Fish Audio",
      desc: `模型 ${audioSettings?.fishAudioModel || "s3-pro-free"} · 演技爆发强，自动跟随全局代理`,
      ready: Boolean(audioSettings?.fishAudioKeyConfigured),
    },
    {
      id: "doubao",
      title: "🎙️ 豆包 Seed-TTS 3.0",
      desc: `模型 ${audioSettings?.volcengineModel || "doubao-seed-tts-3.0"} · 国内直连免代理，悬疑旁白极稳`,
      ready: Boolean(audioSettings?.volcengineKeyConfigured),
    },
    {
      id: "breeze",
      title: "🍃 本地 Breeze TTS 2",
      desc: breezeStatus?.ready
        ? `${breezeStatus.summary} · 自动衔接 ④ 角色定妆音`
        : "纯离线本地模型 · 直连 ④ 角色与旁白定妆参考音",
      ready: Boolean(breezeStatus?.ready),
    },
    {
      id: "qwen",
      title: "☁️ 阿里百炼 Qwen TTS",
      desc: `模型 ${audioSettings?.qwenTtsModel || "qwen-audio-3.1-tts-plus"} · 百炼兼容端点直出`,
      ready: Boolean(audioSettings?.qwenTtsKeyConfigured),
    },
    {
      id: "custom",
      title: "🛠️ 自定义 TTS",
      desc: audioSettings?.customTtsBaseUrl
        ? `${audioSettings.customTtsModel}（OpenAI /audio/speech 兼容）`
        : "接入 OpenAI TTS / 硅基流动 / 本地 CosyVoice / IndexTTS",
      ready: Boolean(audioSettings?.customTtsBaseUrl),
    },
  ];

  const qaReady = Boolean(audioSettings?.audioQaEnabled && audioSettings?.audioQaKeyConfigured);

  return (
    <section className="ui-card p-5 space-y-4">
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2.5">
        {providers.map((item) => (
          <button
            key={item.id}
            type="button"
            disabled={Boolean(busyAction)}
            onClick={() => onProviderChange(item.id)}
            className={`text-left p-3 rounded-lg border transition cursor-pointer ${
              provider === item.id
                ? "border-[var(--studio-accent)] bg-[var(--studio-elevated)]"
                : "border-[var(--studio-border)]"
            }`}
          >
            <div className="flex items-center justify-between gap-1">
              <span className="font-bold text-xs">{item.title}</span>
              {item.ready && (
                <span className="text-[10.5px] text-[var(--studio-success)] inline-flex items-center gap-0.5 shrink-0">
                  <CheckCircle2 className="w-3 h-3" /> 就绪
                </span>
              )}
            </div>
            <p className="m-0 mt-1 text-[11px] text-[var(--studio-text-secondary)] leading-snug">
              {item.desc}
            </p>
          </button>
        ))}
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 text-xs pt-1">
        <div>
          <label className="block font-semibold mb-1">选择章节</label>
          <select
            value={chapterNum}
            disabled={Boolean(busyAction)}
            onChange={(e) => onChapterChange(Number(e.target.value))}
            className="ui-select text-xs"
          >
            {chapters.map((ch) => (
              <option key={ch.chapterNum} value={ch.chapterNum}>
                第 {ch.chapterNum} 章 · {ch.title}
              </option>
            ))}
          </select>
        </div>

        <div>
          <div className="flex items-center justify-between gap-1 mb-1">
            <label className="font-semibold">背景音乐 / 主题曲</label>
            <BgmImportButton disabled={Boolean(busyAction)} onImported={onBgmImported} />
          </div>
          <select
            value={bgmSelection}
            disabled={Boolean(busyAction)}
            onChange={(e) => onBgmChange(e.target.value)}
            className="ui-select text-xs"
          >
            <option value="auto">按情绪自动匹配（库内 {catalog?.bgmTracks.length ?? 0} 首）</option>
            <option value="none">纯人声（不加 BGM）</option>
            {(catalog?.bgmTracks ?? []).map((tr) => (
              <option key={tr.id} value={tr.path}>
                🎵 {tr.name} [{tr.mood}]
              </option>
            ))}
          </select>
        </div>

        <div>
          <label className="block font-semibold mb-1">有声读物模式</label>
          <select
            value={mode}
            disabled={Boolean(busyAction)}
            onChange={(e) => onModeChange(e.target.value as AudiobookMode)}
            className="ui-select text-xs"
          >
            <option value="full">📖 完整原文有声书（一字不删）</option>
            <option value="teaser">⚡ 60秒精编试听切片（推广用）</option>
          </select>
          {mode === "teaser" && (
            <input
              type="number"
              min={30}
              max={120}
              step={5}
              disabled={Boolean(busyAction)}
              value={targetSec}
              onChange={(e) => onTargetSecChange(Number(e.target.value) || 55)}
              className="ui-input font-mono text-[11px] mt-1 py-0.5"
              title="切片目标时长（秒）"
            />
          )}
        </div>

        <div className="flex flex-col justify-end gap-1.5 pb-1">
          <label className="inline-flex items-center gap-1.5 cursor-pointer">
            <input
              type="checkbox"
              disabled={Boolean(busyAction) || (catalog?.sfxFileCount ?? 0) === 0}
              checked={(catalog?.sfxFileCount ?? 0) > 0 && enableSfx}
              onChange={(e) => onEnableSfxChange(e.target.checked)}
            />
            <span>
              物理动作音效 ({catalog?.sfxFileCount ?? 0} 条)
            </span>
          </label>
          <label
            className="inline-flex items-center gap-1.5 cursor-pointer"
            title={
              qaReady
                ? `当前盲听模型：${audioSettings?.audioQaModel}`
                : "可选功能：不配置盲听模型也可直接生成纯 .mp3"
            }
          >
            <input
              type="checkbox"
              disabled={Boolean(busyAction) || !qaReady}
              checked={qaReady && enableQa}
              onChange={(e) => onEnableQaChange(e.target.checked)}
            />
            <span className={qaReady ? "" : "text-[var(--studio-text-muted)]"}>
              {qaReady ? "1 轮盲听质检（可选）" : "盲听质检未启用（可选）"}
            </span>
          </label>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2 pt-1">
        <button
          type="button"
          disabled={Boolean(busyAction) || chapters.length === 0 || !catalog?.ffmpegAvailable || (provider === "breeze" && !breezeStatus?.ready)}
          onClick={onRender}
          className="ui-btn ui-btn--primary"
        >
          <Headphones className="w-4 h-4" />
          <span>
            {busyAction === "rendering"
              ? "正在合成并母带混音..."
              : workspace
                ? "🚀 按当前剧本一键出片 (.mp3)"
                : "🚀 全自动一键直出纯 .mp3"}
          </span>
        </button>

        <button
          type="button"
          disabled={Boolean(busyAction) || chapters.length === 0}
          onClick={onCompileOnly}
          className="ui-btn"
        >
          <Wand2 className="w-3.5 h-3.5" />
          <span>
            {busyAction === "compiling"
              ? "编译剧本中..."
              : workspace
                ? "重新编译去呼吸剧本"
                : "仅先编译剧本预览"}
          </span>
        </button>

        {busyAction && (
          <button
            type="button"
            disabled={cancelling}
            onClick={onCancel}
            className="ui-btn ui-btn--danger"
          >
            <Square className="w-3.5 h-3.5 fill-current" />
            <span>{cancelling ? "正在停止..." : "停止当前任务"}</span>
          </button>
        )}
      </div>

      {busyAction && (
        <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-elevated)] p-3 space-y-2 text-xs">
          <div className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-1.5 font-medium min-w-0">
              <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--studio-accent)] shrink-0" />
              <span className="truncate">{statusMsg}</span>
            </span>
            <span className="font-mono text-[var(--studio-text-secondary)] shrink-0">
              {pct}% · 已用 {elapsedSec}s
            </span>
          </div>
          <div className="progress-track rounded-full">
            <div className="progress-fill" style={{ width: `${Math.min(100, Math.max(5, pct))}%` }} />
          </div>
        </div>
      )}

      {lastError && !busyAction && (
        <div className="rounded-lg border border-[var(--studio-danger)] bg-[var(--studio-danger-soft)] p-3 text-xs flex items-start justify-between gap-2 text-[var(--studio-danger)]">
          <div className="flex items-start gap-2 min-w-0">
            <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
            <span className="break-all leading-relaxed">{lastError}</span>
          </div>
          <button type="button" onClick={onDismissError} className="ui-btn ui-btn--ghost p-1" aria-label="关闭错误提示">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}
    </section>
  );
};
