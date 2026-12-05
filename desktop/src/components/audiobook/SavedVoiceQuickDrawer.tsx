/**
 * SavedVoiceQuickDrawer.tsx —— 跨项目永久收藏自定义音色面板（支持 Fish ID 一键查真名 + 自定义别名 + 试听/删除）。
 */

import React, { useState } from "react";

import { Loader2, Play, Plus, Search, Star, Trash2 } from "lucide-react";

import {
  deleteAudiobookVoice,
  lookupFishVoiceById,
  saveAudiobookVoice,
} from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudioTtsProvider, SavedAudiobookVoice } from "../../types/audiobook";

interface SavedVoiceQuickDrawerProps {
  provider: AudioTtsProvider;
  savedVoices: SavedAudiobookVoice[];
  onUpdated: (nextList: SavedAudiobookVoice[]) => void;
  onPreviewVoice: (speakerKey: string, voiceId: string) => void;
}

export const SavedVoiceQuickDrawer: React.FC<SavedVoiceQuickDrawerProps> = ({
  provider,
  savedVoices,
  onUpdated,
  onPreviewVoice,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [voiceId, setVoiceId] = useState("");
  const [alias, setAlias] = useState("");
  const [fetchedName, setFetchedName] = useState("");
  const [gender, setGender] = useState("male");
  const [note, setNote] = useState("");
  const [lookingUp, setLookingUp] = useState(false);
  const [saving, setSaving] = useState(false);

  const curProviderList = savedVoices.filter((v) => v.provider === provider);

  const handleLookupFish = async () => {
    const clean = voiceId.trim();
    if (!clean) {
      pushToast("info", "请先粘贴 Fish Audio 音色 ID");
      return;
    }
    setLookingUp(true);
    try {
      const { data } = await lookupFishVoiceById(clean);
      setFetchedName(data.title);
      if (!alias.trim()) setAlias(data.title);
      if (data.gender === "male" || data.gender === "female") setGender(data.gender);
      if (data.desc && !note.trim()) setNote(data.desc.slice(0, 32));
      pushToast("success", `已查到 Fish 音色：${data.title}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLookingUp(false);
    }
  };

  const handleSave = async () => {
    const clean = voiceId.trim();
    if (!clean) {
      pushToast("info", "请输入音色 ID");
      return;
    }
    setSaving(true);
    try {
      const { data } = await saveAudiobookVoice({
        provider,
        voiceId: clean,
        alias: alias.trim() || fetchedName.trim() || clean.slice(0, 14),
        fetchedName: fetchedName.trim(),
        gender,
        note: note.trim(),
      });
      onUpdated(data);
      setVoiceId("");
      setAlias("");
      setFetchedName("");
      setNote("");
      pushToast("success", "已收藏至全局音色库，后续所有项目均可直接在下拉框选用！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (vid: string) => {
    try {
      const { data } = await deleteAudiobookVoice(provider, vid);
      onUpdated(data);
      pushToast("info", "已从收藏音色库移除");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-surface)] p-3 space-y-2.5 text-xs">
      <div className="flex items-center gap-1.5 font-semibold text-[var(--studio-accent)]">
        <Star className="w-3.5 h-3.5" />
        <span>收藏常用音色（跨所有小说项目永久复用，下拉框置顶显示）</span>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
        <div className="sm:col-span-5 flex gap-1">
          <input
            value={voiceId}
            onChange={(e) => setVoiceId(e.target.value)}
            placeholder={
              provider === "fish"
                ? "粘贴 Fish ID，如 59cb5986671546eaa6ca8ae6f29f6d22"
                : provider === "doubao"
                  ? "输入豆包音色 ID，如 multi_male_xxx_v3_uranus_bigtts"
                  : "输入音色 ID"
            }
            className="ui-input font-mono text-[11px] py-1 flex-1 min-w-0"
          />
          {provider === "fish" && (
            <button
              type="button"
              disabled={lookingUp || !voiceId.trim()}
              onClick={() => void handleLookupFish()}
              className="ui-btn text-[11px] py-1 px-2 shrink-0"
              title="自动从 Fish Audio 获取该 ID 的真实名称"
            >
              {lookingUp ? <Loader2 className="w-3 h-3 animate-spin" /> : <Search className="w-3 h-3" />}
              <span>查名</span>
            </button>
          )}
        </div>

        <input
          value={alias}
          onChange={(e) => setAlias(e.target.value)}
          placeholder="自定义别名（如 宝藏悬疑旁白）"
          className="ui-input text-[11px] py-1 sm:col-span-3"
        />

        <select
          value={gender}
          onChange={(e) => setGender(e.target.value)}
          className="ui-select text-[11px] py-1 sm:col-span-2"
        >
          <option value="male">男声</option>
          <option value="female">女声</option>
          <option value="unknown">通用</option>
        </select>

        <button
          type="button"
          disabled={saving || !voiceId.trim()}
          onClick={() => void handleSave()}
          className="ui-btn ui-btn--primary text-[11px] py-1 justify-center sm:col-span-2"
        >
          <Plus className="w-3 h-3" />
          <span>{saving ? "保存..." : "收藏"}</span>
        </button>
      </div>

      {curProviderList.length > 0 && (
        <div className="flex flex-wrap gap-1.5 pt-1 border-t border-[var(--studio-border)]">
          {curProviderList.map((item) => (
            <div
              key={`${item.provider}-${item.voiceId}`}
              className="inline-flex items-center gap-1.5 px-2 py-1 rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] text-[11px]"
            >
              <span className="font-semibold">⭐ {item.alias}</span>
              {item.fetchedName && item.fetchedName !== item.alias && (
                <span className="text-[10px] text-[var(--studio-text-muted)]">({item.fetchedName})</span>
              )}
              <button
                type="button"
                onClick={() => onPreviewVoice(`__fav_${item.voiceId}`, item.voiceId)}
                className="text-[var(--studio-accent)] hover:underline cursor-pointer inline-flex items-center"
                title="试听该收藏音色"
              >
                <Play className="w-3 h-3" />
              </button>
              <button
                type="button"
                onClick={() => void handleDelete(item.voiceId)}
                className="text-[var(--studio-danger)] hover:opacity-80 cursor-pointer inline-flex items-center"
                title="移除收藏"
              >
                <Trash2 className="w-3 h-3" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
