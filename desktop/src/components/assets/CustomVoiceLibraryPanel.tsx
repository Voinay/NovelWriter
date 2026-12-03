/**
 * CustomVoiceLibraryPanel.tsx —— 全局「★ 我的自建音色库」管理面板（跨书共享复用）。
 *
 * 支持三种自建音色入库方式：
 * 1. 登记用户在字节火山引擎（如 `S_xxx`）或 MiniMax 复刻/克隆的专属音色 ID；
 * 2. 直接导入本地 `.mp3/.wav/.m4a` 干声小样创建零样本参考音色；
 * 3. 在下方角色卡片点击「在线捏音色 → ★ 存入自建库」一键入库。
 */

import React, { useState } from "react";

import { ChevronDown, ChevronUp, Play, Plus, Star, Trash2, Upload } from "lucide-react";

import {
  deleteCustomVoiceEntry,
  previewCustomVoiceEntry,
  saveCustomVoiceEntry,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

export const CustomVoiceLibraryPanel: React.FC = () => {
  const customVoices = useStudioStore((s) => s.customVoices);
  const voiceCatalogs = useStudioStore((s) => s.voiceCatalogs);
  const setCustomVoices = useStudioStore((s) => s.setCustomVoices);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [open, setOpen] = useState(true);
  const [label, setLabel] = useState("");
  const [provider, setProvider] = useState<"doubao" | "minimax" | "local_ref">("doubao");
  const [voiceId, setVoiceId] = useState("");
  const [langTag, setLangTag] = useState("中文·普通话");
  const [designPrompt, setDesignPrompt] = useState("");
  const [fileName, setFileName] = useState<string | undefined>(undefined);
  const [base64Audio, setBase64Audio] = useState<string | undefined>(undefined);
  const [previewUrlMap, setPreviewUrlMap] = useState<Record<string, string>>({});

  const supportedLanguages = voiceCatalogs?.supportedLanguages ?? [];

  const handleSelectAudioFile = (file: File) => {
    const reader = new FileReader();
    reader.onload = () => {
      setFileName(file.name);
      setBase64Audio(String(reader.result ?? ""));
      if (!label.trim()) {
        setLabel(file.name.replace(/\.[^.]+$/, ""));
      }
    };
    reader.readAsDataURL(file);
  };

  const handleCreateCustomVoice = async (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!label.trim()) {
      pushToast("info", "请先输入自建音色名称（如：关山海-东北烟嗓）");
      return;
    }
    if (provider !== "local_ref" && !voiceId.trim()) {
      pushToast("info", "登记平台克隆音色时请填写对应的 Voice ID（如字节 S_xxx）");
      return;
    }
    if (provider === "local_ref" && !base64Audio) {
      pushToast("info", "请先选择一段本地 .mp3/.wav/.m4a 参考音频小样");
      return;
    }
    try {
      const { data } = await saveCustomVoiceEntry({
        label: label.trim(),
        provider,
        voiceId: provider === "local_ref" ? "" : voiceId.trim(),
        languageOrDialect: langTag.trim() || "中文·普通话",
        designPrompt: designPrompt.trim(),
        fileName,
        base64Audio,
      });
      setCustomVoices(data);
      setLabel("");
      setVoiceId("");
      setDesignPrompt("");
      setFileName(undefined);
      setBase64Audio(undefined);
      pushToast("success", "已存入「★ 我的自建音色库」，下方所有角色均可直接选用！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handlePreviewSample = async (id: string) => {
    try {
      const { data } = await previewCustomVoiceEntry(id);
      if (data.audioDataUrl) {
        setPreviewUrlMap((m) => ({ ...m, [id]: data.audioDataUrl! }));
      } else if (data.fallbackNotice) {
        pushToast("info", data.fallbackNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handleDelete = async (id: string) => {
    try {
      const { data } = await deleteCustomVoiceEntry(id);
      setCustomVoices(data);
      pushToast("info", "已移除该自建音色");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="ui-card p-4 space-y-3 text-xs border border-[var(--studio-accent)]">
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="inline-flex items-center gap-1.5 font-bold text-sm text-[var(--studio-accent)] bg-transparent border-0 p-0 cursor-pointer"
        >
          <Star className="w-4 h-4" />
          <span>★ 我的自建音色库（已存 {customVoices.length} 款 · 支持中文全方言与英/日/韩/德/西多语种）</span>
          {open ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
        </button>
      </div>

      {open && (
        <div className="space-y-3">
          <form
            onSubmit={(e) => void handleCreateCustomVoice(e)}
            className="grid grid-cols-1 md:grid-cols-12 gap-2 items-end bg-[var(--studio-elevated)] p-3 rounded-lg"
          >
            <div className="md:col-span-3">
              <label className="block font-semibold mb-1">音色来源类型</label>
              <select
                value={provider}
                onChange={(e) => setProvider(e.target.value as "doubao" | "minimax" | "local_ref")}
                className="ui-select py-1 text-xs"
              >
                <option value="doubao">字节豆包自建/克隆 ID (S_xxx)</option>
                <option value="minimax">MiniMax / 第三方克隆 ID</option>
                <option value="local_ref">本地干声文件建音色 (.mp3/.wav)</option>
              </select>
            </div>

            <div className="md:col-span-2">
              <label className="block font-semibold mb-1">自建音色名称</label>
              <input
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder="如：关山海-东北烟嗓"
                className="ui-input py-1 text-xs"
              />
            </div>

            <div className="md:col-span-3">
              <label className="block font-semibold mb-1">语种 / 方言标签（可选可手填）</label>
              <input
                list="global-lang-options"
                value={langTag}
                onChange={(e) => setLangTag(e.target.value)}
                placeholder="如：中文·东北话 / 日语 / 英语"
                className="ui-input py-1 text-xs"
              />
              <datalist id="global-lang-options">
                {supportedLanguages.map((l) => (
                  <option key={l.tag} value={l.tag}>
                    {l.category}
                  </option>
                ))}
              </datalist>
            </div>

            <div className="md:col-span-2">
              {provider === "local_ref" ? (
                <label className="ui-btn w-full justify-center py-1 text-xs cursor-pointer">
                  <Upload className="w-3.5 h-3.5" />
                  <span className="truncate">{fileName ?? "选择本地音频"}</span>
                  <input
                    type="file"
                    accept=".mp3,.wav,.m4a"
                    className="hidden"
                    onChange={(e) => {
                      const f = e.target.files?.[0];
                      if (f) handleSelectAudioFile(f);
                    }}
                  />
                </label>
              ) : (
                <>
                  <label className="block font-semibold mb-1">平台 Voice ID</label>
                  <input
                    value={voiceId}
                    onChange={(e) => setVoiceId(e.target.value)}
                    placeholder="如 S_xxxxx 或 custom_id"
                    className="ui-input py-1 font-mono text-xs"
                  />
                </>
              )}
            </div>

            <div className="md:col-span-2">
              <button type="submit" className="ui-btn ui-btn--primary w-full justify-center py-1 text-xs">
                <Plus className="w-3.5 h-3.5" />
                <span>存入我的音色库</span>
              </button>
            </div>
          </form>

          {customVoices.length > 0 && (
            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2">
              {customVoices.map((cv) => (
                <div key={cv.id} className="ui-card p-2.5 space-y-1.5">
                  <div className="flex items-center justify-between gap-1.5">
                    <span className="font-semibold truncate text-[var(--studio-accent)]">
                      {cv.label}
                    </span>
                    <span className="ui-badge shrink-0">{cv.languageOrDialect}</span>
                  </div>
                  <div className="flex items-center justify-between gap-1 text-[11px] text-[var(--studio-text-muted)]">
                    <span className="font-mono truncate">
                      [{cv.provider}] {cv.voiceId}
                    </span>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        onClick={() => void handlePreviewSample(cv.id)}
                        className="ui-btn py-0.5 px-1.5 text-[11px]"
                      >
                        <Play className="w-3 h-3" /> 试听
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleDelete(cv.id)}
                        className="ui-btn ui-btn--ghost p-1 text-[var(--studio-danger)]"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                  {previewUrlMap[cv.id] && (
                    <audio controls src={previewUrlMap[cv.id]} className="w-full h-7" />
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
