/**
 * modelRegistry.ts —— 可复用 API 接入源、模型配置库与职能绑定类型定义。
 */

import type { ApiProtocol, ModelRoleId, ThinkingMode } from "./audiobook";

export const REUSE_PROSE_ID = "__reuse_prose__";

export type ThinkingOverride = "inherit" | ThinkingMode;

export interface ProtocolPreset {
  id: ApiProtocol;
  label: string;
  shortLabel: string;
  defaultBase: string;
  placeholder: string;
}

export const PROTOCOL_PRESETS: ProtocolPreset[] = [
  {
    id: "openai_chat",
    label: "OpenAI 兼容 (Chat)",
    shortLabel: "OpenAI Chat",
    defaultBase: "https://api.openai.com/v1",
    placeholder: "https://your-relay.com/v1",
  },
  {
    id: "openai_responses",
    label: "OpenAI Responses",
    shortLabel: "Responses",
    defaultBase: "https://api.openai.com/v1",
    placeholder: "https://your-relay.com/v1",
  },
  {
    id: "gemini",
    label: "Gemini 原生接口",
    shortLabel: "Gemini",
    defaultBase: "https://generativelanguage.googleapis.com/v1beta",
    placeholder: "https://generativelanguage.googleapis.com/v1beta",
  },
  {
    id: "anthropic",
    label: "Anthropic 接口",
    shortLabel: "Anthropic",
    defaultBase: "https://api.anthropic.com/v1",
    placeholder: "https://api.anthropic.com/v1",
  },
];

export const THINKING_LABELS: Record<ThinkingMode, string> = {
  off: "关闭思考",
  auto: "模型默认",
  on: "开启思考",
  minimal: "极低 · minimal",
  low: "低 · low",
  medium: "中 · medium",
  high: "高 · high",
  xhigh: "超高 · xhigh",
  max: "最高 · max",
};

export function protocolShortLabel(protocol: ApiProtocol): string {
  return PROTOCOL_PRESETS.find((p) => p.id === protocol)?.shortLabel ?? protocol;
}

export interface ApiProviderInput {
  id: string;
  name: string;
  protocol: ApiProtocol;
  baseUrl: string;
  apiKey: string;
  fetchedModels: string[];
}

export interface MaskedApiProviderView {
  id: string;
  name: string;
  protocol: ApiProtocol;
  baseUrl: string;
  keyConfigured: boolean;
  keyMasked: string;
  fetchedModels: string[];
}

export interface ModelProfile {
  id: string;
  providerId: string;
  modelId: string;
  alias: string;
  thinking: ThinkingMode;
  maxTokens?: number | null;
  temperature?: number | null;
  timeoutSec?: number | null;
}

export interface RoleBinding {
  primaryModelId: string;
  fallbackModelId: string;
  thinkingOverride?: ThinkingOverride;
}

export interface EffectiveRoleStatus {
  effectiveModel: string;
  effectiveSource: string;
  effectiveBaseUrl: string;
  ready: boolean;
}

export interface ConnectionTestResult {
  ok: boolean;
  reachable?: boolean;
  modelsListed?: boolean;
  liveCallVerified?: boolean;
  statusCode: number;
  elapsedMs: number;
  modelCount: number;
  message: string;
}

export interface ModelRegistryInput {
  providers: ApiProviderInput[];
  models: ModelProfile[];
  bindings: Record<string, RoleBinding>;
}

export interface MaskedModelRegistryView {
  providers: MaskedApiProviderView[];
  models: ModelProfile[];
  bindings: Record<ModelRoleId | string, RoleBinding>;
  effectiveRoles: Record<ModelRoleId | string, EffectiveRoleStatus>;
  envFilePath: string;
  envFileExists: boolean;
}

export function formatModelDisplayName(m: ModelProfile, providerName?: string): string {
  const base = m.alias.trim() ? `${m.alias.trim()} (${m.modelId})` : m.modelId;
  return providerName ? `${base} · ${providerName}` : base;
}
