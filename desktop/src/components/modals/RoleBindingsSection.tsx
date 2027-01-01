/**
 * RoleBindingsSection.tsx —— 职能分配：主笔、审核(Decision)、总编推理、场记、资产复查全部从「已有模型」下拉选择，并保留独立「是否思考」与「备用模型」。
 */

import { ThinkingPicker } from "./ThinkingPicker";
import React from "react";

import { AlertTriangle, CheckCircle2, GitBranch } from "lucide-react";

import type { ModelRoleId } from "../../types/audiobook";
import {
  formatModelDisplayName,
  REUSE_PROSE_ID,
  type ApiProviderInput,
  type EffectiveRoleStatus,
  type ModelProfile,
  type RoleBinding,
  type ThinkingOverride,
} from "../../types/modelRegistry";

interface RoleSpec {
  id: ModelRoleId;
  title: string;
  badge: string;
  hint: string;
  canReuseProse?: boolean;
}

const ALL_ROLES: RoleSpec[] = [
  {
    id: "prose",
    title: "① 主笔正文（Prose）",
    badge: "核心必填",
    hint: "负责正文执笔；其余未单独指定的职能可一键复用此模型。",
  },
  {
    id: "decision",
    title: "② 审核 / 盲审决策（Decision）",
    badge: "核心建议独立",
    hint: "负责盲读门控与红队质检（如 gemini-decision-1），建议与主笔分开。",
  },
  {
    id: "reasoning",
    title: "③ 总编推理 / 剧本与分镜编译",
    badge: "Reasoning",
    hint: "负责大纲、短片创意、匿名推荐和剧本分镜。更高强度可能增加耗时和用量。",
    canReuseProse: true,
  },
  {
    id: "fast",
    title: "④ 场记 / 有声标音（Fast）",
    badge: "Fast",
    hint: "负责单章场记、连续性审计与有声切分，可选高速轻量模型。",
    canReuseProse: true,
  },
  {
    id: "asset_review",
    title: "⑤ 资产与连续性复查",
    badge: "Asset Review",
    hint: "复查人物/场景/道具三视图一致性；默认可复用主笔或高速模型。",
    canReuseProse: true,
  },
];

interface RoleBindingsSectionProps {
  providers: ApiProviderInput[];
  models: ModelProfile[];
  bindings: Record<string, RoleBinding>;
  effectiveRoles: Record<string, EffectiveRoleStatus>;
  onUpdateBinding: (roleId: ModelRoleId, patch: Partial<RoleBinding>) => void;
}

export const RoleBindingsSection: React.FC<RoleBindingsSectionProps> = ({
  providers,
  models,
  bindings,
  effectiveRoles,
  onUpdateBinding,
}) => {
  const provNameById = Object.fromEntries(providers.map((p) => [p.id, p.name || p.id]));
  const proseReady = Boolean(effectiveRoles.prose?.ready || bindings.prose?.primaryModelId);
  const decisionReady = Boolean(effectiveRoles.decision?.ready || bindings.decision?.primaryModelId);
  const minTwoReady = proseReady && decisionReady;

  return (
    <section className="space-y-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <GitBranch className="w-4 h-4 text-[var(--studio-accent)]" />
          <span className="font-bold text-xs">职能分配（从上方「已有模型」选择，最低需主笔 + Decision）</span>
        </div>
        <span
          className={`ui-badge text-[11px] inline-flex items-center gap-1 ${
            minTwoReady ? "ui-badge--success" : "ui-badge--warn"
          }`}
        >
          {minTwoReady ? (
            <>
              <CheckCircle2 className="w-3 h-3" /> 核心双模型已就绪（主笔 + Decision）
            </>
          ) : (
            <>
              <AlertTriangle className="w-3 h-3" /> 请至少配置 2 个模型：1 个主笔 + 1 个 Decision
            </>
          )}
        </span>
      </div>

      <div className="space-y-2">
        {ALL_ROLES.map((role) => {
          const b = bindings[role.id] ?? {
            primaryModelId: role.canReuseProse ? REUSE_PROSE_ID : "",
            fallbackModelId: "",
            thinkingOverride: "inherit",
          };
          const eff = effectiveRoles[role.id];
          const selected = (b.primaryModelId === REUSE_PROSE_ID || (!b.primaryModelId && role.canReuseProse)) ? bindings.prose?.primaryModelId : b.primaryModelId;
          const primary = models.find(m => m.id === selected);
          const backup = models.find(m => m.id === b.fallbackModelId);
          const protocolFor = (m?: ModelProfile) => providers.find(p => p.id === m?.providerId)?.protocol;
          const activeModel = primary?.modelId ?? eff?.effectiveModel ?? "";
          const thinkingValue: ThinkingOverride = b.thinkingOverride || "inherit";

          return (
            <div
              key={role.id}
              className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2 text-xs"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="font-bold">{role.title}</span>
                  <span className="ui-badge text-[10px]">{role.badge}</span>
                  {eff?.ready ? (
                    <span className="ui-badge ui-badge--success text-[10px] inline-flex items-center gap-1">
                      <CheckCircle2 className="w-3 h-3" /> {eff.effectiveSource} · {eff.effectiveModel}
                    </span>
                  ) : (
                    <span className="ui-badge ui-badge--warn text-[10px]">待绑定</span>
                  )}
                </div>
              </div>

              <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">{role.hint}</p>
              {role.id === "reasoning" && /deepseek.*flash/i.test(activeModel) && (
                <p className="m-0 text-xs text-[var(--studio-text-muted)]">
                  DeepSeek Flash 在复杂分镜测试中出现过结构缺失和动作衔接问题。建议先试编一集，核对分镜与提示词后再批量制作。
                </p>
              )}

              <div className="grid grid-cols-1 md:grid-cols-3 gap-2">
                <label className="space-y-1">
                  <span className="text-[11px] text-[var(--studio-text-muted)]">主用模型</span>
                  <select
                    value={b.primaryModelId}
                    onChange={(e) => onUpdateBinding(role.id, { primaryModelId: e.target.value })}
                    className="ui-select py-1 text-xs"
                  >
                    {role.canReuseProse ? (
                      <>
                        <option value={REUSE_PROSE_ID}>✨ 复用①主笔模型</option>
                        <option value="">（未覆盖：按 .env 或复用主笔）</option>
                      </>
                    ) : (
                      <option value="">（未指定：继承 .env）</option>
                    )}
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {formatModelDisplayName(m, provNameById[m.providerId])}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="space-y-1">
                  <span className="text-[11px] text-[var(--studio-text-muted)]">思考强度</span>
                  <ThinkingPicker<ThinkingOverride> role value={thinkingValue} inherit={primary?.thinking}
                    protocol={protocolFor(primary)} model={activeModel}
                    fallback={backup && { model: backup.modelId, protocol: protocolFor(backup) }}
                    update={thinkingOverride => onUpdateBinding(role.id, { thinkingOverride })}/>
                </label>

                <label className="space-y-1">
                  <span className="text-[11px] text-[var(--studio-text-muted)]">备用模型（超时/限流自动切换）</span>
                  <select
                    value={b.fallbackModelId}
                    onChange={(e) => onUpdateBinding(role.id, { fallbackModelId: e.target.value })}
                    className="ui-select py-1 text-xs"
                  >
                    <option value="">无备用</option>
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {formatModelDisplayName(m, provNameById[m.providerId])}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
};
