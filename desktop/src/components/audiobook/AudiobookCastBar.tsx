/**
 * AudiobookCastBar.tsx —— 角色配音表：支持 Fish Audio 在线拉取下拉音色列表、豆包/百炼预设选择与单角色一键试听。
 */

import React, { useEffect, useRef, useState } from "react";

import { ExternalLink, Loader2, Play, RefreshCw, Square, Star, Volume2 } from "lucide-react";

import {
  breezePreviewCharacterVoice,
  fetchFishVoices,
  previewAudiobookVoice,
} from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import { SavedVoiceQuickDrawer } from "./SavedVoiceQuickDrawer";
import { findMatchingVoiceEntry, syncMissingAudiobookSpeakers } from "./syncCastToVoiceStudio";

import type {
  AudioTtsProvider,
  AudiobookCatalogView,
  AudiobookCharacter,
  AudiobookLine,
  FishVoiceOption,
  SavedAudiobookVoice,
  VoiceCastEntry,
} from "../../types/audiobook";

interface AudiobookCastBarProps {
  characters: AudiobookCharacter[];
  lines: AudiobookLine[];
  cast: Record<string, VoiceCastEntry>;
  provider: AudioTtsProvider;
  catalog: AudiobookCatalogView | null;
  onUpdateVoice: (speaker: string, voiceId: string, voiceName: string) => void;
}

const QWEN_PRESETS = [
  { id: "longanlufeng", name: "龙安陆风（沉稳男声）" },
  { id: "longanlingxin", name: "龙安灵心（青年男声）" },
  { id: "longanlingxi", name: "龙安灵汐（灵动女声）" },
];

export const AudiobookCastBar: React.FC<AudiobookCastBarProps> = ({
  characters,
  lines,
  cast,
  provider,
  catalog,
  onUpdateVoice,
}) => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const openVoiceStudio = useStudioStore((s) => s.openVoiceStudio);
  const pushToast = useStudioStore((s) => s.pushToast);

  const handleJumpToVoiceStudio = async () => {
    if (activeDetail) {
      try {
        const added = await syncMissingAudiobookSpeakers(activeDetail, characters, lines, applyUpdatedDetail);
        if (added.length > 0) {
          pushToast("success", `已自动补建缺失角色至 ④ 多语种音色库：${added.join("、")}`);
        }
      } catch (err) {
        pushToast("error", err instanceof Error ? err.message : String(err));
      }
    }
    openVoiceStudio();
  };
  const [fishVoices, setFishVoices] = useState<FishVoiceOption[]>([]);
  const [loadingFish, setLoadingFish] = useState(false);
  const [manualIds, setManualIds] = useState<Record<string, boolean>>({});
  const [previewingSpeaker, setPreviewingSpeaker] = useState<string | null>(null);
  const [showFavDrawer, setShowFavDrawer] = useState(false);
  const [savedVoices, setSavedVoices] = useState<SavedAudiobookVoice[]>(catalog?.savedVoices ?? []);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  useEffect(() => { setSavedVoices(catalog?.savedVoices ?? []); }, [catalog?.savedVoices]);

  const loadFishList = async (silent = false) => {
    setLoadingFish(true);
    try {
      const { data } = await fetchFishVoices();
      setFishVoices(data);
      if (!silent) pushToast("success", `已拉取 ${data.length} 个 Fish Audio 中文音色`);
    } catch (err) {
      if (!silent) pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingFish(false);
    }
  };

  useEffect(() => {
    if (provider === "fish" && fishVoices.length === 0) void loadFishList(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider]);

  const stopPreview = () => {
    if (audioRef.current) { audioRef.current.pause(); audioRef.current = null; }
    setPreviewingSpeaker(null);
  };

  const handlePreview = async (speaker: string, voiceId: string) => {
    if (previewingSpeaker === speaker) { stopPreview(); return; }
    stopPreview();
    setPreviewingSpeaker(speaker);
    try {
      const sampleLine = lines.find((l) => l.speaker === speaker && !l.sfxOnly && l.text.trim().length >= 4);
      let audioUrl = "";
      if (provider === "breeze" && activeDetail?.overview.slug) {
        const { data } = await breezePreviewCharacterVoice({ slug: activeDetail.overview.slug, characterName: speaker, customLine: sampleLine?.text.slice(0, 36) });
        audioUrl = data.audioDataUrl ?? "";
      } else {
        const { data } = await previewAudiobookVoice({ provider, voiceId, sampleText: sampleLine?.text.slice(0, 36) });
        audioUrl = data;
      }
      if (!audioUrl) throw new Error("未返回可播放音频");
      const el = new Audio(audioUrl);
      audioRef.current = el;
      el.onended = () => setPreviewingSpeaker(null);
      el.onerror = () => setPreviewingSpeaker(null);
      await el.play();
    } catch (err) {
      setPreviewingSpeaker(null);
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const maleFish = fishVoices.filter((v) => v.gender === "male");
  const femaleFish = fishVoices.filter((v) => v.gender === "female");
  const otherFish = fishVoices.filter((v) => v.gender !== "male" && v.gender !== "female");
  const favForProvider = savedVoices.filter((v) => v.provider === provider);

  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="font-semibold text-[var(--studio-text-secondary)]">
          角色配音表（支持下拉换音色 + 逐角色试听）
        </span>
        <div className="flex flex-wrap items-center gap-1.5">
          {provider === "breeze" ? (
            <button type="button" onClick={() => void handleJumpToVoiceStudio()} className="ui-btn ui-btn--primary text-[11px] py-1">
              <ExternalLink className="w-3 h-3" />
              <span>去 ④ 多语种音色库捏音色 / 锁定定妆音</span>
            </button>
          ) : (
            <button type="button" onClick={() => setShowFavDrawer((v) => !v)} className={`ui-btn text-[11px] py-1 ${showFavDrawer ? "ui-btn--primary" : ""}`}>
              <Star className="w-3 h-3" />
              <span>{showFavDrawer ? "收起收藏音色" : `收藏自定义音色${favForProvider.length > 0 ? ` (${favForProvider.length})` : ""}`}</span>
            </button>
          )}
          {provider === "fish" && (
            <button type="button" disabled={loadingFish} onClick={() => void loadFishList(false)} className="ui-btn text-[11px] py-1">
              {loadingFish ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
              <span>{fishVoices.length > 0 ? `刷新 Fish 音色 (${fishVoices.length})` : "拉取 Fish 音色列表"}</span>
            </button>
          )}
        </div>
      </div>

      {showFavDrawer && (
        <SavedVoiceQuickDrawer
          provider={provider}
          savedVoices={savedVoices}
          onUpdated={setSavedVoices}
          onPreviewVoice={(sp, vid) => void handlePreview(sp, vid)}
        />
      )}

      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5 text-xs">
        {characters.map((ch) => {
          const entry = cast[ch.name];
          const curId = entry?.voiceId ?? "";
          const curName = entry?.voiceName ?? "";
          const isManual = Boolean(manualIds[ch.name]);
          const isPlaying = previewingSpeaker === ch.name;
          const inFishList = fishVoices.some((v) => v.id === curId);

          return (
            <div
              key={ch.name}
              className="p-2.5 rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] space-y-1.5"
            >
              <div className="flex items-center justify-between gap-1">
                <span className="font-semibold flex items-center gap-1 truncate">
                  <Volume2 className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
                  <span className="truncate">{ch.name}</span>
                </span>
                <div className="flex items-center gap-1.5 shrink-0">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">
                    {ch.gender === "female" ? "女" : "男"} · {ch.role === "narrator" ? "旁白" : ch.role === "protagonist" ? "主角" : "配角"}
                  </span>
                  <button
                    type="button"
                    onClick={() => void handlePreview(ch.name, curId)}
                    className="ui-btn text-[10.5px] py-0.5 px-1.5"
                    title="试听该角色音色"
                  >
                    {isPlaying ? <Square className="w-3 h-3 text-[var(--studio-danger)]" /> : <Play className="w-3 h-3" />}
                    <span>{isPlaying ? "停" : "试听"}</span>
                  </button>
                </div>
              </div>

              {provider === "breeze" ? (() => {
                const assetEntry = findMatchingVoiceEntry(
                  activeDetail?.voiceCast?.characters,
                  ch.name,
                  ch.role === "narrator",
                );
                const lockedRef = assetEntry?.local_reference_audio;
                return (
                  <div className="rounded border border-[var(--studio-border)] bg-[var(--studio-surface)] px-2 py-1.5 text-[11px] space-y-0.5">
                    <div className={lockedRef ? "text-[var(--studio-success)] font-medium truncate" : "text-[var(--studio-warn)] truncate"}>
                      {lockedRef
                        ? `✅ 已衔接 ④ 定妆参考音：${lockedRef.file_name}`
                        : assetEntry
                          ? "🎨 未锁定定妆音（将按 ④ 提示词直出）"
                          : "⚠️ ④ 音色库暂无此角色（点上方跳转自动补建）"}
                    </div>
                    {assetEntry?.language_or_dialect && (
                      <div className="text-[10.5px] text-[var(--studio-text-muted)] truncate">
                        口音：{assetEntry.language_or_dialect}
                      </div>
                    )}
                  </div>
                );
              })() : provider === "doubao" && catalog && catalog.doubaoVoices.length > 0 ? (
                <select
                  value={curId}
                  onChange={(e) => {
                    const val = e.target.value;
                    const fav = favForProvider.find((v) => v.voiceId === val);
                    const hit = catalog.doubaoVoices.find((v) => v.id === val);
                    onUpdateVoice(ch.name, val, fav?.alias ?? hit?.name ?? val);
                  }}
                  className="ui-select text-xs py-1"
                >
                  {favForProvider.length > 0 && (
                    <optgroup label="⭐ 我的收藏音色（全项目通用）">
                      {favForProvider.map((v) => <option key={`fav-${v.voiceId}`} value={v.voiceId}>⭐ {v.alias}</option>)}
                    </optgroup>
                  )}
                  <optgroup label="豆包 Seed-TTS 3.0 官方音色">
                    {catalog.doubaoVoices.map((v) => <option key={v.id} value={v.id}>{v.name}（{v.tags.slice(0, 2).join("/")}）</option>)}
                  </optgroup>
                </select>
              ) : provider === "fish" && !isManual && (fishVoices.length > 0 || favForProvider.length > 0) ? (
                <select
                  value={curId}
                  onChange={(e) => {
                    const val = e.target.value;
                    if (val === "__manual__") {
                      setManualIds((prev) => ({ ...prev, [ch.name]: true }));
                      return;
                    }
                    const fav = favForProvider.find((v) => v.voiceId === val);
                    const hit = fishVoices.find((v) => v.id === val);
                    onUpdateVoice(ch.name, val, fav?.alias ?? hit?.title ?? val);
                  }}
                  className="ui-select text-xs py-1"
                >
                  {curId && !inFishList && !favForProvider.some((v) => v.voiceId === curId) && (
                    <option value={curId}>当前：{curName || curId.slice(0, 10)}</option>
                  )}
                  <option value="">自动由选角导演分配</option>
                  {favForProvider.length > 0 && (
                    <optgroup label="⭐ 我的收藏音色（全项目通用）">
                      {favForProvider.map((v) => <option key={`fav-${v.voiceId}`} value={v.voiceId}>⭐ {v.alias}</option>)}
                    </optgroup>
                  )}
                  {maleFish.length > 0 && (
                    <optgroup label="男声音色">
                      {maleFish.map((v) => <option key={v.id} value={v.id}>{v.title}</option>)}
                    </optgroup>
                  )}
                  {femaleFish.length > 0 && (
                    <optgroup label="女声音色">
                      {femaleFish.map((v) => <option key={v.id} value={v.id}>{v.title}</option>)}
                    </optgroup>
                  )}
                  {otherFish.length > 0 && (
                    <optgroup label="其他中文音色">
                      {otherFish.map((v) => <option key={v.id} value={v.id}>{v.title}</option>)}
                    </optgroup>
                  )}
                  <option value="__manual__">✏️ 手动粘贴自定义 Fish ID...</option>
                </select>
              ) : provider === "qwen" && !isManual ? (
                <select
                  value={curId}
                  onChange={(e) => {
                    if (e.target.value === "__manual__") {
                      setManualIds((prev) => ({ ...prev, [ch.name]: true }));
                      return;
                    }
                    const hit = QWEN_PRESETS.find((v) => v.id === e.target.value);
                    onUpdateVoice(ch.name, e.target.value, hit?.name ?? e.target.value);
                  }}
                  className="ui-select text-xs py-1"
                >
                  {QWEN_PRESETS.map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}
                  <option value="__manual__">✏️ 手动填其他百炼音色 ID...</option>
                </select>
              ) : (
                <div className="flex items-center gap-1">
                  <input
                    value={curId}
                    onChange={(e) => onUpdateVoice(ch.name, e.target.value, e.target.value || "自定义音色")}
                    placeholder={provider === "fish" ? "粘贴 Fish Model ID 或留空自动选声" : "输入音色 ID，如 alloy / nova"}
                    className="ui-input font-mono text-[11px] py-1 flex-1 min-w-0"
                  />
                  {isManual && (
                    <button
                      type="button"
                      onClick={() => setManualIds((prev) => ({ ...prev, [ch.name]: false }))}
                      className="ui-btn text-[10.5px] py-1 px-1.5 shrink-0"
                    >
                      列表
                    </button>
                  )}
                </div>
              )}

              {(curName || entry?.reason) && (
                <div
                  className="text-[10.5px] text-[var(--studio-text-muted)] truncate"
                  title={`${curName} ${entry?.reason ?? ""}`}
                >
                  {curName}
                  {entry?.reason ? ` · ${entry.reason}` : ""}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
