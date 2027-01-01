/**
 * AudioTtsSettingsSection.tsx —— 有声读物 4 大 TTS 引擎（Fish / 豆包 3.0 / Qwen / 自定义）与可选盲听质检配置页。
 */

import React, { useEffect, useState } from "react";

import { CheckCircle2, Save } from "lucide-react";

import {
  fetchAudioSettings,
  fetchAudiobookCatalog,
  saveAudioSettings,
} from "../../services/audiobookService";
import { HappyShrimpAccountCard } from "./HappyShrimpAccountCard";
import { LocalBreezeSettingsCard } from "./LocalBreezeSettingsCard";
import { MusicEngineSettingsSection } from "./MusicEngineSettingsSection";
import { useStudioStore } from "../../store/useStudioStore";

import type { AudioSettingsInput, FishModelOption, MaskedAudioSettings } from "../../types/audiobook";

interface AudioTtsSettingsSectionProps {
  modalOpen: boolean;
}

const EMPTY_FORM: AudioSettingsInput = {
  volcengineBaseUrl: "https://voice.cn-beijing.volces.com/api/v3/text-to-speech",
  volcengineApiKey: "",
  volcengineModel: "doubao-seed-tts-3.0",
  fishAudioBaseUrl: "https://api.fish.audio",
  fishAudioApiKey: "",
  fishAudioModel: "s3-pro-free",
  fishAudioProxy: "",
  qwenTtsBaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
  qwenTtsApiKey: "",
  qwenTtsModel: "qwen-audio-3.1-tts-plus",
  customTtsBaseUrl: "",
  customTtsApiKey: "",
  customTtsModel: "gpt-4o-mini-tts",
  customTtsVoice: "alloy",
  audioBgmDir: "",
  audioSfxDir: "",
  audioQaEnabled: false,
  audioQaProtocol: "gemini",
  audioQaBaseUrl: "https://generativelanguage.googleapis.com/v1beta",
  audioQaApiKey: "",
  audioQaModel: "gemini-3.5-flash-lite",
};

export const AudioTtsSettingsSection: React.FC<AudioTtsSettingsSectionProps> = ({ modalOpen }) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [saving, setSaving] = useState(false);
  const [masked, setMasked] = useState<MaskedAudioSettings | null>(null);
  const [fishModels, setFishModels] = useState<FishModelOption[]>([]);
  const [form, setForm] = useState<AudioSettingsInput>(EMPTY_FORM);

  useEffect(() => {
    if (!modalOpen) return;
    let alive = true;
    void Promise.all([fetchAudioSettings(), fetchAudiobookCatalog()])
      .then(([sRes, cRes]) => {
        if (!alive) return;
        const d = sRes.data;
        setMasked(d);
        setFishModels(cRes.data.fishModels);
        setForm({
          volcengineBaseUrl: d.volcengineBaseUrl,
          volcengineApiKey: "",
          volcengineModel: d.volcengineModel,
          fishAudioBaseUrl: d.fishAudioBaseUrl,
          fishAudioApiKey: "",
          fishAudioModel: d.fishAudioModel,
          fishAudioProxy: d.fishAudioProxy,
          qwenTtsBaseUrl: d.qwenTtsBaseUrl,
          qwenTtsApiKey: "",
          qwenTtsModel: d.qwenTtsModel,
          customTtsBaseUrl: d.customTtsBaseUrl,
          customTtsApiKey: "",
          customTtsModel: d.customTtsModel,
          customTtsVoice: d.customTtsVoice,
          audioBgmDir: d.audioBgmDir,
          audioSfxDir: d.audioSfxDir,
          audioQaEnabled: d.audioQaEnabled,
          audioQaProtocol: d.audioQaProtocol,
          audioQaBaseUrl: d.audioQaBaseUrl,
          audioQaApiKey: "",
          audioQaModel: d.audioQaModel,
        });
      })
      .catch(() => {
        /* 静默降级 */
      });
    return () => {
      alive = false;
    };
  }, [modalOpen]);

  const patch = (p: Partial<AudioSettingsInput>) => setForm((prev) => ({ ...prev, ...p }));

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data } = await saveAudioSettings(form);
      setMasked(data);
      patch({ volcengineApiKey: "", fishAudioApiKey: "", qwenTtsApiKey: "", customTtsApiKey: "", audioQaApiKey: "" });
      pushToast("success", "有声工坊 4 大 TTS 引擎与盲听设置已安全保存（0600 隔离）");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-3 text-xs">
      {/* 0. 跨平台本地 Breeze-TTS-2 */}
      <LocalBreezeSettingsCard modalOpen={modalOpen} />

      {/* 1. Fish Audio */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2">
        <div className="flex items-center justify-between">
          <span className="font-bold">🐟 Fish Audio（$0 免费高表现力 · 自动跟随全局代理）</span>
          {masked?.fishAudioKeyConfigured && (
            <span className="text-[var(--studio-success)] inline-flex items-center gap-1 text-[11px]">
              <CheckCircle2 className="w-3 h-3" /> 已配置
            </span>
          )}
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input value={form.fishAudioBaseUrl} onChange={(e) => patch({ fishAudioBaseUrl: e.target.value })} placeholder="https://api.fish.audio" className="ui-input font-mono text-xs py-1" />
          <input type="password" value={form.fishAudioApiKey} onChange={(e) => patch({ fishAudioApiKey: e.target.value })} placeholder={masked?.fishAudioKeyConfigured ? "留空保持现有 Key" : "Fish Audio API Key"} className="ui-input font-mono text-xs py-1" />
          <input list="nw-fish-model-presets" value={form.fishAudioModel} onChange={(e) => patch({ fishAudioModel: e.target.value })} placeholder="s3-pro-free（可手填）" className="ui-input font-mono text-xs py-1" />
        </div>
        <datalist id="nw-fish-model-presets">
          {fishModels.map((m) => (
            <option key={m.id} value={m.id}>{m.label}</option>
          ))}
        </datalist>
      </div>

      {/* 2. 豆包 Seed-TTS 3.0 */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2">
        <div className="flex items-center justify-between">
          <span className="font-bold">🎙️ 豆包 Seed-TTS 3.0（国内直连免代理）</span>
          {masked?.volcengineKeyConfigured && (
            <span className="text-[var(--studio-success)] inline-flex items-center gap-1 text-[11px]">
              <CheckCircle2 className="w-3 h-3" /> 已配置
            </span>
          )}
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input value={form.volcengineBaseUrl} onChange={(e) => patch({ volcengineBaseUrl: e.target.value })} placeholder="https://voice.cn-beijing.volces.com/api/v3/text-to-speech" className="ui-input font-mono text-xs py-1" />
          <input type="password" value={form.volcengineApiKey} onChange={(e) => patch({ volcengineApiKey: e.target.value })} placeholder={masked?.volcengineKeyConfigured ? "留空保持现有 Key" : "火山语音 X-Api-Key"} className="ui-input font-mono text-xs py-1" />
          <input value={form.volcengineModel} onChange={(e) => patch({ volcengineModel: e.target.value })} placeholder="doubao-seed-tts-3.0" className="ui-input font-mono text-xs py-1" />
        </div>
      </div>

      {/* 3. 阿里百炼 Qwen TTS */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2">
        <div className="flex items-center justify-between">
          <span className="font-bold">☁️ 阿里百炼 Qwen TTS（可选）</span>
          {masked?.qwenTtsKeyConfigured && (
            <span className="text-[var(--studio-success)] inline-flex items-center gap-1 text-[11px]">
              <CheckCircle2 className="w-3 h-3" /> 已配置
            </span>
          )}
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input value={form.qwenTtsBaseUrl} onChange={(e) => patch({ qwenTtsBaseUrl: e.target.value })} placeholder="https://dashscope.aliyuncs.com/compatible-mode/v1" className="ui-input font-mono text-xs py-1" />
          <input type="password" value={form.qwenTtsApiKey} onChange={(e) => patch({ qwenTtsApiKey: e.target.value })} placeholder={masked?.qwenTtsKeyConfigured ? "留空保持现有 Key" : "DashScope API Key"} className="ui-input font-mono text-xs py-1" />
          <input value={form.qwenTtsModel} onChange={(e) => patch({ qwenTtsModel: e.target.value })} placeholder="qwen-audio-3.1-tts-plus" className="ui-input font-mono text-xs py-1" />
        </div>
      </div>

      {/* 4. 通用自定义 OpenAI 兼容 TTS */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2">
        <div className="font-bold">🛠️ 自定义 TTS（OpenAI `/v1/audio/speech` 兼容：硅基流动 / 本地 CosyVoice / IndexTTS / Kokoro）</div>
        <div className="grid grid-cols-1 sm:grid-cols-4 gap-2">
          <input value={form.customTtsBaseUrl} onChange={(e) => patch({ customTtsBaseUrl: e.target.value })} placeholder="http://127.0.0.1:8880/v1" className="ui-input font-mono text-xs py-1" />
          <input type="password" value={form.customTtsApiKey} onChange={(e) => patch({ customTtsApiKey: e.target.value })} placeholder={masked?.customTtsKeyConfigured ? "留空保持不变" : "API Key（本地可空）"} className="ui-input font-mono text-xs py-1" />
          <input value={form.customTtsModel} onChange={(e) => patch({ customTtsModel: e.target.value })} placeholder="gpt-4o-mini-tts" className="ui-input font-mono text-xs py-1" />
          <input value={form.customTtsVoice} onChange={(e) => patch({ customTtsVoice: e.target.value })} placeholder="默认音色如 alloy" className="ui-input font-mono text-xs py-1" />
        </div>
      </div>

      {/* 5. 可选盲听质检模型（可一键彻底关闭） */}
      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="inline-flex items-center gap-2 font-bold cursor-pointer">
            <input
              type="checkbox"
              checked={form.audioQaEnabled}
              onChange={(e) => patch({ audioQaEnabled: e.target.checked })}
            />
            <span>👂 启用 1 轮盲听 Audio QA 质检（完全可选，取消勾选即跳过）</span>
          </label>
          {form.audioQaEnabled && masked?.audioQaKeyConfigured && (
            <span className="text-[var(--studio-success)] inline-flex items-center gap-1 text-[11px]">
              <CheckCircle2 className="w-3 h-3" /> 就绪
            </span>
          )}
        </div>
        <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
          盲听质检需支持原生音频输入的模型。推荐：<strong>gemini-3.5-flash-lite</strong> / <strong>gemini-4-hydrogen</strong>（Gemini 原生）或 <strong>qwen-omni-turbo</strong>（OpenAI 音频兼容）。若不配置，直接取消勾选即可正常生成 `.mp3`。
        </p>

        {form.audioQaEnabled && (
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2 pt-1">
            <select
              value={form.audioQaProtocol}
              onChange={(e) =>
                patch({
                  audioQaProtocol: e.target.value,
                  audioQaBaseUrl:
                    e.target.value === "openai_chat"
                      ? "https://dashscope.aliyuncs.com/compatible-mode/v1"
                      : "https://generativelanguage.googleapis.com/v1beta",
                })
              }
              className="ui-select text-xs py-1"
            >
              <option value="gemini">Gemini 原生音频</option>
              <option value="openai_chat">OpenAI 音频兼容</option>
            </select>
            <input value={form.audioQaBaseUrl} onChange={(e) => patch({ audioQaBaseUrl: e.target.value })} placeholder="接口 Base URL" className="ui-input font-mono text-xs py-1" />
            <input type="password" value={form.audioQaApiKey} onChange={(e) => patch({ audioQaApiKey: e.target.value })} placeholder={masked?.audioQaKeyConfigured ? "留空保持现有 Key" : "盲听模型 API Key"} className="ui-input font-mono text-xs py-1" />
            <input value={form.audioQaModel} onChange={(e) => patch({ audioQaModel: e.target.value })} placeholder="gemini-3.5-flash-lite" className="ui-input font-mono text-xs py-1" />
          </div>
        )}
      </div>

      {/* HappyShrimp 官网账号音乐授权（非官方接入 · PKCE 回环） */}
      <HappyShrimpAccountCard modalOpen={modalOpen} />

      {/* 配乐 / BGM 音乐生成引擎（云端自由新增 + 本地开源独立区） */}
      <MusicEngineSettingsSection modalOpen={modalOpen} />

      {/* 本地 BGM 与物理 Foley 音效目录 */}
      <div className="grid grid-cols-1 sm:grid-cols-12 gap-2 pt-1 items-end">
        <div className="sm:col-span-4">
          <label className="block text-[11px] font-semibold mb-1">本地 BGM 情绪库目录</label>
          <input value={form.audioBgmDir} onChange={(e) => patch({ audioBgmDir: e.target.value })} placeholder="./bgm_library" className="ui-input font-mono text-xs py-1" />
        </div>
        <div className="sm:col-span-5">
          <label className="block text-[11px] font-semibold mb-1">本地物理音效库目录（Foley SFX）</label>
          <input value={form.audioSfxDir} onChange={(e) => patch({ audioSfxDir: e.target.value })} placeholder="~/Music/百万剪辑狮的音效库" className="ui-input font-mono text-xs py-1" />
        </div>
        <div className="sm:col-span-3 flex justify-end">
          <button type="button" disabled={saving} onClick={() => void handleSave()} className="ui-btn ui-btn--primary text-xs">
            <Save className="w-3.5 h-3.5" />
            <span>{saving ? "保存中..." : "保存配置"}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
