/**
 * VoiceStudioEditor.tsx —— 多语种（英/日/韩/德/西）+ 中文全方言 + ★自建音色库 角色选角台容器。
 */

import React, { useEffect, useState } from "react";

import { Save } from "lucide-react";

import { CustomVoiceLibraryPanel } from "./CustomVoiceLibraryPanel";
import { VoiceCharacterCard } from "./VoiceCharacterCard";

import {
  designCharacterVoice,
  previewCharacterVoice,
  saveCustomVoiceEntry,
  saveVoiceCast,
  uploadReferenceAudio,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CharacterVoiceEntry } from "../../types";

export const VoiceStudioEditor: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const voiceCatalogs = useStudioStore((s) => s.voiceCatalogs);
  const customVoices = useStudioStore((s) => s.customVoices);
  const setCustomVoices = useStudioStore((s) => s.setCustomVoices);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [chars, setChars] = useState<CharacterVoiceEntry[]>([]);
  const [busyChar, setBusyChar] = useState<string | null>(null);
  const [audioMap, setAudioMap] = useState<Record<string, string>>({});

  useEffect(() => {
    if (activeDetail?.voiceCast?.characters) {
      setChars(structuredClone(activeDetail.voiceCast.characters));
    }
  }, [activeDetail?.voiceCast, activeDetail?.overview.slug]);

  if (!activeDetail) return null;
  const slug = activeDetail.overview.slug;

  const updateEntry = (idx: number, patch: Partial<CharacterVoiceEntry>) => {
    setChars((prev) => prev.map((c, i) => (i === idx ? { ...c, ...patch } : c)));
  };

  const handleSaveAll = async () => {
    try {
      const { data, timestamp } = await saveVoiceCast(slug, {
        ...activeDetail.voiceCast,
        characters: chars,
      });
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "全角色音色、语种/方言锁与抽卡词已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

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
      const { data } = await previewCharacterVoice({
        slug,
        characterName: entry.name,
        playLocalRef: playLocal,
        customLine: entry.voice_samples?.primary_timbre?.transcript,
      });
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

  return (
    <div className="space-y-4 text-xs">
      <CustomVoiceLibraryPanel />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[var(--studio-text-secondary)]">
          共 {chars.length} 位角色 · 双平台选择器均支持「★ 我的自建音色 + 中文全方言 + 英/日/韩/德/西多语种 + 手填克隆ID」
        </span>
        <button
          type="button"
          onClick={() => void handleSaveAll()}
          className="ui-btn ui-btn--primary text-xs"
        >
          <Save className="w-3.5 h-3.5" /> 保存全剧音色与语种锁
        </button>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {chars.map((entry, idx) => (
          <VoiceCharacterCard
            key={entry.character_id}
            idx={idx}
            entry={entry}
            busy={busyChar === entry.name}
            audioUrl={audioMap[entry.name]}
            customVoices={customVoices}
            doubaoPresets={voiceCatalogs?.doubaoTts2 ?? []}
            minimaxPresets={voiceCatalogs?.minimaxSpeech28 ?? []}
            supportedLanguages={voiceCatalogs?.supportedLanguages ?? []}
            onChange={(patch) => updateEntry(idx, patch)}
            onDesignVoice={() => void handleDesignVoice(entry, idx)}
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
