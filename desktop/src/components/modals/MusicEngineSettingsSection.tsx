/**
 * MusicEngineSettingsSection.tsx —— 极简「云端音乐连接（用户自由新增）+ 本地部署音乐（独立区）」配置组件。
 */

import React, { useEffect, useState } from "react";

import { CheckCircle2, Cpu, Loader2, Music, PlugZap, Plus, Save, Trash2 } from "lucide-react";

import { fetchMusicSettings, probeMusicEndpoint, saveMusicSettings } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

import type {
  LocalMusicSettingsInput,
  MaskedMusicSettings,
  MusicCloudEndpointInput,
} from "../../types/music";

const PROTOCOL_OPTIONS = [
  { value: "auto", label: "自动按模型/地址识别（推荐）" },
  { value: "minimax", label: "MiniMax Music（官服或中转 /v1/music_generation）" },
  { value: "suno_apimart", label: "Suno 中转 · APIMart (/music/generations)" },
  { value: "suno_libapi", label: "Suno 中转 · LibAPI (/model-runtime/invoke)" },
  { value: "suno_newapi", label: "Suno 中转 · NewAPI (/suno/submit/music)" },
  { value: "lyria_gemini", label: "Google Lyria · Gemini 官服或兼容中转" },
  { value: "lyria_apimart", label: "Google Lyria · APIMart FlowMusic 中转" },
  { value: "acemusic", label: "ACEMusic / ACE-Step 云端（官服或中转）" },
  { value: "openai_audio", label: "通用 OpenAI 音频兼容端点" },
];

const LOCAL_ENGINES = [
  { value: "mlx_serve", label: "mlx-serve · Apple Silicon 纯 MLX（ACE-Step 1.5 / MiniMax，默认 localhost:11234）", url: "http://127.0.0.1:11234" },
  { value: "ace_step", label: "ACE-Step 1.5 官方服务（MIT · 默认 localhost:8001）", url: "http://127.0.0.1:8001" },
  { value: "yue", label: "YuE / YuE2（港科大 · 高情绪人声）", url: "http://127.0.0.1:8002" },
  { value: "diffrhythm", label: "DiffRhythm（Apache 2.0 · 极速全曲直出）", url: "http://127.0.0.1:8003" },
  { value: "heartmula", label: "HeartMuLa（Apache 2.0 · 多语种精准歌词对齐）", url: "http://127.0.0.1:8004" },
  { value: "custom_local", label: "自定义本地 HTTP 音乐服务", url: "http://127.0.0.1:8000" },
];

export const MusicEngineSettingsSection: React.FC<{ modalOpen: boolean }> = ({ modalOpen }) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [masked, setMasked] = useState<MaskedMusicSettings | null>(null);
  const [clouds, setClouds] = useState<MusicCloudEndpointInput[]>([]);
  const [localCfg, setLocalCfg] = useState<LocalMusicSettingsInput>({
    enabled: false,
    engine: "mlx_serve",
    serverUrl: "http://127.0.0.1:11234",
    apiKey: "",
    model: "",
  });
  const [localModels, setLocalModels] = useState<string[]>([]);
  const [probingId, setProbingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!modalOpen) return;
    let alive = true;
    void fetchMusicSettings()
      .then(({ data }) => {
        if (!alive) return;
        setMasked(data);
        setClouds(
          data.cloudEndpoints.map((c) => ({
            id: c.id,
            name: c.name,
            protocol: c.protocol,
            baseUrl: c.baseUrl,
            apiKey: "",
            model: c.model,
            cachedModels: c.cachedModels,
          })),
        );
        setLocalCfg({
          enabled: data.local.enabled,
          engine: data.local.engine,
          serverUrl: data.local.serverUrl,
          apiKey: "",
          model: data.local.model,
        });
      })
      .catch(() => { /* 静默降级 */ });
    return () => { alive = false; };
  }, [modalOpen]);

  const addCloud = () => {
    const id = `music-${Date.now().toString(36)}`;
    setClouds((prev) => [...prev, { id, name: `音乐连接 ${prev.length + 1}`, protocol: "auto", baseUrl: "", apiKey: "", model: "", cachedModels: [] }]);
  };

  const addGoogleAiStudioPreset = () => {
    const id = `lyria-${Date.now().toString(36)}`;
    setClouds((prev) => [...prev, { id, name: "Google AI Studio · Lyria 4", protocol: "lyria_gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta", apiKey: "", model: "lyria-4", cachedModels: ["lyria-4", "lyria-3.5"] }]);
  };

  const updateCloud = (id: string, patch: Partial<MusicCloudEndpointInput>) => {
    setClouds((prev) => prev.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  };

  const handleProbeCloud = async (ep: MusicCloudEndpointInput) => {
    if (!ep.baseUrl.trim()) {
      pushToast("error", "请先填写接口地址 Base URL");
      return;
    }
    setProbingId(ep.id);
    try {
      const { data } = await probeMusicEndpoint({
        endpointId: ep.id,
        baseUrl: ep.baseUrl,
        apiKeyOverride: ep.apiKey,
        isLocal: false,
      });
      if (data.models.length > 0) {
        updateCloud(ep.id, { cachedModels: data.models, model: ep.model || data.models[0] });
      }
      pushToast(data.reachable ? "success" : "info", data.summary);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setProbingId(null);
    }
  };

  const handleProbeLocal = async () => {
    setProbingId("__local__");
    try {
      const { data } = await probeMusicEndpoint({
        baseUrl: localCfg.serverUrl,
        apiKeyOverride: localCfg.apiKey,
        isLocal: true,
      });
      if (data.models.length > 0) {
        setLocalModels(data.models);
        setLocalCfg((prev) => ({ ...prev, model: prev.model || data.models[0] }));
      }
      pushToast(data.reachable ? "success" : "info", data.summary);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setProbingId(null);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data } = await saveMusicSettings({ cloudEndpoints: clouds, local: localCfg });
      setMasked(data);
      setClouds(data.cloudEndpoints.map((c) => ({ ...c, apiKey: "" })));
      setLocalCfg((prev) => ({ ...prev, apiKey: "" }));
      window.dispatchEvent(new CustomEvent("nw-music-settings-updated"));
      pushToast("success", "音乐生成引擎配置已加密保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-semibold text-xs">
          <Music className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>配乐 / BGM 音乐生成引擎（云端自由新增 + 本地开源独立区）</span>
        </div>
        <div className="flex items-center gap-1.5">
          <button type="button" onClick={addGoogleAiStudioPreset} className="ui-btn ui-btn--sm" title="一键预填 Google AI Studio Lyria 4 v1beta 接口">
            <Plus className="w-3 h-3" /> Google Lyria 4
          </button>
          <button type="button" onClick={addCloud} className="ui-btn ui-btn--sm">
            <Plus className="w-3 h-3" /> 新增云端连接
          </button>
          <button type="button" disabled={saving} onClick={() => void handleSave()} className="ui-btn ui-btn--primary ui-btn--sm">
            <Save className="w-3 h-3" /> {saving ? "保存中..." : "保存音乐配置"}
          </button>
        </div>
      </div>

      <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
        支持 Suno（中转）、MiniMax Music（官服/中转）、ACEMusic（官服/中转）、Google Lyria（官服/中转）等任意接口。只需填 URL + API Key 并测试拉取或手填模型 ID，发送时会自动按模型家族转译对应提示词语法。
      </p>

      {clouds.length === 0 ? (
        <div className="rounded border border-dashed border-[var(--studio-border)] p-3 text-[11px] text-[var(--studio-text-muted)] text-center">
          尚未添加云端音乐连接，点击右上角「+ 新增云端连接」即可接入任意官服或中转站。
        </div>
      ) : (
        <div className="space-y-2.5">
          {clouds.map((ep) => {
            const keySaved = masked?.cloudEndpoints.find((m) => m.id === ep.id)?.apiKeyConfigured;
            const probing = probingId === ep.id;
            return (
              <div key={ep.id} className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-2">
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    value={ep.name}
                    onChange={(e) => updateCloud(ep.id, { name: e.target.value })}
                    placeholder="连接名称（如 MiniMax官服 / Suno中转）"
                    className="ui-input text-xs py-1 w-44"
                  />
                  <select
                    value={ep.protocol}
                    onChange={(e) => updateCloud(ep.id, { protocol: e.target.value })}
                    className="ui-select text-xs py-1 flex-1 min-w-44"
                  >
                    {PROTOCOL_OPTIONS.map((o) => (
                      <option key={o.value} value={o.value}>{o.label}</option>
                    ))}
                  </select>
                  {keySaved && (
                    <span className="text-[11px] text-emerald-600 inline-flex items-center gap-0.5">
                      <CheckCircle2 className="w-3 h-3" /> Key 已存
                    </span>
                  )}
                  <button
                    type="button"
                    disabled={probing}
                    onClick={() => void handleProbeCloud(ep)}
                    className="ui-btn ui-btn--sm"
                  >
                    {probing ? <Loader2 className="w-3 h-3 animate-spin" /> : <PlugZap className="w-3 h-3" />}
                    <span>测试并拉取模型</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setClouds((prev) => prev.filter((x) => x.id !== ep.id))}
                    className="ui-btn ui-btn--ghost p-1"
                    title="移除此音乐连接"
                  >
                    <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                  </button>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  <input
                    value={ep.baseUrl}
                    onChange={(e) => updateCloud(ep.id, { baseUrl: e.target.value })}
                    placeholder="Base URL（官服或中转地址）"
                    className="ui-input font-mono text-xs py-1"
                  />
                  <input
                    type="password"
                    value={ep.apiKey}
                    onChange={(e) => updateCloud(ep.id, { apiKey: e.target.value })}
                    placeholder={keySaved ? "留空保持现有 API Key" : "API Key"}
                    className="ui-input font-mono text-xs py-1"
                  />
                  <div className="flex gap-1">
                    {ep.cachedModels.length > 0 && (
                      <select
                        value={ep.cachedModels.includes(ep.model) ? ep.model : ""}
                        onChange={(e) => { if (e.target.value) updateCloud(ep.id, { model: e.target.value }); }}
                        className="ui-select font-mono text-xs py-1 w-28 shrink-0"
                        title="从已拉取模型中选择"
                      >
                        <option value="">选拉取模型</option>
                        {ep.cachedModels.map((m) => (
                          <option key={m} value={m}>{m}</option>
                        ))}
                      </select>
                    )}
                    <input
                      value={ep.model}
                      onChange={(e) => updateCloud(ep.id, { model: e.target.value })}
                      placeholder="模型 ID（如 suno-v6 / music-2.6 / lyria-3-pro-preview）"
                      className="ui-input font-mono text-xs py-1 flex-1"
                    />
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* 本地部署音乐（独立区） */}
      <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="inline-flex items-center gap-1.5 text-xs font-semibold cursor-pointer">
            <input
              type="checkbox"
              checked={localCfg.enabled}
              onChange={(e) => setLocalCfg((prev) => ({ ...prev, enabled: e.target.checked }))}
            />
            <Cpu className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>启用本地部署音乐服务（零云端费用，对接本机开源模型）</span>
          </label>
          <button
            type="button"
            disabled={probingId === "__local__"}
            onClick={() => void handleProbeLocal()}
            className="ui-btn ui-btn--sm"
          >
            {probingId === "__local__" ? <Loader2 className="w-3 h-3 animate-spin" /> : <PlugZap className="w-3 h-3" />}
            <span>测试本地连接</span>
          </button>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-4 gap-2">
          <select
            value={localCfg.engine}
            onChange={(e) => {
              const found = LOCAL_ENGINES.find((x) => x.value === e.target.value);
              setLocalCfg((prev) => {
                const isPresetUrl = !prev.serverUrl || LOCAL_ENGINES.some((x) => x.url === prev.serverUrl.trim());
                return {
                  ...prev,
                  engine: e.target.value,
                  serverUrl: isPresetUrl && found ? found.url : prev.serverUrl || found?.url || "http://127.0.0.1:11234",
                };
              });
            }}
            className="ui-select text-xs py-1 sm:col-span-2"
          >
            {LOCAL_ENGINES.map((e) => (
              <option key={e.value} value={e.value}>{e.label}</option>
            ))}
          </select>
          <input
            value={localCfg.serverUrl}
            onChange={(e) => setLocalCfg((prev) => ({ ...prev, serverUrl: e.target.value }))}
            placeholder="http://127.0.0.1:11234"
            className="ui-input font-mono text-xs py-1"
          />
          <input
            type="password"
            value={localCfg.apiKey}
            onChange={(e) => setLocalCfg((prev) => ({ ...prev, apiKey: e.target.value }))}
            placeholder={masked?.local.apiKeyConfigured ? "留空保持 Token" : "可选 Token（本地可留空）"}
            className="ui-input font-mono text-xs py-1"
          />
          <div className="sm:col-span-4 flex items-center gap-2">
            {localModels.length > 0 && (
              <select
                value={localModels.includes(localCfg.model) ? localCfg.model : ""}
                onChange={(e) => { if (e.target.value) setLocalCfg((prev) => ({ ...prev, model: e.target.value })); }}
                className="ui-select font-mono text-xs py-1 w-56 shrink-0"
              >
                <option value="">选已加载本地模型</option>
                {localModels.map((m) => (
                  <option key={m} value={m}>{m}</option>
                ))}
              </select>
            )}
            <input
              value={localCfg.model}
              onChange={(e) => setLocalCfg((prev) => ({ ...prev, model: e.target.value }))}
              placeholder="本地模型 ID（如 ACE-Step-1.5-XL-Turbo-MLX-Serve-8bit，点测试连接可自动拉取）"
              className="ui-input font-mono text-xs py-1 flex-1"
            />
          </div>
        </div>
      </div>
    </div>
  );
};
