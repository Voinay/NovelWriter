/**
 * EpisodeShotlistColumn.tsx —— 首屏左栏置顶「多切视频分镜块」编辑列表。
 *
 * 接入 `@chenglou/pretext`：
 * 1. 所有分镜提示词框使用零回流自适应 `PretextTextArea`（切换四大视频模型提示词自动精准贴合高度）；
 * 2. 长集数（>18 段分镜）自动启用 `PretextVirtualList` 精准测高虚拟滚动；
 * 3. 内置「导出长图 (.png)」按 `prepareWithSegments` + `layoutWithLines` 精确排版渲染审片单。
 */

import React, { useCallback, useState } from "react";

import { Clapperboard, Copy, ImageDown, Plus, Trash2 } from "lucide-react";

import { measureTextHeight } from "../../lib/pretextLayout";
import { exportStoryboardSheetPng } from "../../lib/storyboardCanvasExport";
import { PretextTextArea } from "../ui/PretextTextArea";
import { PretextVirtualList } from "../ui/PretextVirtualList";

import type { DramaEpisode, ScriptCompileConfig, VideoShotBlock } from "../../types";

const DIALECT_META: Array<{ id: string; label: string }> = [
  { id: "happywan", label: "HappyWan" },
  { id: "minimax_h3", label: "MiniMax H3" },
  { id: "seedance_2_0", label: "Seedance 2.0" },
  { id: "seedance_2_5", label: "Seedance 2.5" },
];

const SHOT_PROMPT_FONT = "400 12px -apple-system, BlinkMacSystemFont, 'PingFang SC', sans-serif";

interface EpisodeShotlistColumnProps {
  episode: DramaEpisode;
  cfg: ScriptCompileConfig;
  onUpdateBlocks: (nextBlocks: VideoShotBlock[]) => void;
  onCopySuccess: (msg: string) => void;
}

export const EpisodeShotlistColumn: React.FC<EpisodeShotlistColumnProps> = ({
  episode,
  cfg,
  onUpdateBlocks,
  onCopySuccess,
}) => {
  const blocks = episode.video_15s_blocks;
  const totalSec = blocks.reduce((acc, b) => acc + (b.duration_sec ?? cfg.blockDurationSec ?? 15), 0);
  const [viewDialect, setViewDialect] = useState<string>("active");
  const [exportingPng, setExportingPng] = useState(false);

  const availableDialects = DIALECT_META.filter((d) =>
    blocks.some((b) => Boolean(b.prompt_variants?.[d.id]?.trim())),
  );
  const effectiveDialect =
    viewDialect !== "active" && availableDialects.some((d) => d.id === viewDialect)
      ? viewDialect
      : "active";

  const readBlockPrompt = useCallback(
    (blk: VideoShotBlock) =>
      effectiveDialect === "active"
        ? (blk.prompt ?? blk.video_prompt_15s ?? "")
        : (blk.prompt_variants?.[effectiveDialect]?.trim() ? blk.prompt_variants[effectiveDialect] : (blk.prompt ?? blk.video_prompt_15s ?? "")),
    [effectiveDialect],
  );

  const updateOneBlock = (blkIdx: number, patch: Partial<VideoShotBlock>) => {
    onUpdateBlocks(blocks.map((b, i) => (i === blkIdx ? { ...b, ...patch } : b)));
  };

  const estimateBlockHeight = useCallback(
    (blk: VideoShotBlock, containerW: number) => {
      const promptW = Math.max(200, containerW - 56);
      const { height } = measureTextHeight(readBlockPrompt(blk), SHOT_PROMPT_FONT, promptW, 19.5, "pre-wrap");
      const textH = Math.min(340, Math.max(74, Math.ceil(height) + 18));
      const refRows = blk.referenced_assets?.length ? Math.ceil(blk.referenced_assets.length / 3) * 24 : 0;
      return 74 + refRows + textH;
    },
    [readBlockPrompt],
  );

  const handleExportPng = async () => {
    if (exportingPng || blocks.length === 0) return;
    setExportingPng(true);
    try {
      const label =
        effectiveDialect === "active"
          ? (episode.target_video_model ?? cfg.targetVideoModel ?? "default")
          : (DIALECT_META.find((d) => d.id === effectiveDialect)?.label ?? effectiveDialect);
      await exportStoryboardSheetPng(episode, label, readBlockPrompt);
      onCopySuccess(`已导出 EP${String(episode.episode_num).padStart(3, "0")} 分镜审片长图 (.png)`);
    } catch (err) {
      onCopySuccess(err instanceof Error ? err.message : "分镜长图导出失败");
    } finally {
      setExportingPng(false);
    }
  };

  const renderBlockCard = (blk: VideoShotBlock, bIdx: number) => {
    const pText = readBlockPrompt(blk);
    const refs = blk.referenced_assets ?? [];
    return (
      <div key={bIdx} className="ui-card p-3.5 space-y-2 text-xs">
        <div className="flex items-center gap-2">
          <span className="ui-badge ui-badge--accent font-mono shrink-0">
            #{bIdx + 1} · {blk.target_duration_sec && blk.generation_duration_sec && blk.target_duration_sec < blk.generation_duration_sec
              ? `${blk.target_duration_sec}s(生${blk.generation_duration_sec}s)`
              : `${blk.target_duration_sec ?? blk.duration_sec ?? 15}s`}
          </span>
          {blk.continuity_mode === "continue_tail" && blk.relay_from_block_key && (
            <span className="ui-badge font-mono shrink-0" title="尾帧接力上游镜头">
              接力←{blk.relay_from_block_key.replace(/^shot-ep\d+-/, "S")}
            </span>
          )}
          <input
            value={blk.beat_summary ?? blk.summary ?? ""}
            onChange={(e) => updateOneBlock(bIdx, { beat_summary: e.target.value })}
            className="ui-input py-1 text-xs font-semibold flex-1"
          />
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard.writeText(pText);
              onCopySuccess(`已复制镜头块 #${bIdx + 1}`);
            }}
            className="ui-btn py-1 px-2 text-xs shrink-0"
            title="复制本镜提示词"
          >
            <Copy className="w-3 h-3" />
          </button>
          <button
            type="button"
            onClick={() => onUpdateBlocks(blocks.filter((_, i) => i !== bIdx))}
            className="ui-btn ui-btn--ghost p-1 shrink-0"
            title="删除本镜"
          >
            <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
          </button>
        </div>

        {refs.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {refs.map((r, rIdx) => (
              <span key={rIdx} className="ui-badge font-mono">
                {r}
              </span>
            ))}
          </div>
        )}

        {effectiveDialect !== "active" && !blk.prompt_variants?.[effectiveDialect]?.trim() && (
          <p className="text-[var(--studio-text-muted)]">本段缺少所选模型版本，暂时显示主稿。编辑后将保存为所选版本。</p>
        )}
        <PretextTextArea
          minRows={3}
          maxRows={18}
          value={pText}
          onChange={(e) => {
            const next = e.target.value;
            if (effectiveDialect === "active") {
              const activeKey = blk.prompt_dialect ?? episode.target_video_model;
              const nextVariants = activeKey
                ? { ...(blk.prompt_variants ?? {}), [activeKey]: next }
                : blk.prompt_variants;
              updateOneBlock(bIdx, { prompt: next, video_prompt_15s: next, prompt_variants: nextVariants });
            } else {
              const isActive = (blk.prompt_dialect ?? episode.target_video_model) === effectiveDialect;
              updateOneBlock(bIdx, {
                prompt_variants: { ...(blk.prompt_variants ?? {}), [effectiveDialect]: next },
                ...(isActive ? { prompt: next, video_prompt_15s: next } : {}),
              });
            }
          }}
          className="ui-textarea text-xs leading-relaxed"
        />
      </div>
    );
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="inline-flex items-center gap-2 font-semibold text-sm">
          <Clapperboard className="w-4 h-4 text-[var(--studio-accent)]" />
          <span>
            多切视频分镜块 ({blocks.length} 段 · 共 {totalSec}s · {episode.aspect_ratio ?? cfg.aspectRatio})
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={exportingPng || blocks.length === 0}
            onClick={() => void handleExportPng()}
            className="ui-btn py-1 px-2.5 text-xs"
            title="使用 Pretext 精准断行导出高清分镜审片长图 (.png)"
          >
            <ImageDown className="w-3 h-3" /> {exportingPng ? "渲染中..." : "导出分镜长图"}
          </button>
          <button
            type="button"
            onClick={() => {
              const allText = blocks
                .map((b, i) => `【#${i + 1} ${b.time_range ?? ""}】\n${readBlockPrompt(b)}`)
                .join("\n\n");
              void navigator.clipboard.writeText(allText);
              onCopySuccess("已复制本集全部分镜提示词");
            }}
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <Copy className="w-3 h-3" /> 复制全集分镜
          </button>
          <button
            type="button"
            onClick={() =>
              onUpdateBlocks([
                ...blocks,
                {
                  block_index: blocks.length + 1,
                  duration_sec: cfg.blockDurationSec,
                  aspect_ratio: cfg.aspectRatio,
                  beat_summary: "新增镜头段落",
                  prompt: "无背景音乐，画面中不出现字幕。输入本段多切画面与台词提示词...",
                },
              ])
            }
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <Plus className="w-3 h-3" /> 新增分镜块
          </button>
        </div>
      </div>

      {availableDialects.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 text-xs">
          <span className="text-[var(--studio-text-muted)]">模型提示词版本：</span>
          <button
            type="button"
            onClick={() => setViewDialect("active")}
            className={`ui-btn py-0.5 px-2 text-xs ${effectiveDialect === "active" ? "ui-btn--primary" : ""}`}
          >
            默认主稿 ({episode.target_video_model ?? cfg.targetVideoModel ?? "default"})
          </button>
          {availableDialects.map((d) => (
            <button
              key={d.id}
              type="button"
              onClick={() => setViewDialect(d.id)}
              className={`ui-btn py-0.5 px-2 text-xs ${effectiveDialect === d.id ? "ui-btn--primary" : ""}`}
            >
              {d.label}
            </button>
          ))}
        </div>
      )}

      {blocks.length > 18 ? (
        <PretextVirtualList
          items={blocks}
          gap={12}
          overscanPx={560}
          getKey={(_, idx) => `${episode.episode_num}-${idx}`}
          estimateHeight={estimateBlockHeight}
          className="max-h-[76vh] overflow-y-auto pr-1"
          renderItem={(blk, bIdx) => renderBlockCard(blk, bIdx)}
        />
      ) : (
        <div className="space-y-3">{blocks.map((blk, bIdx) => renderBlockCard(blk, bIdx))}</div>
      )}
    </div>
  );
};
