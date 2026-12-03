/**
 * EpisodeScriptCard.tsx —— 分集脱水拍摄剧本与原著章节对照折叠卡片（置于分镜与 BGM 区下方）。
 */

import React, { useState } from "react";

import { BookOpen, ChevronDown, ChevronUp, Copy, FileText } from "lucide-react";

import type { ChapterFull, DramaEpisode } from "../../types";

interface EpisodeScriptCardProps {
  episode: DramaEpisode;
  matchedChapter?: ChapterFull;
  onChangeEpisode: (patch: Partial<DramaEpisode>) => void;
  onCopySuccess: (msg: string) => void;
}

export const EpisodeScriptCard: React.FC<EpisodeScriptCardProps> = ({
  episode,
  matchedChapter,
  onChangeEpisode,
  onCopySuccess,
}) => {
  const [expanded, setExpanded] = useState(true);
  const [showNovelRef, setShowNovelRef] = useState(false);

  return (
    <div id="script-editor-section" className="ui-card p-4 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="inline-flex items-center gap-2 font-semibold text-sm text-[var(--studio-text)] bg-transparent border-0 p-0 cursor-pointer"
        >
          <FileText className="w-4 h-4 text-[var(--studio-accent)]" />
          <span>
            EP{String(episode.episode_num).padStart(3, "0")} 分集脱水拍摄剧本（可直接编辑）
          </span>
          {expanded ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
        </button>

        <div className="flex items-center gap-2">
          {matchedChapter && (
            <button
              type="button"
              onClick={() => {
                setExpanded(true);
                setShowNovelRef((v) => !v);
              }}
              className="ui-btn py-1 px-2.5 text-xs"
            >
              <BookOpen className="w-3.5 h-3.5" />
              <span>{showNovelRef ? "隐藏原著对照" : `对照原著第 ${matchedChapter.chapterNum} 章`}</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard.writeText(episode.episode_script);
              onCopySuccess("已复制本集完整拍摄剧本");
            }}
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <Copy className="w-3.5 h-3.5" />
            <span>复制剧本</span>
          </button>
        </div>
      </div>

      {expanded && (
        <div className="space-y-3 pt-1">
          <div>
            <label className="block text-xs text-[var(--studio-text-muted)] mb-1">
              本集剧情主线梗概：
            </label>
            <input
              value={episode.episode_outline}
              onChange={(e) => onChangeEpisode({ episode_outline: e.target.value })}
              className="ui-input text-xs"
            />
          </div>

          <div className={`grid gap-4 ${showNovelRef && matchedChapter ? "grid-cols-1 lg:grid-cols-2" : "grid-cols-1"}`}>
            {showNovelRef && matchedChapter && (
              <div className="bg-[var(--studio-elevated)] border border-[var(--studio-border)] rounded-lg p-3.5 flex flex-col">
                <div className="font-semibold text-xs mb-2">
                  原著第 {matchedChapter.chapterNum} 章《{matchedChapter.title}》
                </div>
                <pre className="m-0 whitespace-pre-wrap font-serif text-xs leading-loose text-[var(--studio-text-secondary)] max-h-[460px] ui-scroll pr-2">
                  {matchedChapter.text}
                </pre>
              </div>
            )}

            <textarea
              rows={18}
              value={episode.episode_script}
              onChange={(e) => onChangeEpisode({ episode_script: e.target.value })}
              className="ui-textarea font-sans text-xs leading-relaxed"
            />
          </div>
        </div>
      )}
    </div>
  );
};
