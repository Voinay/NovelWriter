/**
 * AudiobookPlayerAndHistory.tsx —— 内置纯 `.mp3` 试听播放器、QA 评分回执与章节状态记录表。
 *
 * 严格区分「已出 .mp3（可直接试听/定位）」与「仅编译了剧本、尚未合成音频（一键选中继续合成）」。
 */

import React from "react";

import { FolderOpen, Headphones, Music, Play, Sparkles } from "lucide-react";

import type { AudiobookEpisodeSummary, AudiobookRenderReceipt } from "../../types/audiobook";

interface AudiobookPlayerAndHistoryProps {
  playingSrc: string | null;
  playingLabel: string;
  lastReceipt: AudiobookRenderReceipt | null;
  episodes: AudiobookEpisodeSummary[];
  onPlayEpisode: (mp3Path: string, label: string) => void;
  onSelectChapterToRender: (chapterNum: number) => void;
  onRevealPath: (targetPath: string) => void;
}

export const AudiobookPlayerAndHistory: React.FC<AudiobookPlayerAndHistoryProps> = ({
  playingSrc,
  playingLabel,
  lastReceipt,
  episodes,
  onPlayEpisode,
  onSelectChapterToRender,
  onRevealPath,
}) => (
  <>
    {(playingSrc || lastReceipt) && (
      <section className="ui-card p-5 space-y-3 border-[var(--studio-accent)]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <Music className="w-4 h-4 text-[var(--studio-accent)] shrink-0" />
            <span className="font-bold text-sm truncate">{playingLabel || lastReceipt?.title}</span>
            {lastReceipt?.qaReport && !lastReceipt.qaReport.skipped && (
              <span className="ui-badge text-[11px] shrink-0">
                <Sparkles className="w-3 h-3 mr-1" />
                QA: {lastReceipt.qaReport.round1Score ?? "-"}
                {lastReceipt.qaReport.round2Score ? ` → ${lastReceipt.qaReport.round2Score}` : ""}
                （{lastReceipt.qaReport.verdict}）
              </span>
            )}
          </div>

          {lastReceipt && (
            <button
              type="button"
              onClick={() => onRevealPath(lastReceipt.outputMp3)}
              className="ui-btn text-xs"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              <span>在 Finder 定位 .mp3</span>
            </button>
          )}
        </div>

        {playingSrc && <audio controls src={playingSrc} className="w-full h-10" />}

        {lastReceipt && (lastReceipt.bgmNote || (lastReceipt.sfxUsed && lastReceipt.sfxUsed.length > 0)) && (
          <div className="text-[11.5px] text-[var(--studio-text-secondary)] space-y-1">
            {lastReceipt.sfxUsed && lastReceipt.sfxUsed.length > 0 && (
              <div>🔊 已融入物理动作音效：{lastReceipt.sfxUsed.join(" · ")}</div>
            )}
            {lastReceipt.bgmNote && <div>🎵 BGM 提示：{lastReceipt.bgmNote}</div>}
          </div>
        )}

        {lastReceipt?.qaReport && !lastReceipt.qaReport.skipped && (
          <p className="m-0 text-xs text-[var(--studio-text-secondary)]">
            盲听质检总评：{lastReceipt.qaReport.summary}
          </p>
        )}
      </section>
    )}

    {episodes.length > 0 && (
      <section className="ui-card p-5 space-y-3">
        <h2 className="serif-heading text-base font-bold m-0">本项目有声章节记录</h2>
        <div className="space-y-2">
          {episodes.map((ep) => (
            <div
              key={ep.chapterNum}
              className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] text-xs"
            >
              <div className="flex items-center gap-2 min-w-0 flex-wrap">
                <span className="ui-badge">第 {ep.chapterNum} 章</span>
                <span className="font-semibold truncate">{ep.title}</span>
                {ep.hasMp3 ? (
                  <span className="ui-badge ui-badge--success">已出 .mp3</span>
                ) : (
                  <span className="ui-badge ui-badge--warn">仅剧本（尚未合成 .mp3）</span>
                )}
                {ep.provider && <span className="text-[var(--studio-text-muted)]">{ep.provider}</span>}
                {ep.durationSec && <span className="font-mono">{ep.durationSec}s</span>}
                {ep.qaScore && <span className="text-[var(--studio-success)]">QA {ep.qaScore}</span>}
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                {ep.hasMp3 && ep.outputMp3 ? (
                  <>
                    <button
                      type="button"
                      onClick={() =>
                        onPlayEpisode(ep.outputMp3!, `${ep.title}（${ep.provider ?? "mp3"}）`)
                      }
                      className="ui-btn ui-btn--primary text-xs py-1 px-2.5"
                    >
                      <Play className="w-3 h-3" />
                      <span>试听</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onRevealPath(ep.outputMp3!)}
                      className="ui-btn ui-btn--ghost text-xs py-1 px-2"
                      title="在 Finder 定位该 .mp3 文件"
                    >
                      <FolderOpen className="w-3.5 h-3.5" />
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    onClick={() => onSelectChapterToRender(ep.chapterNum)}
                    className="ui-btn text-xs py-1 px-2.5"
                  >
                    <Headphones className="w-3 h-3" />
                    <span>去合成 .mp3</span>
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
      </section>
    )}
  </>
);
