/**
 * SavedModelsList.tsx —— 步骤 10「已有模型」一条一个列表（展示名称/归属/Max Tokens/Temp/默认思考，支持行内测试/编辑/删除）。
 */

import React, { useState } from "react";

import { CheckCircle2, Edit3, Plus, Save, Trash2, Wifi, X, XCircle } from "lucide-react";

import { testConnection } from "../../services/modelRegistryService";

import type { ThinkingMode } from "../../types/audiobook";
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
  onUpdateModel: (
    model: ModelProfile,
    providerPatch?: { name: string; baseUrl: string; apiKey: string },
  ) => Promise<void>;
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
  const [editModel, setEditModel] = useState<ModelProfile | null>(null);
  const [editProvName, setEditProvName] = useState("");
  const [editBaseUrl, setEditBaseUrl] = useState("");
  const [editApiKey, setEditApiKey] = useState("");

  const [testingId, setTestingId] = useState<string | null>(null);
  const [testById, setTestById] = useState<Record<string, ConnectionTestResult>>({});

  const provById = Object.fromEntries(providers.map((p) => [p.id, p]));

  const startEdit = (m: ModelProfile) => {
    const prov = provById[m.providerId];
    setEditingId(m.id);
    setEditModel({ ...m });
    setEditProvName(prov?.name ?? "");
    setEditBaseUrl(prov?.baseUrl ?? "");
    setEditApiKey("");
  };

  const handleSaveEdit = async () => {
    if (!editModel) return;
    await onUpdateModel(editModel, {
      name: editProvName.trim(),
      baseUrl: editBaseUrl.trim(),
      apiKey: editApiKey.trim(),
    });
    setEditingId(null);
    setEditModel(null);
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
        const isEditing = editingId === m.id && editModel !== null;
        const testRes = testById[m.id];

        if (isEditing && editModel) {
          return (
            <div
              key={m.id}
              className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-surface)] p-3 space-y-2"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-bold text-[11.5px]">编辑模型：{m.alias || m.modelId}</span>
                <button
                  type="button"
                  onClick={() => {
                    setEditingId(null);
                    setEditModel(null);
                  }}
                  className="ui-btn ui-btn--ghost p-1"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-4 gap-2">
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">Model ID</span>
                  <input
                    value={editModel.modelId}
                    onChange={(e) => setEditModel({ ...editModel, modelId: e.target.value })}
                    className="ui-input py-1 text-xs font-mono"
                  />
                </label>
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">别名 Alias（留空用 Model ID）</span>
                  <input
                    value={editModel.alias}
                    onChange={(e) => setEditModel({ ...editModel, alias: e.target.value })}
                    className="ui-input py-1 text-xs"
                  />
                </label>
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">Max Tokens</span>
                  <input
                    type="number"
                    min={128}
                    step={512}
                    value={editModel.maxTokens ?? ""}
                    onChange={(e) =>
                      setEditModel({ ...editModel, maxTokens: e.target.value ? Number(e.target.value) : null })
                    }
                    placeholder="默认"
                    className="ui-input py-1 text-xs"
                  />
                </label>
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">Temperature</span>
                  <input
                    type="number"
                    min={0}
                    max={2}
                    step={0.1}
                    value={editModel.temperature ?? ""}
                    onChange={(e) =>
                      setEditModel({
                        ...editModel,
                        temperature: e.target.value !== "" ? Number(e.target.value) : null,
                      })
                    }
                    placeholder="默认"
                    className="ui-input py-1 text-xs"
                  />
                </label>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">默认思考模式</span>
                  <select
                    value={editModel.thinking}
                    onChange={(e) => setEditModel({ ...editModel, thinking: e.target.value as ThinkingMode })}
                    className="ui-select py-1 text-xs"
                  >
                    <option value="off">关闭思考</option>
                    <option value="auto">模型默认</option>
                    <option value="on">开启思考</option>
                  </select>
                </label>
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">归属名称（同源共享）</span>
                  <input
                    value={editProvName}
                    onChange={(e) => setEditProvName(e.target.value)}
                    className="ui-input py-1 text-xs"
                  />
                </label>
                <label className="space-y-0.5">
                  <span className="text-[10.5px] text-[var(--studio-text-muted)]">重置 API Key（留空不改）</span>
                  <input
                    type="password"
                    value={editApiKey}
                    onChange={(e) => setEditApiKey(e.target.value)}
                    placeholder={masked?.keyConfigured ? `已保存 ${masked.keyMasked}` : "输入新 API Key"}
                    className="ui-input py-1 text-xs font-mono"
                  />
                </label>
              </div>

              <label className="block space-y-0.5">
                <span className="text-[10.5px] text-[var(--studio-text-muted)]">Base URL（同源共享）</span>
                <input
                  value={editBaseUrl}
                  onChange={(e) => setEditBaseUrl(e.target.value)}
                  className="ui-input py-1 text-xs font-mono"
                />
              </label>

              <div className="flex justify-end gap-1.5 pt-1">
                <button
                  type="button"
                  onClick={() => {
                    setEditingId(null);
                    setEditModel(null);
                  }}
                  className="ui-btn py-1 px-2.5 text-[11px]"
                >
                  取消
                </button>
                <button
                  type="button"
                  disabled={saving || !editModel.modelId.trim()}
                  onClick={() => void handleSaveEdit()}
                  className="ui-btn ui-btn--primary py-1 px-3 text-[11px]"
                >
                  <Save className="w-3 h-3" /> {saving ? "保存中..." : "保存修改"}
                </button>
              </div>
            </div>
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
              <button type="button" onClick={() => startEdit(m)} className="ui-btn py-1 px-2 text-[11px]">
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
