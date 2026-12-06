/**
 * SfxImportAndOverviewBar.tsx —— 本章音效全透明总览条（点击直达对应句）+ 一键导入自定义物理音效到 sfx_library/。
 */

import React, { useRef, useState } from "react";

import { ChevronDown, ChevronRight, Loader2, Play, Sparkles, Upload, X } from "lucide-react";

import { importAudiobookSfx } from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudiobookCatalogView, AudiobookLine } from "../../types/audiobook";

interface SfxImportAndOverviewBarProps {
  lines: AudiobookLine[];
  sfxCount: number;
  onJumpToLine: (idx: number) => void;
  onPreviewSfx: (sfxName: string) => void;
  onRemoveSfx: (idx: number) => void;
  onCatalogUpdated: (nextCatalog: AudiobookCatalogView) => void;
}

export const SfxImportAndOverviewBar: React.FC<SfxImportAndOverviewBarProps> = ({
  lines,
  sfxCount,
  onJumpToLine,
  onPreviewSfx,
  onRemoveSfx,
  onCatalogUpdated,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const fileRef = useRef<HTMLInputElement | null>(null);
  const [openUpload, setOpenUpload] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const [displayName, setDisplayName] = useState("");
  const [uploading, setUploading] = useState(false);

  const sfxLines = lines
    .map((ln, idx) => ({ idx, ln }))
    .filter(({ ln }) => Boolean(ln.sfxCue && ln.sfxCue.trim()));

  const handleFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 15 * 1024 * 1024) {
      pushToast("error", "单条音效文件请控制在 15MB 以内");
      return;
    }
    setUploading(true);
    try {
      const base64 = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result || ""));
        reader.onerror = () => reject(new Error("读取本地音效文件失败"));
        reader.readAsDataURL(file);
      });
      const { data } = await importAudiobookSfx({
        fileName: file.name,
        displayName: displayName.trim(),
        dataBase64: base64,
      });
      const [savedName, nextCatalog] = data;
      onCatalogUpdated(nextCatalog);
      setDisplayName("");
      setOpenUpload(false);
      pushToast("success", `已导入自定义音效「${savedName}」，现在所有句子下拉框都能直接选用！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-2.5 space-y-2 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setCollapsed((v) => !v)}
          className="flex items-center gap-1.5 font-semibold text-[var(--studio-text-secondary)] cursor-pointer hover:text-[var(--studio-text)]"
        >
          {collapsed ? <ChevronRight className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>
            本章已挂音效总览（{sfxLines.length} 处 · 库内 {sfxCount} 条，点标签定位 / 点 × 取消）
          </span>
        </button>

        <div className="flex items-center gap-1.5">
          <input
            ref={fileRef}
            type="file"
            accept=".mp3,.wav,.m4a,.flac,.ogg,audio/*"
            className="hidden"
            onChange={(e) => void handleFile(e)}
          />
          {!openUpload ? (
            <button
              type="button"
              onClick={() => setOpenUpload(true)}
              className="ui-btn text-[11px] py-0.5 px-2"
            >
              <Upload className="w-3 h-3" />
              <span>导入自定义音效</span>
            </button>
          ) : (
            <div className="flex items-center gap-1">
              <input
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
                placeholder="音效中文名（如 拍铁门）"
                className="ui-input text-[11px] py-0.5 px-1.5 w-36"
              />
              <button
                type="button"
                disabled={uploading}
                onClick={() => fileRef.current?.click()}
                className="ui-btn ui-btn--primary text-[11px] py-0.5 px-2"
              >
                {uploading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Upload className="w-3 h-3" />}
                <span>选音频</span>
              </button>
              <button
                type="button"
                onClick={() => setOpenUpload(false)}
                className="text-[11px] text-[var(--studio-text-muted)] hover:underline cursor-pointer"
              >
                取消
              </button>
            </div>
          )}
        </div>
      </div>

      {!collapsed && (sfxLines.length === 0 ? (
        <div className="text-[11px] text-[var(--studio-text-muted)]">
          本章暂未挂音效；你可以在下方任意句子的「🔊 音效」下拉框直接挑库里已有的 70 条拟音，或点击右侧导入新音效。
        </div>
      ) : (
        <div className="flex flex-wrap gap-1.5">
          {sfxLines.map(({ idx, ln }) => {
            const cue = ln.sfxCue?.trim() || "";
            const modeTag = ln.sfxOnly
              ? "纯音效"
              : ln.sfxPosition === "end"
                ? "句尾"
                : ln.sfxPosition === "middle"
                  ? "句中"
                  : ln.sfxPosition === "start"
                    ? "句首"
                    : "智能";
            return (
              <div
                key={`sfx-chip-${idx}`}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full border border-[var(--studio-accent)] bg-[var(--studio-surface)] text-[11px]"
              >
                <button
                  type="button"
                  onClick={() => onJumpToLine(idx)}
                  className="hover:underline cursor-pointer font-medium"
                  title={`定位到第 #${idx + 1} 句：${ln.text.slice(0, 30)}`}
                >
                  #{idx + 1} {cue}
                  <span className="ml-1 text-[9.5px] text-[var(--studio-text-muted)]">({modeTag})</span>
                </button>
                <button
                  type="button"
                  onClick={() => onPreviewSfx(cue)}
                  className="text-[var(--studio-accent)] hover:opacity-75 cursor-pointer inline-flex items-center"
                  title={`试听「${cue}」音效`}
                >
                  <Play className="w-2.5 h-2.5" />
                </button>
                <button
                  type="button"
                  onClick={() => onRemoveSfx(idx)}
                  className="text-[var(--studio-danger)] hover:opacity-75 cursor-pointer inline-flex items-center"
                  title={`取消第 #${idx + 1} 句的音效`}
                >
                  <X className="w-2.5 h-2.5" />
                </button>
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
};
