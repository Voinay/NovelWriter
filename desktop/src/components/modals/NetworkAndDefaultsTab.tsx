/**
 * NetworkAndDefaultsTab.tsx —— 全局网络代理（接管全软件出站请求）与默认主连接/一键拉取模型配置页。
 */

import React from "react";

import { CheckCircle2, ExternalLink, FolderOpen, Globe, RefreshCw, Save } from "lucide-react";

import type { MaskedSettingsView } from "../../types";

interface ProviderPreset {
  id: string;
  label: string;
  baseUrl: string;
  reasoning: string;
  prose: string;
  fast: string;
}

const PROVIDER_PRESETS: ProviderPreset[] = [
  { id: "openai", label: "OpenAI", baseUrl: "https://api.openai.com/v1", reasoning: "gpt-6.1-terra", prose: "gpt-6.2-sol", fast: "gpt-4.1-mini" },
  { id: "gemini", label: "Google Gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai", reasoning: "gemini-4-hydrogen", prose: "gemini-4-neon", fast: "gemini-3.5-flash-lite" },
  { id: "qwen", label: "Qwen (DashScope)", baseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1", reasoning: "qwen4-max", prose: "qwen4-max", fast: "qwen3.8-flash" },
  { id: "deepseek", label: "DeepSeek", baseUrl: "https://api.deepseek.com/v1", reasoning: "deepseek-reasoner", prose: "deepseek-chat", fast: "deepseek-chat" },
  { id: "openrouter", label: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", reasoning: "anthropic/claude-sonnet-4", prose: "anthropic/claude-sonnet-4", fast: "openai/gpt-4.1-mini" },
  { id: "ollama", label: "Ollama (Local)", baseUrl: "http://localhost:11434/v1", reasoning: "qwen2.5:32b", prose: "qwen2.5:32b", fast: "qwen2.5:7b" },
];

interface NetworkAndDefaultsTabProps {
  settings: MaskedSettingsView | null;
  globalProxy: string;
  bypassDomesticProxy: boolean;
  llmBaseUrl: string;
  llmApiKey: string;
  projectsDir: string;
  savingProjectsDir: boolean;
  aiCanvasAppPath: string;
  savingAiCanvasPath: boolean;
  fetchingModels: boolean;
  saving: boolean;
  onGlobalProxyChange: (v: string) => void;
  onBypassDomesticChange: (v: boolean) => void;
  onLlmBaseUrlChange: (v: string) => void;
  onLlmApiKeyChange: (v: string) => void;
  onProjectsDirChange: (v: string) => void;
  onSaveProjectsDir: () => void;
  onAiCanvasAppPathChange: (v: string) => void;
  onSaveAiCanvasAppPath: () => void;
  onApplyPreset: (preset: ProviderPreset) => void;
  onFetchModels: () => void;
  onSaveAll: () => void;
}

export const NetworkAndDefaultsTab: React.FC<NetworkAndDefaultsTabProps> = ({
  settings,
  globalProxy,
  bypassDomesticProxy,
  llmBaseUrl,
  llmApiKey,
  projectsDir,
  savingProjectsDir,
  aiCanvasAppPath,
  savingAiCanvasPath,
  fetchingModels,
  saving,
  onGlobalProxyChange,
  onBypassDomesticChange,
  onLlmBaseUrlChange,
  onLlmApiKeyChange,
  onProjectsDirChange,
  onSaveProjectsDir,
  onAiCanvasAppPathChange,
  onSaveAiCanvasAppPath,
  onApplyPreset,
  onFetchModels,
  onSaveAll,
}) => (
  <div className="space-y-4 text-xs">
    {/* 1. 全局网络代理 */}
    <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-elevated)] p-3.5 space-y-2.5">
      <div className="flex items-center gap-1.5 font-bold text-xs">
        <Globe className="w-4 h-4 text-[var(--studio-accent)]" />
        <span>全局网络代理（统一接管所有文本模型、拉取模型、Fish Audio 与盲听质检）</span>
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-12 gap-2.5 items-center">
        <div className="sm:col-span-7">
          <input
            value={globalProxy}
            onChange={(e) => onGlobalProxyChange(e.target.value)}
            placeholder="留空直连，或填如 http://127.0.0.1:7897 / socks5://127.0.0.1:7897"
            className="ui-input font-mono text-xs py-1.5"
          />
        </div>
        <label className="sm:col-span-5 inline-flex items-center gap-1.5 cursor-pointer text-[11.5px]">
          <input
            type="checkbox"
            checked={bypassDomesticProxy}
            onChange={(e) => onBypassDomesticChange(e.target.checked)}
          />
          <span>国内直连绕过（豆包 / 阿里百炼 / DeepSeek）</span>
        </label>
      </div>
    </div>

    {/* 2. 默认统一主网关 */}
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3.5 space-y-3">
      <div>
        <div className="font-bold mb-1.5">默认统一主连接（各职能未填独立地址时自动继承）</div>
        <div className="flex flex-wrap gap-1.5">
          {PROVIDER_PRESETS.map((p) => (
            <button key={p.id} type="button" onClick={() => onApplyPreset(p)} className="ui-btn text-[11px] py-1 px-2.5">
              {p.label}
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <div>
          <label className="block font-semibold mb-1">默认 Base URL</label>
          <input
            value={llmBaseUrl}
            onChange={(e) => onLlmBaseUrlChange(e.target.value)}
            placeholder="https://api.openai.com/v1"
            className="ui-input font-mono text-xs"
          />
        </div>
        <div>
          <label className="flex items-center justify-between font-semibold mb-1">
            <span>默认 API Key</span>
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
              onChange={(e) => onLlmApiKeyChange(e.target.value)}
              placeholder={settings?.llmKeyConfigured ? "留空保持现有密钥不变" : "sk-..."}
              className="ui-input font-mono text-xs flex-1"
            />
            <button type="button" onClick={onFetchModels} disabled={fetchingModels} className="ui-btn text-xs">
              <RefreshCw className={`w-3.5 h-3.5 ${fetchingModels ? "animate-spin" : ""}`} />
              <span>拉取模型</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    {/* 3. 项目保存位置与工作区状态 */}
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3.5 space-y-2 text-[11.5px] text-[var(--studio-text-secondary)]">
      <div className="flex items-center gap-1.5 font-semibold text-[var(--studio-text)]">
        <FolderOpen className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
        <span>小说项目保存位置（支持自定义目录或 ~/路径，留空恢复默认）</span>
      </div>
      <div className="flex gap-1.5">
        <input
          value={projectsDir}
          onChange={(e) => onProjectsDirChange(e.target.value)}
          placeholder={settings ? `${settings.workspaceRoot}/projects` : "/Users/.../MyNovels"}
          className="ui-input font-mono text-[11px] py-1 flex-1"
        />
        <button
          type="button"
          disabled={savingProjectsDir}
          onClick={onSaveProjectsDir}
          className="ui-btn text-xs shrink-0"
        >
          <Save className="w-3.5 h-3.5" />
          <span>{savingProjectsDir ? "切换中..." : "保存位置"}</span>
        </button>
      </div>
      <div className="font-mono text-[10.5px] truncate">
        当前生效：{settings?.projectsDir || `${settings?.workspaceRoot}/projects`}
      </div>
      <div className="pt-2 border-t border-[var(--studio-border)] space-y-1.5">
        <div className="flex items-center gap-1.5 font-semibold text-[var(--studio-text)]">
          <ExternalLink className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>AI Canvas 应用路径（可选自定义，留空自动检测默认安装位置）</span>
        </div>
        <div className="flex gap-1.5">
          <input
            value={aiCanvasAppPath}
            onChange={(e) => onAiCanvasAppPathChange(e.target.value)}
            placeholder="/Applications/AI Canvas.app 或自定义打包的 .app / .exe 路径"
            className="ui-input font-mono text-[11px] py-1 flex-1"
          />
          <button
            type="button"
            disabled={savingAiCanvasPath}
            onClick={onSaveAiCanvasAppPath}
            className="ui-btn text-xs shrink-0"
          >
            <Save className="w-3.5 h-3.5" />
            <span>{savingAiCanvasPath ? "保存中..." : "保存路径"}</span>
          </button>
        </div>
        <div className="font-mono text-[10.5px] truncate">
          当前生效：{settings?.aiCanvasAppPath || "自动检测（/Applications/AI Canvas.app）"}
        </div>
      </div>
      <div className="flex flex-wrap gap-3 pt-0.5 text-[11px]">
        <span>OpenAI: {settings?.openaiKeyConfigured ? "✅ 已识别" : "未配置"}</span>
        <span>Qwen: {settings?.qwenKeyConfigured ? "✅ 已识别" : "未配置"}</span>
        <span>Google: {settings?.googleKeyConfigured ? "✅ 已识别" : "未配置"}</span>
        <span>MiniMax: {settings?.minimaxKeyConfigured ? "✅ 已识别" : "未配置"}</span>
      </div>
    </div>

    <div className="flex justify-end">
      <button type="button" disabled={saving} onClick={onSaveAll} className="ui-btn ui-btn--primary text-xs">
        <Save className="w-3.5 h-3.5" />
        <span>{saving ? "保存中..." : "保存全局代理与默认网关"}</span>
      </button>
    </div>
  </div>
);
