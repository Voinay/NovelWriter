/**
 * ScriptConfigBar.tsx —— 剧本与分镜台可折叠「制作模式与转制参数抽屉」。
 *
 * 有剧集时默认收起为单行摘要胶囊，点击「制作模式与规格」才展开详细参数，释放首屏空间给分镜与 BGM。
 */

import React, { useEffect, useState } from "react";

import { BookMarked, ChevronDown, ChevronUp, SlidersHorizontal, Sparkles } from "lucide-react";

import { useI18n } from "../../i18n";

import type { ScriptCompileConfig } from "../../types";

interface ScriptConfigBarProps {
  cfg: ScriptCompileConfig;
  hasEpisodes: boolean;
  disabled: boolean;
  onChange: (next: ScriptCompileConfig) => void;
  onOpenBible: () => void;
  onCompileAll: () => void;
}

export const ScriptConfigBar: React.FC<ScriptConfigBarProps> = ({
  cfg,
  hasEpisodes,
  disabled,
  onChange,
  onOpenBible,
  onCompileAll,
}) => {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(!hasEpisodes);

  useEffect(() => {
    setExpanded(!hasEpisodes);
  }, [hasEpisodes]);

  const modeSummary =
    (cfg.dialogueMode ?? "audio_video_sync") === "silent_post_dub"
      ? t("纯画面+后期配音", "Visual + Post-Dub")
      : t("原生音画同步", "Audio-Video Sync");

  return (
    <div className="border-b border-[var(--studio-border)] bg-[var(--studio-surface)] px-5 py-2 shrink-0 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>{t("制作模式与编译参数", "Production Mode & Specs")}</span>
            {expanded ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          </button>

          {!expanded && (
            <div className="flex flex-wrap items-center gap-1.5 text-[var(--studio-text-secondary)]">
              <span className="ui-badge ui-badge--accent">{modeSummary}</span>
              <span className="ui-badge">{cfg.aspectRatio}</span>
              <span className="ui-badge">
                {cfg.targetEpisodeSec}s / {cfg.blockDurationSec}s
              </span>
              {cfg.noSubNoBgmLock && (
                <span className="ui-badge">{t("视频无BGM锁", "No-BGM Lock")}</span>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          <button type="button" onClick={onOpenBible} className="ui-btn py-1 px-2.5 text-xs">
            <BookMarked className="w-3.5 h-3.5" />
            <span>{t("修改作品设定", "Edit Bible")}</span>
          </button>

          <button
            type="button"
            disabled={disabled}
            onClick={onCompileAll}
            className="ui-btn ui-btn--primary py-1 px-3 text-xs"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>
              {hasEpisodes
                ? t("按规格重编全集", "Recompile All")
                : t("✨ 编译剧本与分镜", "✨ Compile Scripts & Shots")}
            </span>
          </button>
        </div>
      </div>

      {expanded && (
        <div className="mt-2.5 pt-2.5 border-t border-[var(--studio-border)] flex flex-wrap items-center gap-2.5">
          <span className="font-semibold text-[var(--studio-text-secondary)]">
            {t("制作模式：", "Mode:")}
          </span>
          <select
            value={cfg.dialogueMode ?? "audio_video_sync"}
            onChange={(e) => onChange({ ...cfg, dialogueMode: e.target.value })}
            className="ui-select w-48 py-1 text-xs"
          >
            <option value="audio_video_sync">
              {t("🎬 原生音画同步直出 (推荐)", "🎬 Native Audio-Video Sync")}
            </option>
            <option value="silent_post_dub">
              {t("🎙️ 纯画面 + 后期独立配音", "🎙️ Visual Only + Post-Dub")}
            </option>
          </select>

          <select
            value={cfg.targetEpisodeSec}
            onChange={(e) => onChange({ ...cfg, targetEpisodeSec: Number(e.target.value) })}
            className="ui-select w-28 py-1 text-xs"
          >
            <option value={60}>{t("单集 60 秒", "60s / Ep")}</option>
            <option value={90}>{t("单集 90 秒", "90s / Ep")}</option>
            <option value={120}>{t("单集 120 秒", "120s / Ep")}</option>
            <option value={180}>{t("单集 180 秒", "180s / Ep")}</option>
            <option value={300}>{t("单集 300 秒 (5分钟)", "300s / Ep")}</option>
          </select>

          <select
            value={cfg.blockDurationSec}
            onChange={(e) => onChange({ ...cfg, blockDurationSec: Number(e.target.value) })}
            className="ui-select w-28 py-1 text-xs"
          >
            <option value={5}>{t("5秒/切镜块", "5s / Block")}</option>
            <option value={8}>{t("8秒/高燃块", "8s / Block")}</option>
            <option value={10}>{t("10秒/切镜块", "10s / Block")}</option>
            <option value={15}>{t("15秒/多切块", "15s Multi-Cut")}</option>
          </select>

          <select
            value={cfg.aspectRatio}
            onChange={(e) => onChange({ ...cfg, aspectRatio: e.target.value })}
            className="ui-select w-24 py-1 text-xs"
          >
            <option value="9:16">{t("9:16 竖屏", "9:16 Vert")}</option>
            <option value="16:9">{t("16:9 横屏", "16:9 Wide")}</option>
          </select>

          <label className="inline-flex items-center gap-1 cursor-pointer">
            <input
              type="checkbox"
              checked={cfg.noSubNoBgmLock}
              onChange={(e) => onChange({ ...cfg, noSubNoBgmLock: e.target.checked })}
            />
            <span>{t("视频无BGM锁", "No-BGM Lock")}</span>
          </label>

          <label className="inline-flex items-center gap-1 cursor-pointer">
            <input
              type="checkbox"
              checked={cfg.silenceLock}
              onChange={(e) => onChange({ ...cfg, silenceLock: e.target.checked })}
            />
            <span>{t("空镜环境音锁", "Silence Lock")}</span>
          </label>
        </div>
      )}
    </div>
  );
};
