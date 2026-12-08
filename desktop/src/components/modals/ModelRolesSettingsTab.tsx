/**
 * ModelRolesSettingsTab.tsx —— 按职能配置五大写作与审计模型（支持 4 种原生接口协议与思考模式开关）。
 */

import React, { useState } from "react";

import { CheckCircle2, ChevronDown, ChevronRight, Save } from "lucide-react";

import type {
  ApiProtocol,
  MaskedRoleSlotView,
  ModelRoleId,
  RoleSlotInput,
  ThinkingMode,
} from "../../types/audiobook";

interface RoleMeta {
  id: ModelRoleId;
  title: string;
  badge: string;
  recommendation: string;
  defaultPlaceholder: string;
  optional?: boolean;
}

const ROLE_CARDS: RoleMeta[] = [
  {
    id: "prose",
    title: "① 正文主笔模型",
    badge: "Prose",
    recommendation: "推荐：gemini-4-neon / qwen4-max / gpt-6.2-sol（建议关闭思考，文风鲜活不掉书袋）",
    defaultPlaceholder: "留空继承默认主笔，如 gemini-4-neon 或 qwen4-max",
  },
  {
    id: "reasoning",
    title: "② 总编推理模型",
    badge: "Reasoning",
    recommendation: "推荐：gemini-4-hydrogen / qwen4-max / gpt-6.1-terra / claude-sonnet-4（设定总纲、大纲推演与红队排雷）",
    defaultPlaceholder: "留空继承默认推理，如 gemini-4-hydrogen",
  },
  {
    id: "fast",
    title: "③ 高速审计模型",
    badge: "Fast / Flash",
    recommendation: "推荐：qwen3.8-flash / deepseek-v4.1-flash / gemini-3.5-flash（默认关闭思考，连续性审查与有声剧本编译）",
    defaultPlaceholder: "留空继承默认高速槽，如 qwen3.8-flash",
  },
  {
    id: "asset_review",
    title: "④ 资产与场记复查模型",
    badge: "Asset Review",
    recommendation: "推荐：qwen3.8-flash / gemini-3.5-flash（核查人物/道具/分镜一致性；留空自动复用高速审计槽）",
    defaultPlaceholder: "留空自动复用③高速审计模型",
    optional: true,
  },
  {
    id: "decision",
    title: "⑤ 概率门控模型（可选）",
    badge: "Decision",
    recommendation: "推荐：google:gemini-decision-1 / qwen:decision-model / openai 兼容判定（留空自动优雅降级）",
    defaultPlaceholder: "可选；留空不报错，自动降级为机检+高速审计",
    optional: true,
  },
];

const PROTOCOL_OPTIONS: Array<{ value: ApiProtocol; label: string }> = [
  { value: "openai_chat", label: "OpenAI Chat (/chat/completions)" },
  { value: "openai_responses", label: "OpenAI Responses (/responses)" },
  { value: "anthropic", label: "Anthropic (/messages)" },
  { value: "gemini", label: "Gemini 原生 (:generateContent)" },
];

const THINKING_OPTIONS: Array<{ value: ThinkingMode; label: string }> = [
  { value: "off", label: "关闭思考（默认）" },
  { value: "auto", label: "模型默认" },
  { value: "on", label: "开启思考" },
];

interface ModelRolesSettingsTabProps {
  rolesDraft: Record<string, RoleSlotInput>;
  maskedRoles: Record<string, MaskedRoleSlotView>;
  discoveredModels: string[];
  saving: boolean;
  onUpdateRole: (roleId: ModelRoleId, patch: Partial<RoleSlotInput>) => void;
  onSaveRoles: () => void;
}

export const ModelRolesSettingsTab: React.FC<ModelRolesSettingsTabProps> = ({
  rolesDraft,
  maskedRoles,
  discoveredModels,
  saving,
  onUpdateRole,
  onSaveRoles,
}) => {
  const [expandedRole, setExpandedRole] = useState<string | null>(null);

  return (
    <div className="space-y-3 text-xs">
      <div className="rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] p-3 text-[11.5px] text-[var(--studio-text-secondary)] leading-relaxed">
        每个职能都可独立选择 <strong>OpenAI Chat / OpenAI Responses / Anthropic / Gemini</strong> 四种原生协议、任意自定义模型名与思考开关。
        如果某一职能留空独立地址与密钥，将自动继承「全局代理与默认网关」页的主连接或工作区 `.env` 配置。
      </div>

      <datalist id="nw-role-fetched-models">
        {discoveredModels.map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>

      {ROLE_CARDS.map((card) => {
        const draft = rolesDraft[card.id] ?? {
          protocol: "openai_chat" as ApiProtocol,
          baseUrl: "",
          apiKey: "",
          model: "",
          thinking: card.id === "reasoning" ? ("auto" as ThinkingMode) : ("off" as ThinkingMode),
        };
        const masked = maskedRoles[card.id];
        const isOpen = expandedRole === card.id;
        const effModel = masked?.effectiveModel || "";
        const effSource = masked?.effectiveSource || "";
        const effReady = Boolean(masked?.effectiveKeyConfigured && effModel);

        return (
          <div
            key={card.id}
            className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-bold text-xs">{card.title}</span>
                <span className="ui-badge text-[10.5px]">{card.badge}</span>
                {effReady ? (
                  <span className="ui-badge ui-badge--success text-[10.5px] inline-flex items-center gap-1">
                    <CheckCircle2 className="w-3 h-3" /> 生效中 · {effSource}
                  </span>
                ) : !card.optional ? (
                  <span className="ui-badge ui-badge--warn text-[10.5px]">待配置密钥</span>
                ) : (
                  <span className="ui-badge text-[10.5px]">可选 · 未启用</span>
                )}
                {masked?.keyConfigured && (
                  <span className="text-[11px] text-[var(--studio-success)] inline-flex items-center gap-0.5">
                    独立密钥已配
                  </span>
                )}
              </div>

              <div className="flex items-center gap-1">
                {draft.model.trim() !== "" && (
                  <button
                    type="button"
                    onClick={() => onUpdateRole(card.id, { model: "", baseUrl: "" })}
                    className="ui-btn ui-btn--ghost text-[11px] py-0.5 px-2"
                    title="清空界面覆盖，恢复实时继承 .env"
                  >
                    恢复继承 .env
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setExpandedRole(isOpen ? null : card.id)}
                  className="ui-btn ui-btn--ghost text-[11px] py-0.5 px-2"
                >
                  {isOpen ? <ChevronDown className="w-3 h-3" /> : <ChevronRight className="w-3 h-3" />}
                  <span>独立地址 / Key</span>
                </button>
              </div>
            </div>

            {effReady && (
              <div className="rounded bg-[var(--studio-elevated)] border border-[var(--studio-border)] px-2.5 py-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                <div className="font-mono text-[var(--studio-text)] break-all">
                  <span className="font-sans text-[var(--studio-text-muted)] mr-1.5">当前实际运行链:</span>
                  {effModel}
                </div>
                {masked?.effectiveBaseUrl && (
                  <span className="font-mono text-[10.5px] text-[var(--studio-text-muted)] truncate max-w-[240px]">
                    {masked.effectiveBaseUrl}
                  </span>
                )}
              </div>
            )}

            <p className="m-0 text-[11px] text-[var(--studio-text-muted)] leading-relaxed">
              {card.recommendation}
            </p>

            <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
              <div className="sm:col-span-4">
                <label className="block text-[11px] font-medium mb-1">接口协议</label>
                <select
                  value={draft.protocol}
                  onChange={(e) => onUpdateRole(card.id, { protocol: e.target.value as ApiProtocol })}
                  className="ui-select text-xs py-1"
                >
                  {PROTOCOL_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="sm:col-span-5">
                <label className="block text-[11px] font-medium mb-1">
                  界面覆盖模型（留空自动沿用 {effSource || ".env"}）
                </label>
                <input
                  list="nw-role-fetched-models"
                  value={draft.model}
                  onChange={(e) => onUpdateRole(card.id, { model: e.target.value })}
                  placeholder={effModel ? `当前继承：${effModel}` : card.defaultPlaceholder}
                  className="ui-input font-mono text-xs py-1"
                />
              </div>

              <div className="sm:col-span-3">
                <label className="block text-[11px] font-medium mb-1">思考模式</label>
                <select
                  value={draft.thinking}
                  onChange={(e) => onUpdateRole(card.id, { thinking: e.target.value as ThinkingMode })}
                  className="ui-select text-xs py-1"
                >
                  {THINKING_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {isOpen && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 pt-2 border-t border-[var(--studio-border)]">
                <div>
                  <label className="block text-[11px] font-medium mb-1">独立 Base URL（留空继承主网关）</label>
                  <input
                    value={draft.baseUrl}
                    onChange={(e) => onUpdateRole(card.id, { baseUrl: e.target.value })}
                    placeholder={
                      draft.protocol === "anthropic"
                        ? "https://api.anthropic.com/v1"
                        : draft.protocol === "gemini"
                          ? "https://generativelanguage.googleapis.com/v1beta"
                          : "https://api.openai.com/v1"
                    }
                    className="ui-input font-mono text-xs py-1"
                  />
                </div>
                <div>
                  <label className="block text-[11px] font-medium mb-1">独立 API Key（留空保持不变/继承）</label>
                  <input
                    type="password"
                    value={draft.apiKey}
                    onChange={(e) => onUpdateRole(card.id, { apiKey: e.target.value })}
                    placeholder={masked?.keyConfigured ? "留空保持现有独立密钥" : "可选独立 Key"}
                    className="ui-input font-mono text-xs py-1"
                  />
                </div>
              </div>
            )}
          </div>
        );
      })}

      <div className="flex justify-end pt-1">
        <button type="button" disabled={saving} onClick={onSaveRoles} className="ui-btn ui-btn--primary text-xs">
          <Save className="w-3.5 h-3.5" />
          <span>{saving ? "保存中..." : "保存各职能模型配置"}</span>
        </button>
      </div>
    </div>
  );
};
