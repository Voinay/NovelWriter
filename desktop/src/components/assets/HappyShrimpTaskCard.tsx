/**
 * HappyShrimpTaskCard.tsx —— HappyShrimp 音乐生成任务轮询、历史核查（SUBMIT_OUTCOME_UNKNOWN 恢复）与单曲下载落盘卡片。
 */

import React from "react";

import {
  CheckCircle2,
  Download,
  History,
  Loader2,
  RefreshCw,
} from "lucide-react";

import type { HappyShrimpGeneration } from "../../types/happyshrimp";

interface HappyShrimpTaskCardProps {
  task: HappyShrimpGeneration | null;
  polling: boolean;
  wavAllowed: boolean;
  downloadingSongId: string | null;
  historyOpen: boolean;
  historyLoading: boolean;
  historyItems: HappyShrimpGeneration[];
  onPollNow: () => void;
  onStopPolling: () => void;
  onDownloadSong: (songId: string, songTitle: string, format: "MP3" | "WAV") => void;
  onToggleHistory: () => void;
  onPickHistoryTask: (generationId: string) => void;
}

export const HappyShrimpTaskCard: React.FC<HappyShrimpTaskCardProps> = ({
  task,
  polling,
  wavAllowed,
  downloadingSongId,
  historyOpen,
  historyLoading,
  historyItems,
  onPollNow,
  onStopPolling,
  onDownloadSong,
  onToggleHistory,
  onPickHistoryTask,
}) => {
  const isRunning = task && (task.status === "PENDING" || task.status === "RUNNING");

  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[11px] font-semibold text-[var(--studio-text-secondary)]">
          任务跟踪与下载（仅下载已完成的 HTTPS 音频并绑定至本项目）
        </span>
        <button
          type="button"
          disabled={historyLoading}
          onClick={onToggleHistory}
          className="ui-btn py-0.5 px-2 text-[11px]"
          title="若遇到提交结果未知（SUBMIT_OUTCOME_UNKNOWN），请先核查云端最近任务，切勿重复提交"
        >
          {historyLoading ? <Loader2 className="w-3 h-3 animate-spin" /> : <History className="w-3 h-3" />}
          <span>{historyOpen ? "收起最近任务" : "查看最近任务"}</span>
        </button>
      </div>

      {task && (
        <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
              <span className="font-mono font-semibold">{task.generationId}</span>
              <span className={`ui-badge text-[10px] ${task.status === "COMPLETED" ? "ui-badge--success" : ""}`}>
                {task.status}
              </span>
              <span className="text-[var(--studio-text-muted)]">共 {task.batchSize} 首</span>
              {task.traceId && (
                <span className="text-[10px] font-mono text-[var(--studio-text-muted)]">
                  trace: {task.traceId}
                </span>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              {polling && (
                <button type="button" onClick={onStopPolling} className="ui-btn py-0.5 px-2 text-[10px]">
                  停止自动轮询
                </button>
              )}
              <button
                type="button"
                disabled={polling && !isRunning}
                onClick={onPollNow}
                className="ui-btn py-0.5 px-2 text-[10px]"
              >
                {polling ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
                <span>刷新状态</span>
              </button>
            </div>
          </div>

          {task.songs.length === 0 ? (
            <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
              {isRunning
                ? "云端正在作曲中，每 3 秒自动刷新状态（关闭弹窗不会取消云端任务）…"
                : "暂无单曲详情，可点击「刷新状态」或查看最近任务。"}
            </p>
          ) : (
            <div className="space-y-1.5">
              {task.songs.map((song, idx) => {
                const done = song.status === "COMPLETED";
                const busy = downloadingSongId === song.songId;
                return (
                  <div
                    key={song.songId}
                    className="flex flex-wrap items-center justify-between gap-2 rounded border border-[var(--studio-border)] bg-[var(--studio-elevated)] px-2.5 py-1.5 text-[11px]"
                  >
                    <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                      {done ? (
                        <CheckCircle2 className="w-3.5 h-3.5 text-[var(--studio-success)] shrink-0" />
                      ) : (
                        <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--studio-accent)] shrink-0" />
                      )}
                      <span className="font-medium truncate">
                        {song.title || `第 ${idx + 1} 首`}
                      </span>
                      <span className="font-mono text-[10px] text-[var(--studio-text-muted)]">
                        {song.songId}
                      </span>
                      <span className="ui-badge text-[10px]">{song.status}</span>
                      {song.durationMs ? (
                        <span className="text-[10px] text-[var(--studio-text-muted)]">
                          {Math.round(song.durationMs / 1000)}s
                        </span>
                      ) : null}
                      {song.errorCode && (
                        <span className="text-[10px] text-[var(--studio-danger)]">{song.errorCode}</span>
                      )}
                    </div>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        disabled={!done || busy}
                        onClick={() => onDownloadSong(song.songId, song.title, "MP3")}
                        className="ui-btn ui-btn--primary py-0.5 px-2 text-[10px]"
                      >
                        {busy ? <Loader2 className="w-3 h-3 animate-spin" /> : <Download className="w-3 h-3" />}
                        <span>下载 MP3 到本项目</span>
                      </button>
                      {wavAllowed && (
                        <button
                          type="button"
                          disabled={!done || busy}
                          onClick={() => onDownloadSong(song.songId, song.title, "WAV")}
                          className="ui-btn py-0.5 px-2 text-[10px]"
                        >
                          WAV
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {historyOpen && (
        <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-1.5">
          <div className="text-[11px] font-semibold text-[var(--studio-text-secondary)]">
            云端最近任务（点击可加载进度并下载）
          </div>
          {historyItems.length === 0 ? (
            <div className="text-[11px] text-[var(--studio-text-muted)]">暂无云端历史任务。</div>
          ) : (
            <div className="space-y-1 max-h-40 overflow-y-auto">
              {historyItems.map((item) => (
                <div
                  key={item.generationId}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-[var(--studio-border)] px-2 py-1 text-[11px]"
                >
                  <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                    <span className="font-mono text-[10px]">{item.generationId}</span>
                    <span className="truncate font-medium">{item.title || "未命名"}</span>
                    <span className="ui-badge text-[10px]">{item.status}</span>
                    {item.gmtCreated && (
                      <span className="text-[10px] text-[var(--studio-text-muted)]">{item.gmtCreated}</span>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() => onPickHistoryTask(item.generationId)}
                    className="ui-btn py-0.5 px-2 text-[10px] shrink-0"
                  >
                    查看 / 下载
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
