/**
 * SavedModelsList.tsx —— 步骤 10「已有模型」一条一个列表（展示名称/归属/Max Tokens/Temp/默认思考，支持行内测试/编辑/删除）。
 */

import React, { useState } from "react";

import { CheckCircle2, Edit3, Plus, Trash2, Wifi, XCircle } from "lucide-react";

import { testConnection } from "../../services/modelRegistryService";

import { SavedModelEditCard, type ModelProviderPatch } from "./SavedModelEditCard";

import {
  protocolShortLabel,
  THINKING_LABELS,
  type ApiProviderInput,
  type ConnectionTestResult,
  type MaskedApiProviderView,
  type ModelProfile,
} from "../../types/modelRegistry";

interface SavedModelsListProps {
  providers: ApiProviderInput[];
  maskedById: Record<string, MaskedApiProviderView>;
  models: ModelProfile[];
  saving: boolean;
  onUpdateModel: (model: ModelProfile, providerPatch?: ModelProviderPatch) => Promise<void>;
  onDeleteModel: (modelId: string) => Promise<void>;
  onAddMoreFromProvider: (providerId: string) => void;
}

export const SavedModelsList: React.FC<SavedModelsListProps> = ({
  providers,
  maskedById,
  models,
  saving,
  onUpdateModel,
  onDeleteModel,
  onAddMoreFromProvider,
}) => {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testById, setTestById] = useState<Record<string, ConnectionTestResult>>({});

  const provById = Object.fromEntries(providers.map((p) => [p.id, p]));

  const handleSaveEdit = async (nextModel: ModelProfile, patch?: ModelProviderPatch) => {
    await onUpdateModel(nextModel, patch);
    setEditingId(null);
  };

  const handleTest = async (m: ModelProfile) => {
    const prov = provById[m.providerId];
    if (!prov) return;
    setTestingId(m.id);
    try {
      const { data } = await testConnection({
        protocol: prov.protocol,
        baseUrl: prov.baseUrl,
        apiKeyOverride: prov.apiKey,
        providerId: prov.id,
      });
      setTestById((prev) => ({ ...prev, [m.id]: data }));
    } catch (err) {
      setTestById((prev) => ({
        ...prev,
        [m.id]: {
          ok: false,
          statusCode: 0,
          elapsedMs: 0,
          modelCount: 0,
          message: err instanceof Error ? err.message : String(err),
        },
      }));
    } finally {
      setTestingId(null);
    }
  };

  if (models.length === 0) {
    return (
      <div className="rounded-lg border border-dashed border-[var(--studio-border)] p-4 text-center text-xs text-[var(--studio-text-muted)]">
        暂无已保存模型。请点击上方「+ 添加模型」按向导接入，或点击顶部「从 .env 导入」。
      </div>
    );
  }

  return (
    <div className="space-y-1.5 text-xs">
      {models.map((m) => {
        const prov = provById[m.providerId];
        const masked = maskedById[m.providerId];
        const keyReady = Boolean(masked?.keyConfigured || prov?.apiKey.trim());
        const isEditing = editingId === m.id;
        const testRes = testById[m.id];

        if (isEditing) {
          return (
            <SavedModelEditCard
              key={m.id}
              model={m}
              provider={prov}
              masked={masked}
              saving={saving}
              onSave={handleSaveEdit}
              onCancel={() => setEditingId(null)}
            />
          );
        }

        return (
          <div
            key={m.id}
            className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] px-3 py-2 flex flex-wrap items-center justify-between gap-2"
          >
            <div className="min-w-0 flex-1 space-y-1">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="font-bold text-[12px]">{m.alias.trim() || m.modelId}</span>
                {m.alias.trim() && (
                  <span className="font-mono text-[11px] text-[var(--studio-text-muted)]">({m.modelId})</span>
                )}
                <span className="ui-badge text-[10px]">
                  {prov?.name || "未知来源"} · {prov ? protocolShortLabel(prov.protocol) : "-"}
                </span>
                {keyReady ? (
                  <span className="ui-badge ui-badge--success text-[10px]">密钥已配</span>
                ) : (
                  <span className="ui-badge ui-badge--warn text-[10px]">未填密钥</span>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--studio-text-muted)]">
                <span>Max Tokens: {m.maxTokens ?? "默认"}</span>
                <span>·</span>
                <span>Temp: {m.temperature ?? "默认"}</span>
                <span>·</span>
                <span>思考: {THINKING_LABELS[m.thinking] ?? m.thinking}</span>
                {prov?.baseUrl && (
                  <>
                    <span>·</span>
                    <span className="font-mono truncate max-w-[220px]" title={prov.baseUrl}>
                      {prov.baseUrl}
                    </span>
                  </>
                )}
              </div>
              {testRes && (
                <div
                  className={`text-[10.5px] inline-flex items-center gap-1 ${
                    testRes.ok ? "text-emerald-600 dark:text-emerald-400" : "text-amber-600 dark:text-amber-400"
                  }`}
                >
                  {testRes.ok ? <CheckCircle2 className="w-3 h-3" /> : <XCircle className="w-3 h-3" />}
                  <span>
                    {testRes.message}
                    {testRes.elapsedMs > 0 ? ` (${testRes.elapsedMs}ms)` : ""}
                  </span>
                </div>
              )}
            </div>

            <div className="flex items-center gap-1 shrink-0">
              {prov && (
                <button
                  type="button"
                  onClick={() => onAddMoreFromProvider(prov.id)}
                  className="ui-btn py-1 px-2 text-[11px]"
                  title={`回到「${prov.name}」的模型列表继续勾选/补加更多模型，免重填 URL 与密钥`}
                >
                  <Plus className="w-3 h-3" /> 补选
                </button>
              )}
              <button
                type="button"
                disabled={testingId === m.id}
                onClick={() => void handleTest(m)}
                className="ui-btn py-1 px-2 text-[11px]"
                title="测试该模型对应接口的连通性"
              >
                <Wifi className={`w-3 h-3 ${testingId === m.id ? "animate-pulse" : ""}`} />
                <span>{testingId === m.id ? "测试中" : "测试"}</span>
              </button>
              <button type="button" onClick={() => setEditingId(m.id)} className="ui-btn py-1 px-2 text-[11px]">
                <Edit3 className="w-3 h-3" /> 编辑
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void onDeleteModel(m.id)}
                className="ui-btn ui-btn--ghost p-1 text-rose-500"
                title="删除此模型"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        );
      })}
    </div>
  );
};
