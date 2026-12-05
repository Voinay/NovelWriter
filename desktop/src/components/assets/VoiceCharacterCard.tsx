/**
 * VoiceCharacterCard.tsx —— 单角色三通道声音与多语种/方言选角编辑卡。
 *
 * 从 `VoiceStudioEditor` 抽离，单文件聚焦单个角色的多语种锁、捏音色、★自建库选角与单句干声兜底。
 */

import React from "react";

import { Copy, Download, FileAudio, Loader2, Pin, Play, Sparkles, Star, Trash2, Upload, Volume2, VolumeX } from "lucide-react";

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
  breezeReady: boolean;
  canLockBreezeRef: boolean;
  isAbsent?: boolean;
  customVoices: CustomVoiceEntry[];
  doubaoPresets: VoicePreset[];
  minimaxPresets: VoicePreset[];
  supportedLanguages: LanguageDialectOption[];
  onChange: (patch: Partial<CharacterVoiceEntry>) => void;
  onDesignVoice: () => void;
  onBreezeDesign: () => void;
  onLockBreezeRef: () => void;
  onClearRef: () => void;
  onRemoveVoiceOnly?: () => void;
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
  breezeReady,
  canLockBreezeRef,
  isAbsent,
  customVoices,
  doubaoPresets,
  minimaxPresets,
  supportedLanguages,
  onChange,
  onDesignVoice,
  onBreezeDesign,
  onLockBreezeRef,
  onClearRef,
  onRemoveVoiceOnly,
  onSaveToLibrary,
  onUploadRefFile,
  onPreview,
  onCopyPrompt,
}) => {
  const primarySample = entry.voice_samples?.primary_timbre?.transcript ?? "";
  const langVal = entry.language_or_dialect ?? entry.dialect_tag ?? "中文·普通话";
  const isNarratorCard = Boolean(entry.is_narrator || entry.name === "旁白");
  const isMuted = Boolean(entry.no_dialogue);

  return (
    <div className={`ui-card p-4 space-y-3 ${isNarratorCard ? "border-[var(--studio-accent)]" : ""} ${isMuted ? "opacity-75" : ""}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="serif-heading font-bold text-base">
            {isNarratorCard ? `🎙 ${entry.name}` : entry.name}
          </span>
          <span className="text-[var(--studio-text-muted)]">{entry.role ?? ""}</span>
          {entry.voice_only && (
            <span className="ui-badge text-[10px]" title="仅在有声/配音中出现，不占视觉画图卡">纯发声</span>
          )}
          {isAbsent && !isNarratorCard && (
            <span className="ui-badge text-[10px]" title="该角色在当前全书正文中暂未出场（已删戏或待后续登场），不会自动删除，可点右侧按钮手动移除">
              未在正文出场
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {!isNarratorCard && (
            <button
              type="button"
              onClick={() => onChange({ no_dialogue: !isMuted })}
              className="ui-btn py-0.5 px-2 text-[11px]"
              title="天生哑巴或无台词人物可标记静音，仍在故事和视觉卡中完整保留；若需内心独白心声可随时恢复"
            >
              {isMuted ? <Volume2 className="w-3 h-3" /> : <VolumeX className="w-3 h-3" />}
              <span>{isMuted ? "恢复配音" : "无对白"}</span>
            </button>
          )}
          {onRemoveVoiceOnly && (
            <button type="button" onClick={onRemoveVoiceOnly} className="ui-btn py-0.5 px-1.5 text-[11px] text-[var(--studio-danger)]" title={isAbsent ? "手动移除此未出场角色卡" : "移除此纯发声配角"}>
              <Trash2 className="w-3 h-3" />
            </button>
          )}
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
            <span className="ui-badge ui-badge--success" title="已自动永久保存到本地磁盘，关闭软件不丢失，可随时覆盖或取消">
              <FileAudio className="w-3 h-3" /> 已锁定落盘
            </span>
          )}
        </div>
      </div>

      {isMuted ? (
        <div className="rounded-lg border border-dashed border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 text-[11px] text-[var(--studio-text-secondary)]">
          🔇 已标记为<strong>无对白 / 静音角色</strong>（如天生哑巴、昏迷角色）：人物在故事和「④ 角色造型」中依然完整保留，配音时跳过此卡。若该角色有内心独白（OS）需要专属心声，点右上角「恢复配音」即可重新配置。
        </div>
      ) : (
        <>
      <div className="p-2.5 rounded-lg bg-[var(--studio-elevated)] space-y-1.5">
        <div className="flex flex-wrap items-center justify-between gap-1">
          <span className="font-semibold text-[var(--studio-accent)]">
            ① 专属捏音色抽卡 Prompt
          </span>
          <div className="flex items-center gap-1">
            <button type="button" onClick={onCopyPrompt} className="ui-btn py-0.5 px-2 text-[11px]">
              <Copy className="w-3 h-3" /> 复制
            </button>
            {breezeReady && (
              <button
                type="button"
                disabled={busy}
                onClick={onBreezeDesign}
                className="ui-btn ui-btn--primary py-0.5 px-2 text-[11px]"
                title="使用已检测就绪的本地 Breeze-TTS-2 免费离线捏音色（每次点击换新种子）"
              >
                {busy ? <Loader2 className="w-3 h-3 animate-spin" /> : <Sparkles className="w-3 h-3" />} 本地捏音色
              </button>
            )}
            <button
              type="button"
              disabled={busy}
              onClick={onDesignVoice}
              className={`ui-btn py-0.5 px-2 text-[11px] ${breezeReady ? "" : "ui-btn--primary"}`}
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
              <>
                <button
                  type="button"
                  onClick={() => onPreview(true)}
                  className="ui-btn py-1 px-2 text-xs"
                >
                  <Play className="w-3 h-3" /> 听参考声纹
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={onClearRef}
                  className="ui-btn py-1 px-2 text-xs text-[var(--studio-danger)]"
                  title="取消当前定妆参考音并清理旧文件，方便重新捏音色"
                >
                  <Trash2 className="w-3 h-3" /> 取消绑定
                </button>
              </>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            {canLockBreezeRef && (
              <button
                type="button"
                disabled={busy}
                onClick={onLockBreezeRef}
                className="ui-btn ui-btn--primary py-1 px-2.5 text-xs"
                title="将该段本地试听音色锁定为定妆参考音，自动同步给 ⑤ 有声工坊"
              >
                <Pin className="w-3.5 h-3.5" /> 锁定为定妆参考音
              </button>
            )}
            <button
              type="button"
              disabled={busy}
              onClick={() => onPreview(false)}
              className="ui-btn py-1 px-2.5 text-xs"
            >
              <Play className="w-3.5 h-3.5" /> {breezeReady ? "本地合成试听" : "合成试听此句"}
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

        {canLockBreezeRef && (
          <p className="m-0 text-[11px] text-[var(--studio-accent)]">
            当前为临时试听（关闭软件会清空）；满意请点上方「锁定为定妆参考音」自动永久保存{entry.local_reference_audio ? "并覆盖旧声纹" : ""}。
          </p>
        )}

        {audioUrl && <audio controls src={audioUrl} className="w-full h-8" />}
      </div>
        </>
      )}
    </div>
  );
};
