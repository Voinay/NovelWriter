/**
 * EpisodeShotlistColumn.tsx —— 首屏左栏置顶「多切视频分镜块」编辑列表。
 *
 * 点开工作台第一眼直接呈现每段 15s 分镜提示词、`@drama` 资产胶囊、一键复制与增删镜头块操作。
 */

import React from "react";

import { Clapperboard, Copy, Plus, Trash2 } from "lucide-react";

import type { DramaEpisode, ScriptCompileConfig, VideoShotBlock } from "../../types";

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

  const updateOneBlock = (blkIdx: number, patch: Partial<VideoShotBlock>) => {
    onUpdateBlocks(blocks.map((b, i) => (i === blkIdx ? { ...b, ...patch } : b)));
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

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              const allText = blocks
                .map((b, i) => `【#${i + 1} ${b.time_range ?? ""}】\n${b.prompt ?? b.video_prompt_15s ?? ""}`)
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
                  prompt: "无字幕，无BGM。输入本段多切画面与台词提示词...",
                },
              ])
            }
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <Plus className="w-3 h-3" /> 新增分镜块
          </button>
        </div>
      </div>

      {blocks.map((blk, bIdx) => {
        const pText = blk.prompt ?? blk.video_prompt_15s ?? "";
        const refs = blk.referenced_assets ?? [];
        return (
          <div key={bIdx} className="ui-card p-3.5 space-y-2 text-xs">
            <div className="flex items-center gap-2">
              <span className="ui-badge ui-badge--accent font-mono shrink-0">
                #{bIdx + 1} · {blk.time_range ?? `${blk.duration_sec ?? 15}s`}
              </span>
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

            <textarea
              rows={4}
              value={pText}
              onChange={(e) =>
                updateOneBlock(bIdx, { prompt: e.target.value, video_prompt_15s: e.target.value })
              }
              className="ui-textarea text-xs leading-relaxed"
            />
          </div>
        );
      })}
    </div>
  );
};
