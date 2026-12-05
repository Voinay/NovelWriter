/**
 * VoiceStudioEditor.tsx —— 多语种 + 中文全方言 + 默认开启「旁白」+ 本地 Breeze 捏音色/定妆参考音选角台。
 */

import React, { useEffect, useState } from "react";

import { CheckCircle2, KeyRound, Save } from "lucide-react";

import { AddVoiceSpeakerBar } from "./AddVoiceSpeakerBar";
import { CustomVoiceLibraryPanel } from "./CustomVoiceLibraryPanel";
import { VoiceCharacterCard } from "./VoiceCharacterCard";

import {
  breezeClearReferenceAudio,
  breezeDesignCharacterVoice,
  breezeLockReferenceAudio,
  breezePreviewCharacterVoice,
  probeBreezeStatus,
} from "../../services/audiobookService";
import {
  designCharacterVoice,
  previewCharacterVoice,
  saveCustomVoiceEntry,
  saveVoiceCast,
  uploadReferenceAudio,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CharacterVoiceEntry } from "../../types";
import type { BreezeStatusView } from "../../types/audiobook";

export const VoiceStudioEditor: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const voiceCatalogs = useStudioStore((s) => s.voiceCatalogs);
  const customVoices = useStudioStore((s) => s.customVoices);
  const settingsModalOpen = useStudioStore((s) => s.settingsModalOpen);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const setCustomVoices = useStudioStore((s) => s.setCustomVoices);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [chars, setChars] = useState<CharacterVoiceEntry[]>([]);
  const [narratorEnabled, setNarratorEnabled] = useState<boolean>(true);
  const [busyChar, setBusyChar] = useState<string | null>(null);
  const [audioMap, setAudioMap] = useState<Record<string, string>>({});
  const [breezeTrialMap, setBreezeTrialMap] = useState<Record<string, { url: string; text: string }>>({});
  const [seedMap, setSeedMap] = useState<Record<string, number>>({});
  const [breezeStatus, setBreezeStatus] = useState<BreezeStatusView | null>(null);

  useEffect(() => {
    if (activeDetail?.voiceCast?.characters) {
      setChars(structuredClone(activeDetail.voiceCast.characters));
      setNarratorEnabled(activeDetail.voiceCast.narrator_enabled ?? true);
    }
  }, [activeDetail?.voiceCast, activeDetail?.overview.slug]);

  useEffect(() => {
    if (settingsModalOpen) return;
    let alive = true;
    void probeBreezeStatus()
      .then(({ data }) => {
        if (alive) setBreezeStatus(data);
      })
      .catch(() => {
        /* 静默降级 */
      });
    return () => {
      alive = false;
    };
  }, [settingsModalOpen]);

  if (!activeDetail) return null;
  const slug = activeDetail.overview.slug;
  const breezeReady = Boolean(breezeStatus?.ready);

  const updateEntry = (idx: number, patch: Partial<CharacterVoiceEntry>) => {
    setChars((prev) => prev.map((c, i) => (i === idx ? { ...c, ...patch } : c)));
  };

  const handleSaveAll = async (overrideNarrator?: boolean, overrideChars?: CharacterVoiceEntry[]) => {
    const nextNarrator = overrideNarrator ?? narratorEnabled;
    const nextChars = overrideChars ?? chars;
    try {
      const { data, timestamp } = await saveVoiceCast(slug, {
        ...activeDetail.voiceCast,
        narrator_enabled: nextNarrator,
        characters: nextChars,
      });
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "全角色音色、旁白开关、语种/方言锁与抽卡词已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handleAddVoiceOnly = (entry: CharacterVoiceEntry) => {
    const next = [...chars, entry];
    setChars(next);
    void handleSaveAll(undefined, next);
  };
  const handleRemoveVoiceOnly = (idx: number) => {
    const next = chars.filter((_, i) => i !== idx);
    setChars(next);
    void handleSaveAll(undefined, next);
  };
  const handleToggleNarrator = (checked: boolean) => { setNarratorEnabled(checked); void handleSaveAll(checked); };

  const handleDesignVoice = async (entry: CharacterVoiceEntry, idx: number) => {
    setBusyChar(entry.name);
    try {
      const line = entry.voice_samples?.primary_timbre?.transcript ?? "";
      const { data } = await designCharacterVoice({
        slug,
        characterName: entry.name,
        designPrompt: entry.voice_design_prompt,
        previewText: line,
      });
      if (data.voiceId && data.voiceId !== "pending-voice-design") {
        updateEntry(idx, {
          minimax_speech_2_8: { ...entry.minimax_speech_2_8, voice_id: data.voiceId },
        });
      }
      if (data.audioDataUrl) {
        setAudioMap((m) => ({ ...m, [entry.name]: data.audioDataUrl! }));
        pushToast("success", `已为「${entry.name}」捏出新音色：${data.voiceId}（可点 ★ 存自建库）`);
      } else if (data.fallbackNotice) {
        pushToast("info", data.fallbackNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyChar(null);
    }
  };

  const handleBreezeDesign = async (entry: CharacterVoiceEntry) => {
    setBusyChar(entry.name);
    try {
      const nextSeed = (seedMap[entry.name] ?? 41) + 1;
      setSeedMap((m) => ({ ...m, [entry.name]: nextSeed }));
      const line = entry.voice_samples?.primary_timbre?.transcript ?? "";
      const { data } = await breezeDesignCharacterVoice({
        slug,
        characterName: entry.name,
        designPrompt: entry.voice_design_prompt,
        previewText: line,
        seed: nextSeed,
      });
      if (data.audioDataUrl) {
        setAudioMap((m) => ({ ...m, [entry.name]: data.audioDataUrl! }));
        setBreezeTrialMap((m) => ({ ...m, [entry.name]: { url: data.audioDataUrl!, text: data.sampleLine } }));
        pushToast("success", `本地 Breeze 已为「${entry.name}」生成试听音色（种子 #${nextSeed}），满意可点「锁定为定妆参考音」`);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyChar(null);
    }
  };

  const handleLockBreezeRef = async (entry: CharacterVoiceEntry) => {
    const trial = breezeTrialMap[entry.name];
    if (!trial) return;
    setBusyChar(entry.name);
    try {
      const { data, timestamp } = await breezeLockReferenceAudio({
        slug,
        characterName: entry.name,
        previewText: trial.text,
        designPrompt: entry.voice_design_prompt,
        audioDataUrl: trial.url,
      });
      applyUpdatedDetail(data, timestamp);
      setBreezeTrialMap((m) => { const next = { ...m }; delete next[entry.name]; return next; });
      pushToast("success", `已将「${entry.name}」锁定并永久落盘！重启软件不丢失，⑤ 有声工坊将自动复用。`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyChar(null);
    }
  };

  const handleClearRef = async (entry: CharacterVoiceEntry) => {
    setBusyChar(entry.name);
    try {
      const { data, timestamp } = await breezeClearReferenceAudio(slug, entry.name);
      applyUpdatedDetail(data, timestamp);
      setAudioMap((m) => { const next = { ...m }; delete next[entry.name]; return next; });
      setBreezeTrialMap((m) => { const next = { ...m }; delete next[entry.name]; return next; });
      pushToast("info", `已取消「${entry.name}」的定妆参考音，可随时重新捏音色或上传新声纹。`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyChar(null);
    }
  };

  const handleSaveRoleVoiceToLibrary = async (entry: CharacterVoiceEntry) => {
    try {
      const vid = entry.minimax_speech_2_8.voice_id || entry.doubao_tts_2_0.voice_id;
      const { data } = await saveCustomVoiceEntry({
        label: `${entry.name}专属音色`,
        provider: "minimax",
        voiceId: vid,
        languageOrDialect: entry.language_or_dialect ?? entry.dialect_tag ?? "中文·普通话",
        designPrompt: entry.voice_design_prompt,
        fileName: `${entry.character_id}.mp3`,
        base64Audio: audioMap[entry.name],
      });
      setCustomVoices(data);
      pushToast("success", `已将「${entry.name}专属音色」存入 ★ 我的自建音色库！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handleUploadFile = (characterName: string, file: File) => {
    const reader = new FileReader();
    reader.onload = () => {
      void (async () => {
        setBusyChar(characterName);
        try {
          const { data, timestamp } = await uploadReferenceAudio({
            slug,
            characterName,
            fileName: file.name,
            base64Audio: String(reader.result ?? ""),
          });
          applyUpdatedDetail(data, timestamp);
          pushToast("success", `已绑定「${characterName}」参考声纹：${file.name}`);
        } catch (err) {
          pushToast("error", err instanceof Error ? err.message : String(err));
        } finally {
          setBusyChar(null);
        }
      })();
    };
    reader.readAsDataURL(file);
  };

  const handlePreview = async (entry: CharacterVoiceEntry, playLocal: boolean) => {
    setBusyChar(entry.name);
    try {
      const { data } = !playLocal && breezeReady
        ? await breezePreviewCharacterVoice({ slug, characterName: entry.name, customLine: entry.voice_samples?.primary_timbre?.transcript })
        : await previewCharacterVoice({ slug, characterName: entry.name, playLocalRef: playLocal, customLine: entry.voice_samples?.primary_timbre?.transcript });
      if (data.audioDataUrl) {
        setAudioMap((m) => ({ ...m, [entry.name]: data.audioDataUrl! }));
      } else if (data.fallbackNotice) {
        pushToast("info", data.fallbackNotice);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyChar(null);
    }
  };

  const absentSet = new Set(activeDetail.syncStatus?.absentCharacterNames ?? []);
  const visibleChars = chars
    .map((entry, idx) => ({ entry, idx }))
    .filter(({ entry }) => narratorEnabled || !(entry.is_narrator || entry.name === "旁白"));

  return (
    <div className="space-y-4 text-xs">
      <CustomVoiceLibraryPanel />

      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] px-3 py-2">
        <div className="flex flex-wrap items-center gap-3">
          <label className="inline-flex items-center gap-1.5 font-semibold cursor-pointer">
            <input
              type="checkbox"
              checked={narratorEnabled}
              onChange={(e) => handleToggleNarrator(e.target.checked)}
            />
            <span>🎙 启用「旁白」音色卡（默认开启）</span>
          </label>
          {breezeReady ? (
            <span className="inline-flex items-center gap-1 text-[11px] text-[var(--studio-success)] font-medium">
              <CheckCircle2 className="w-3.5 h-3.5" />
              <span>🍃 本地 Breeze 已就绪 · 定妆参考音自动同步至 ⑤ 有声工坊</span>
            </span>
          ) : (
            <button
              type="button"
              onClick={() => setSettingsModalOpen(true)}
              className="ui-btn py-0.5 px-2 text-[11px]"
            >
              <KeyRound className="w-3 h-3" /> 配置本地 Breeze-TTS-2
            </button>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <AddVoiceSpeakerBar
            existingNames={new Set(chars.map((c) => c.name.trim()))}
            nextIndex={chars.length + 1}
            onAdd={handleAddVoiceOnly}
          />
          <button type="button" onClick={() => void handleSaveAll()} className="ui-btn ui-btn--primary text-xs">
            <Save className="w-3.5 h-3.5" /> 保存全剧音色与语种锁
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {visibleChars.map(({ entry, idx }) => (
          <VoiceCharacterCard
            key={entry.character_id}
            idx={idx}
            entry={entry}
            busy={busyChar === entry.name}
            audioUrl={audioMap[entry.name]}
            breezeReady={breezeReady}
            canLockBreezeRef={Boolean(breezeTrialMap[entry.name])}
            isAbsent={absentSet.has(entry.name)}
            customVoices={customVoices}
            doubaoPresets={voiceCatalogs?.doubaoTts2 ?? []}
            minimaxPresets={voiceCatalogs?.minimaxSpeech28 ?? []}
            supportedLanguages={voiceCatalogs?.supportedLanguages ?? []}
            onChange={(patch) => updateEntry(idx, patch)}
            onDesignVoice={() => void handleDesignVoice(entry, idx)}
            onBreezeDesign={() => void handleBreezeDesign(entry)}
            onLockBreezeRef={() => void handleLockBreezeRef(entry)}
            onClearRef={() => void handleClearRef(entry)}
            onRemoveVoiceOnly={entry.voice_only || absentSet.has(entry.name) ? () => handleRemoveVoiceOnly(idx) : undefined}
            onSaveToLibrary={() => void handleSaveRoleVoiceToLibrary(entry)}
            onUploadRefFile={(f) => handleUploadFile(entry.name, f)}
            onPreview={(playLocal) => void handlePreview(entry, playLocal)}
            onCopyPrompt={() => {
              void navigator.clipboard.writeText(entry.voice_design_prompt);
              pushToast("success", `已复制「${entry.name}」捏音色提示词`);
            }}
          />
        ))}
      </div>
    </div>
  );
};
