/**
 * SettingsModal.tsx —— 统一 OpenAI 兼容模型连接（Base URL / API Key / 拉取模型）与多槽位凭据仓。
 *
 * 安全不变量：对齐 AI-Canvas-tauri `secret_store.rs`，界面只展示 `*_key_configured` 绿标，密码框留空提交绝不覆盖原密钥。
 */

import React, { useEffect, useState } from "react";

import { AlertTriangle, CheckCircle2, ChevronDown, ChevronRight, KeyRound, RefreshCw, Save, X } from "lucide-react";

import { fetchProviderModels, saveStudioSettings } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

const LIGHT_MODEL_HINTS = ["flash", "mini", "lite", "nano", "haiku", "8b", "7b"];

interface ProviderPreset {
  id: string;
  label: string;
  baseUrl: string;
  reasoning: string;
  prose: string;
  fast: string;
}

const PROVIDER_PRESETS: ProviderPreset[] = [
  { id: "openai", label: "OpenAI", baseUrl: "https://api.openai.com/v1", reasoning: "gpt-4.1", prose: "gpt-4.1", fast: "gpt-4.1-mini" },
  { id: "deepseek", label: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", reasoning: "deepseek-reasoner", prose: "deepseek-chat", fast: "deepseek-chat" },
  { id: "qwen", label: "Qwen (DashScope)", baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1", reasoning: "qwen-max", prose: "qwen-max", fast: "qwen-plus" },
  { id: "gemini", label: "Google Gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai", reasoning: "gemini-2.5-pro", prose: "gemini-2.5-pro", fast: "gemini-2.5-flash" },
  { id: "openrouter", label: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", reasoning: "anthropic/claude-sonnet-4", prose: "anthropic/claude-sonnet-4", fast: "openai/gpt-4.1-mini" },
  { id: "ollama", label: "Ollama (Local)", baseUrl: "http://localhost:11434/v1", reasoning: "qwen2.5:32b", prose: "qwen2.5:32b", fast: "qwen2.5:7b" },
];

function detectSlotWarnings(slotReasoning: string, slotProse: string): string[] {
  const out: string[] = [];
  const check = (label: string, val: string) => {
    const primary = val.split(",")[0]?.trim().toLowerCase() ?? "";
    const modelPart = primary.includes(":") ? primary.slice(primary.indexOf(":") + 1) : primary;
    const tokens = modelPart.split(/[^a-z0-9]+/).filter(Boolean);
    if (tokens.some((tok) => LIGHT_MODEL_HINTS.includes(tok))) {
      out.push(`${label}当前为轻量模型「${primary}」，可能降低文笔活人感与长程逻辑稳定度；建议主笔与总编使用旗舰模型（如 gpt-4.1 / qwen-max / gemini-2.5-pro）。`);
    }
  };
  check("总编推理槽 (REASONING)", slotReasoning);
  check("小说主笔槽 (PROSE)", slotProse);
  return out;
}

export const SettingsModal: React.FC = () => {
  const open = useStudioStore((s) => s.settingsModalOpen);
  const setOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const settings = useStudioStore((s) => s.settings);
  const setSettingsState = useStudioStore((s) => s.setSettingsState);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [llmBaseUrl, setLlmBaseUrl] = useState("");
  const [llmApiKey, setLlmApiKey] = useState("");
  const [slotReasoning, setSlotReasoning] = useState("");
  const [slotProse, setSlotProse] = useState("");
  const [slotFast, setSlotFast] = useState("");
  const [slotDecision, setSlotDecision] = useState("");
  const [qwenBaseUrl, setQwenBaseUrl] = useState("");
  const [qwenApiKey, setQwenApiKey] = useState("");
  const [googleBaseUrl, setGoogleBaseUrl] = useState("");
  const [googleApiKey, setGoogleApiKey] = useState("");
  const [openaiBaseUrl, setOpenaiBaseUrl] = useState("");
  const [openaiApiKey, setOpenaiApiKey] = useState("");
  const [minimaxBaseUrl, setMinimaxBaseUrl] = useState("");
  const [minimaxApiKey, setMinimaxApiKey] = useState("");
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [discoveredModels, setDiscoveredModels] = useState<string[]>([]);
  const [fetchingModels, setFetchingModels] = useState(false);

  useEffect(() => {
    if (settings && open) {
      setLlmBaseUrl(settings.llmBaseUrl);
      setSlotReasoning(settings.slotReasoning);
      setSlotProse(settings.slotProse);
      setSlotFast(settings.slotFast);
      setSlotDecision(settings.slotDecision);
      setQwenBaseUrl(settings.qwenBaseUrl);
      setGoogleBaseUrl(settings.googleBaseUrl);
      setOpenaiBaseUrl(settings.openaiBaseUrl);
      setMinimaxBaseUrl(settings.minimaxBaseUrl);
      setLlmApiKey("");
      setQwenApiKey("");
      setGoogleApiKey("");
      setOpenaiApiKey("");
      setMinimaxApiKey("");
    }
  }, [settings, open]);

  if (!open) return null;

  const liveWarnings = detectSlotWarnings(slotReasoning, slotProse);
  const warningsToShow = liveWarnings.length > 0 ? liveWarnings : (settings?.qualityWarnings ?? []);

  const applyPreset = (preset: ProviderPreset) => {
    setLlmBaseUrl(preset.baseUrl);
    setSlotReasoning(preset.reasoning);
    setSlotProse(preset.prose);
    setSlotFast(preset.fast);
    pushToast("info", `已填充 ${preset.label} 推荐连接与公开模型，填入 API Key 即可使用`);
  };

  const handleFetchModels = async () => {
    if (!llmBaseUrl.trim()) {
      pushToast("error", "请先填写 Base URL");
      return;
    }
    setFetchingModels(true);
    try {
      const { data } = await fetchProviderModels(llmBaseUrl, llmApiKey);
      setDiscoveredModels(data);
      pushToast("success", data.length > 0 ? `成功拉取 ${data.length} 个可用模型，可在下方模型框直接下拉选择` : "连接成功，但网关未返回模型列表");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setFetchingModels(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const { data } = await saveStudioSettings({
        llmBaseUrl,
        llmApiKey,
        slotReasoning,
        slotProse,
        slotFast,
        slotDecision,
        qwenBaseUrl,
        qwenApiKey,
        googleBaseUrl,
        googleApiKey,
        openaiBaseUrl,
        openaiApiKey,
        minimaxBaseUrl,
        minimaxApiKey,
      });
      setSettingsState(data);
      setOpen(false);
      pushToast("success", "模型配置与本地凭据已安全保存（0600 权限隔离）");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="模型与 API 密钥配置">
      <form onSubmit={(e) => void handleSave(e)} className="ui-card w-full max-w-2xl max-h-[88vh] overflow-y-auto p-5 space-y-4">
        <div className="flex items-center justify-between border-b border-[var(--studio-border)] pb-3">
          <div className="flex items-center gap-2 font-bold text-sm">
            <KeyRound className="w-4 h-4 text-[var(--studio-accent)]" />
            <span>统一 OpenAI 兼容模型连接与本地凭据仓</span>
          </div>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn ui-btn--ghost p-1">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="text-xs text-[var(--studio-text-muted)]">
          工作区：<span className="font-mono">{settings?.workspaceRoot}</span>（与根目录 `.env` 自动互通）
        </div>

        <div className="space-y-1.5">
          <div className="text-[11px] font-semibold text-[var(--studio-text-secondary)]">一键填充主流兼容厂商预设</div>
          <div className="flex flex-wrap gap-1.5">
            {PROVIDER_PRESETS.map((p) => (
              <button key={p.id} type="button" onClick={() => applyPreset(p)} className="ui-btn text-[11px] py-1 px-2.5">
                {p.label}
              </button>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs pt-1">
          <div>
            <label className="block font-semibold mb-1">Base URL（OpenAI 兼容接口地址）</label>
            <input
              value={llmBaseUrl}
              onChange={(e) => setLlmBaseUrl(e.target.value)}
              placeholder="https://api.openai.com/v1"
              className="ui-input font-mono text-xs"
            />
          </div>
          <div>
            <label className="flex items-center justify-between font-semibold mb-1">
              <span>API Key</span>
              {settings?.llmKeyConfigured && (
                <span className="text-[var(--studio-success)] inline-flex items-center gap-1">
                  <CheckCircle2 className="w-3 h-3" /> 已配置
                </span>
              )}
            </label>
            <div className="flex gap-1.5">
              <input
                type="password"
                value={llmApiKey}
                onChange={(e) => setLlmApiKey(e.target.value)}
                placeholder={settings?.llmKeyConfigured ? "留空保持现有密钥不变" : "sk-..."}
                className="ui-input font-mono text-xs flex-1"
              />
              <button type="button" onClick={() => void handleFetchModels()} disabled={fetchingModels} className="ui-btn text-xs shrink-0">
                <RefreshCw className={`w-3.5 h-3.5 ${fetchingModels ? "animate-spin" : ""}`} />
                <span>拉取模型</span>
              </button>
            </div>
          </div>
        </div>

        <datalist id="nw-fetched-models">
          {discoveredModels.map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs pt-2 border-t border-[var(--studio-border)]">
          <div>
            <label className="block font-semibold mb-1">策划推理模型 (REASONING)</label>
            <input list="nw-fetched-models" value={slotReasoning} onChange={(e) => setSlotReasoning(e.target.value)} placeholder="gpt-4.1" className="ui-input font-mono text-xs" />
          </div>
          <div>
            <label className="block font-semibold mb-1">正文主笔模型 (PROSE)</label>
            <input list="nw-fetched-models" value={slotProse} onChange={(e) => setSlotProse(e.target.value)} placeholder="gpt-4.1" className="ui-input font-mono text-xs" />
          </div>
          <div>
            <label className="block font-semibold mb-1">高速审计模型 (FAST)</label>
            <input list="nw-fetched-models" value={slotFast} onChange={(e) => setSlotFast(e.target.value)} placeholder="gpt-4.1-mini" className="ui-input font-mono text-xs" />
          </div>
        </div>

        {warningsToShow.length > 0 && (
          <div className="rounded-md border border-[var(--studio-warn)] bg-[var(--studio-elevated)] p-2.5 text-[11.5px] text-[var(--studio-text-secondary)] space-y-1">
            {warningsToShow.map((msg, idx) => (
              <div key={idx} className="flex items-start gap-1.5 leading-relaxed">
                <AlertTriangle className="w-3.5 h-3.5 text-[var(--studio-warn)] shrink-0 mt-0.5" />
                <span>{msg}</span>
              </div>
            ))}
          </div>
        )}

        <div className="pt-2 border-t border-[var(--studio-border)] text-xs">
          <button type="button" onClick={() => setShowAdvanced((v) => !v)} className="flex items-center gap-1.5 font-semibold text-[var(--studio-text-secondary)] hover:text-[var(--studio-text)]">
            {showAdvanced ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
            <span>高级选项：多厂商混合路由 / 可选语音试听 / Decision 门控</span>
          </button>

          {showAdvanced && (
            <div className="mt-3 space-y-2.5">
              <div>
                <label className="block font-semibold mb-1">Decision 门控模型（可选，留空自动优雅降级）</label>
                <input value={slotDecision} onChange={(e) => setSlotDecision(e.target.value)} placeholder="留空即可，或填 google:model / qwen:model" className="ui-input font-mono text-xs" />
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold mb-1">OpenAI Base URL（分流覆盖）</label>
                  <input value={openaiBaseUrl} onChange={(e) => setOpenaiBaseUrl(e.target.value)} placeholder="https://api.openai.com/v1" className="ui-input font-mono text-xs" />
                </div>
                <div>
                  <label className="flex items-center justify-between font-semibold mb-1">
                    <span>OpenAI API Key</span>
                    {settings?.openaiKeyConfigured && <span className="text-[var(--studio-success)] inline-flex items-center gap-1"><CheckCircle2 className="w-3 h-3" /> 已配置</span>}
                  </label>
                  <input type="password" value={openaiApiKey} onChange={(e) => setOpenaiApiKey(e.target.value)} placeholder="留空保持不变" className="ui-input font-mono text-xs" />
                </div>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold mb-1">Qwen Base URL（分流覆盖）</label>
                  <input value={qwenBaseUrl} onChange={(e) => setQwenBaseUrl(e.target.value)} placeholder="https://dashscope.aliyuncs.com/compatible-mode/v1" className="ui-input font-mono text-xs" />
                </div>
                <div>
                  <label className="flex items-center justify-between font-semibold mb-1">
                    <span>Qwen API Key</span>
                    {settings?.qwenKeyConfigured && <span className="text-[var(--studio-success)] inline-flex items-center gap-1"><CheckCircle2 className="w-3 h-3" /> 已配置</span>}
                  </label>
                  <input type="password" value={qwenApiKey} onChange={(e) => setQwenApiKey(e.target.value)} placeholder="留空保持不变" className="ui-input font-mono text-xs" />
                </div>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold mb-1">Google Base URL（分流覆盖）</label>
                  <input value={googleBaseUrl} onChange={(e) => setGoogleBaseUrl(e.target.value)} placeholder="https://generativelanguage.googleapis.com/v1beta/openai" className="ui-input font-mono text-xs" />
                </div>
                <div>
                  <label className="flex items-center justify-between font-semibold mb-1">
                    <span>Google API Key</span>
                    {settings?.googleKeyConfigured && <span className="text-[var(--studio-success)] inline-flex items-center gap-1"><CheckCircle2 className="w-3 h-3" /> 已配置</span>}
                  </label>
                  <input type="password" value={googleApiKey} onChange={(e) => setGoogleApiKey(e.target.value)} placeholder="留空保持不变" className="ui-input font-mono text-xs" />
                </div>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div>
                  <label className="block font-semibold mb-1">MiniMax 语音试听 Base URL（可选）</label>
                  <input value={minimaxBaseUrl} onChange={(e) => setMinimaxBaseUrl(e.target.value)} className="ui-input font-mono text-xs" />
                </div>
                <div>
                  <label className="flex items-center justify-between font-semibold mb-1">
                    <span>MiniMax API Key（可选）</span>
                    {settings?.minimaxKeyConfigured && <span className="text-[var(--studio-success)] inline-flex items-center gap-1"><CheckCircle2 className="w-3 h-3" /> 已配置</span>}
                  </label>
                  <input type="password" value={minimaxApiKey} onChange={(e) => setMinimaxApiKey(e.target.value)} placeholder="用于角色实时发声试听" className="ui-input font-mono text-xs" />
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="flex justify-end gap-2 pt-2">
          <button type="button" onClick={() => setOpen(false)} className="ui-btn">
            <span>取消</span>
          </button>
          <button type="submit" className="ui-btn ui-btn--primary">
            <Save className="w-3.5 h-3.5" />
            <span>保存配置</span>
          </button>
        </div>
      </form>
    </div>
  );
};
