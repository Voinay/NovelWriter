/**
 * VoiceCharacterCard.tsx —— 单角色三通道声音与多语种/方言选角编辑卡。
 *
 * 从 `VoiceStudioEditor` 抽离，单文件聚焦单个角色的多语种锁、捏音色、★自建库选角与单句干声兜底。
 */

import React from "react";

import { Copy, Download, FileAudio, Play, Sparkles, Star, Upload } from "lucide-react";

import type {
  CharacterVoiceEntry,
  CustomVoiceEntry,
  LanguageDialectOption,
  VoicePreset,
} from "../../types";

interface VoiceCharacterCardProps {
  idx: number;
  entry: CharacterVoiceEntry;
  busy: boolean;
  audioUrl?: string;
  customVoices: CustomVoiceEntry[];
  doubaoPresets: VoicePreset[];
  minimaxPresets: VoicePreset[];
  supportedLanguages: LanguageDialectOption[];
  onChange: (patch: Partial<CharacterVoiceEntry>) => void;
  onDesignVoice: () => void;
  onSaveToLibrary: () => void;
  onUploadRefFile: (file: File) => void;
  onPreview: (playLocal: boolean) => void;
  onCopyPrompt: () => void;
}

export const VoiceCharacterCard: React.FC<VoiceCharacterCardProps> = ({
  idx,
  entry,
  busy,
  audioUrl,
  customVoices,
  doubaoPresets,
  minimaxPresets,
  supportedLanguages,
  onChange,
  onDesignVoice,
  onSaveToLibrary,
  onUploadRefFile,
  onPreview,
  onCopyPrompt,
}) => {
  const primarySample = entry.voice_samples?.primary_timbre?.transcript ?? "";
  const langVal = entry.language_or_dialect ?? entry.dialect_tag ?? "中文·普通话";

  return (
    <div className="ui-card p-4 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <span className="serif-heading font-bold text-base">{entry.name}</span>
          <span className="ml-2 text-[var(--studio-text-muted)]">{entry.role ?? ""}</span>
        </div>
        <div className="flex items-center gap-1.5">
          <input
            list={`lang-list-${idx}`}
            value={langVal}
            onChange={(e) =>
              onChange({
                language_or_dialect: e.target.value,
                dialect_tag: e.target.value,
              })
            }
            placeholder="语种/方言锁"
            title="自动锁定分镜口音括号与 TTS 多语种发音"
            className="ui-input py-0.5 px-2 text-xs w-36 font-semibold"
          />
          <datalist id={`lang-list-${idx}`}>
            {supportedLanguages.map((l) => (
              <option key={l.tag} value={l.tag}>
                {l.category}
              </option>
            ))}
          </datalist>
          {entry.local_reference_audio && (
            <span className="ui-badge ui-badge--success">
              <FileAudio className="w-3 h-3" /> 已绑声纹
            </span>
          )}
        </div>
      </div>

      <div className="p-2.5 rounded-lg bg-[var(--studio-elevated)] space-y-1.5">
        <div className="flex flex-wrap items-center justify-between gap-1">
          <span className="font-semibold text-[var(--studio-accent)]">
            ① 专属捏音色抽卡 Prompt
          </span>
          <div className="flex items-center gap-1">
            <button type="button" onClick={onCopyPrompt} className="ui-btn py-0.5 px-2 text-[11px]">
              <Copy className="w-3 h-3" /> 复制
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onDesignVoice}
              className="ui-btn ui-btn--primary py-0.5 px-2 text-[11px]"
            >
              <Sparkles className="w-3 h-3" /> 在线捏音色
            </button>
            <button
              type="button"
              onClick={onSaveToLibrary}
              className="ui-btn py-0.5 px-2 text-[11px]"
              title="将当前音色保存进上方「★ 我的自建音色库」"
            >
              <Star className="w-3 h-3" /> 存自建库
            </button>
          </div>
        </div>
        <textarea
          rows={2}
          value={entry.voice_design_prompt}
          onChange={(e) => onChange({ voice_design_prompt: e.target.value })}
          className="ui-textarea text-xs"
        />
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
        <div>
          <label className="block font-semibold mb-1">字节豆包 2.0 / 自建克隆 ID</label>
          <input
            list={`db-voices-${idx}`}
            value={entry.doubao_tts_2_0.voice_id}
            onChange={(e) =>
              onChange({
                doubao_tts_2_0: { ...entry.doubao_tts_2_0, voice_id: e.target.value },
              })
            }
            placeholder="选预设、★自建或手填 S_xxx"
            className="ui-input font-mono text-xs"
          />
          <datalist id={`db-voices-${idx}`}>
            {customVoices.map((cv) => (
              <option key={cv.id} value={cv.voiceId}>
                {cv.label} ({cv.languageOrDialect})
              </option>
            ))}
            {doubaoPresets.map((v) => (
              <option key={v.id} value={v.id}>
                {v.label}
              </option>
            ))}
          </datalist>
        </div>

        <div>
          <label className="block font-semibold mb-1">MiniMax 2.8 / ★自建音色 ID</label>
          <input
            list={`mm-voices-${idx}`}
            value={entry.minimax_speech_2_8.voice_id}
            onChange={(e) =>
              onChange({
                minimax_speech_2_8: { ...entry.minimax_speech_2_8, voice_id: e.target.value },
              })
            }
            placeholder="选 ★自建、多语种预设或私有ID"
            className="ui-input font-mono text-xs"
          />
          <datalist id={`mm-voices-${idx}`}>
            {customVoices.map((cv) => (
              <option key={cv.id} value={cv.voiceId}>
                {cv.label} ({cv.languageOrDialect})
              </option>
            ))}
            {minimaxPresets.map((v) => (
              <option key={v.id} value={v.id}>
                {v.label}
              </option>
            ))}
          </datalist>
        </div>
      </div>

      <div className="space-y-2 pt-1.5 border-t border-[var(--studio-border)]">
        <input
          value={primarySample}
          onChange={(e) =>
            onChange({
              voice_samples: {
                ...entry.voice_samples,
                primary_timbre: {
                  clip_id: entry.voice_samples?.primary_timbre?.clip_id ?? "timbre",
                  label: "主干参考声纹",
                  minimax_emotion: entry.minimax_speech_2_8.emotion ?? "neutral",
                  vocal_bracket: `（${langVal}口音）`,
                  transcript: e.target.value,
                },
              },
            })
          }
          placeholder="输入主干试音词或任意难念的方言/外语单句合成干声..."
          className="ui-input text-xs"
        />

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <label className="ui-btn py-1 px-2.5 text-xs cursor-pointer">
              <Upload className="w-3.5 h-3.5" />
              <span>上传参考声纹</span>
              <input
                type="file"
                accept=".mp3,.wav,.m4a"
                className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) onUploadRefFile(f);
                }}
              />
            </label>
            {entry.local_reference_audio && (
              <button
                type="button"
                onClick={() => onPreview(true)}
                className="ui-btn py-1 px-2 text-xs"
              >
                <Play className="w-3 h-3" /> 听参考声纹
              </button>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={busy}
              onClick={() => onPreview(false)}
              className="ui-btn py-1 px-2.5 text-xs"
            >
              <Play className="w-3.5 h-3.5" /> 合成试听此句
            </button>
            {audioUrl && (
              <a
                href={audioUrl}
                download={`${entry.name}_干声片段.mp3`}
                className="ui-btn py-1 px-2 text-xs no-underline"
                title="下载此句干声 .mp3 供视频对口型或剪映单句替换兜底"
              >
                <Download className="w-3 h-3" /> 下载干声
              </a>
            )}
          </div>
        </div>

        {audioUrl && <audio controls src={audioUrl} className="w-full h-8" />}
      </div>
    </div>
  );
};
