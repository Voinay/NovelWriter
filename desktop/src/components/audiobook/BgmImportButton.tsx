/**
 * BgmImportButton.tsx —— 一键导入外部生成的背景音乐 / 主题曲（.mp3 / .wav / .m4a / .flac / .ogg）到 bgm_library/。
 */

import React, { useRef, useState } from "react";

import { Loader2, Upload } from "lucide-react";

import { importAudiobookBgm } from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudiobookCatalogView } from "../../types/audiobook";

interface BgmImportButtonProps {
  disabled?: boolean;
  onImported: (savedPath: string, nextCatalog: AudiobookCatalogView) => void;
}

const MOOD_TAGS = [
  { id: "theme", label: "主题曲 / 通用" },
  { id: "comedy_quirky", label: "轻喜反转" },
  { id: "urban_light", label: "都市轻快" },
  { id: "suspense_tension", label: "悬疑紧绷" },
  { id: "warm_emotional", label: "温情催泪" },
  { id: "epic_action", label: "燃向高潮" },
];

export const BgmImportButton: React.FC<BgmImportButtonProps> = ({ disabled, onImported }) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [moodTag, setMoodTag] = useState("theme");
  const [openPicker, setOpenPicker] = useState(false);
  const [uploading, setUploading] = useState(false);

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 40 * 1024 * 1024) {
      pushToast("error", "单首 BGM / 主题曲文件请控制在 40MB 以内");
      return;
    }
    setUploading(true);
    try {
      const base64 = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result || ""));
        reader.onerror = () => reject(new Error("读取本地音频文件失败"));
        reader.readAsDataURL(file);
      });
      const { data } = await importAudiobookBgm({
        fileName: file.name,
        moodTag,
        dataBase64: base64,
      });
      const [savedPath, nextCatalog] = data;
      onImported(savedPath, nextCatalog);
      setOpenPicker(false);
      pushToast("success", `已导入「${file.name}」并自动选中！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  return (
    <div className="inline-flex items-center gap-1">
      <input
        ref={inputRef}
        type="file"
        accept=".mp3,.wav,.m4a,.flac,.ogg,audio/*"
        className="hidden"
        onChange={(e) => void handleFileChange(e)}
      />
      {!openPicker ? (
        <button
          type="button"
          disabled={disabled || uploading}
          onClick={() => setOpenPicker(true)}
          className="text-[11px] text-[var(--studio-accent)] hover:underline inline-flex items-center gap-0.5 cursor-pointer"
          title="导入外部 Suno / MiniMax / 本地生成的 BGM 或主题曲"
        >
          <Upload className="w-3 h-3" />
          <span>导入 BGM / 主题曲</span>
        </button>
      ) : (
        <div className="inline-flex items-center gap-1">
          <select
            value={moodTag}
            onChange={(e) => setMoodTag(e.target.value)}
            className="ui-select text-[10.5px] py-0 px-1 h-6 w-24"
          >
            {MOOD_TAGS.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
          <button
            type="button"
            disabled={disabled || uploading}
            onClick={() => inputRef.current?.click()}
            className="ui-btn ui-btn--primary text-[10.5px] py-0 px-2 h-6"
          >
            {uploading ? <Loader2 className="w-3 h-3 animate-spin" /> : <Upload className="w-3 h-3" />}
            <span>选文件</span>
          </button>
          <button
            type="button"
            onClick={() => setOpenPicker(false)}
            className="text-[10.5px] text-[var(--studio-text-muted)] hover:underline cursor-pointer"
          >
            取消
          </button>
        </div>
      )}
    </div>
  );
};
