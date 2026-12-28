/**
 * SavedModelEditCard.tsx —— 已有模型的行内编辑卡片（支持同源测试连接、重新拉取模型列表并点选更换 Model ID）。
 */

import React, { useMemo, useState } from "react";

import { CheckCircle2, RefreshCw, Save, Search, Wifi, X, XCircle } from "lucide-react";

import { fetchConnectionModels, testConnection } from "../../services/modelRegistryService";

import type { ThinkingMode } from "../../types/audiobook";
import type {
  ApiProviderInput,
  ConnectionTestResult,
  MaskedApiProviderView,
  ModelProfile,
} from "../../types/modelRegistry";

export interface ModelProviderPatch {
  name: string;
  baseUrl: string;
  apiKey: string;
  fetchedModels?: string[];
}

interface SavedModelEditCardProps {
  model: ModelProfile;
  provider?: ApiProviderInput;
  masked?: MaskedApiProviderView;
  saving: boolean;
  onSave: (model: ModelProfile, providerPatch?: ModelProviderPatch) => Promise<void>;
  onCancel: () => void;
}

export const SavedModelEditCard: React.FC<SavedModelEditCardProps> = ({
  model,
  provider,
  masked,
  saving,
  onSave,
  onCancel,
}) => {
  const [editModel, setEditModel] = useState<ModelProfile>({ ...model });
  const [editProvName, setEditProvName] = useState(provider?.name ?? "");
  const [editBaseUrl, setEditBaseUrl] = useState(provider?.baseUrl ?? "");
  const [editApiKey, setEditApiKey] = useState("");

  const [fetched, setFetched] = useState<string[]>(provider?.fetchedModels ?? []);
  const [filterText, setFilterText] = useState("");
  const [fetching, setFetching] = useState(false);
  const [fetchErr, setFetchErr] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [testRes, setTestRes] = useState<ConnectionTestResult | null>(null);

  const filteredModels = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    return q ? fetched.filter((id) => id.toLowerCase().includes(q)) : fetched;
  }, [fetched, filterText]);

  const handleTest = async () => {
    if (!provider) return;
    setTesting(true);
    setTestRes(null);
    try {
      const { data } = await testConnection({
        protocol: provider.protocol,
        baseUrl: editBaseUrl.trim() || provider.baseUrl,
        apiKeyOverride: editApiKey.trim() || provider.apiKey,
        providerId: provider.id,
      });
      setTestRes(data);
    } catch (err) {
      setTestRes({
        ok: false,
        statusCode: 0,
        elapsedMs: 0,
        modelCount: 0,
        message: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setTesting(false);
    }
  };

  const handleFetchModels = async () => {
    if (!provider) return;
    setFetching(true);
    setFetchErr(null);
    try {
      const { data } = await fetchConnectionModels({
        protocol: provider.protocol,
        baseUrl: editBaseUrl.trim() || provider.baseUrl,
        apiKeyOverride: editApiKey.trim() || provider.apiKey,
        providerId: provider.id,
      });
      setFetched(data);
      if (data.length === 0) setFetchErr("接口连通但返回空列表，请手动输入 Model ID");
    } catch (err) {
      setFetchErr(err instanceof Error ? err.message : String(err));
    } finally {
      setFetching(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-accent)] bg-[var(--studio-surface)] p-3 space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <span className="font-bold text-[11.5px]">编辑模型：{model.alias || model.modelId}</span>
        <button type="button" onClick={onCancel} className="ui-btn ui-btn--ghost p-1">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-4 gap-2">
        <label className="space-y-0.5">
          <span className="text-[10.5px] text-[var(--studio-text-muted)]">Model ID（可手填或下方点选）</span>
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
            onChange={(e) => setEditModel({ ...editModel, maxTokens: e.target.value ? Number(e.target.value) : null })}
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
              setEditModel({ ...editModel, temperature: e.target.value !== "" ? Number(e.target.value) : null })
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
          <input value={editProvName} onChange={(e) => setEditProvName(e.target.value)} className="ui-input py-1 text-xs" />
        </label>
        <label className="space-y-0.5">
          <span className="text-[10.5px] text-[var(--studio-text-muted)]">重置 API Key（留空沿用已存密钥）</span>
          <input
            type="password"
            value={editApiKey}
            onChange={(e) => setEditApiKey(e.target.value)}
            placeholder={masked?.keyConfigured ? `已保存 ${masked.keyMasked}` : "输入新 API Key"}
            className="ui-input py-1 text-xs font-mono"
          />
        </label>
      </div>

      <div className="flex flex-wrap items-end gap-2">
        <label className="flex-1 min-w-[220px] space-y-0.5">
          <span className="text-[10.5px] text-[var(--studio-text-muted)]">Base URL（同源共享）</span>
          <input
            value={editBaseUrl}
            onChange={(e) => setEditBaseUrl(e.target.value)}
            className="ui-input py-1 text-xs font-mono"
          />
        </label>
        {provider && (
          <div className="flex items-center gap-1.5 shrink-0">
            <button type="button" disabled={testing} onClick={() => void handleTest()} className="ui-btn py-1 px-2.5 text-[11px]">
              <Wifi className={`w-3 h-3 ${testing ? "animate-pulse" : ""}`} />
              <span>{testing ? "测试中..." : "测试连接"}</span>
            </button>
            <button
              type="button"
              disabled={fetching}
              onClick={() => void handleFetchModels()}
              className="ui-btn ui-btn--primary py-1 px-2.5 text-[11px]"
              title="向该接入源重新拉取最新可用模型列表，方便直接点选切换"
            >
              <RefreshCw className={`w-3 h-3 ${fetching ? "animate-spin" : ""}`} />
              <span>{fetching ? "拉取中..." : "重新拉取模型"}</span>
            </button>
          </div>
        )}
      </div>

      {testRes && (
        <div
          className={`text-[11px] flex items-center gap-1 ${
            testRes.ok ? "text-emerald-600 dark:text-emerald-400" : "text-amber-600 dark:text-amber-400"
          }`}
        >
          {testRes.ok ? <CheckCircle2 className="w-3.5 h-3.5 shrink-0" /> : <XCircle className="w-3.5 h-3.5 shrink-0" />}
          <span>
            {testRes.message}
            {testRes.elapsedMs > 0 ? ` (${testRes.elapsedMs}ms)` : ""}
          </span>
        </div>
      )}

      {fetchErr && <div className="text-[11px] text-amber-600 dark:text-amber-400">{fetchErr}</div>}

      {fetched.length > 0 && (
        <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-2 space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[10.5px] font-semibold text-[var(--studio-text-secondary)]">
              已拉取 {fetched.length} 个可用模型（点击直接切换当前 Model ID）：
            </span>
            <div className="relative min-w-[160px]">
              <Search className="w-3 h-3 absolute left-2 top-1/2 -translate-y-1/2 text-[var(--studio-text-muted)]" />
              <input
                value={filterText}
                onChange={(e) => setFilterText(e.target.value)}
                placeholder="筛选如 decision / gemini..."
                className="ui-input py-0.5 pl-6 pr-2 text-[11px]"
              />
            </div>
          </div>
          <div className="max-h-36 overflow-y-auto flex flex-wrap gap-1">
            {filteredModels.map((id) => {
              const active = editModel.modelId === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => setEditModel({ ...editModel, modelId: id })}
                  className={`px-2 py-0.5 rounded border text-[11px] font-mono transition ${
                    active
                      ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/15 font-semibold text-[var(--studio-accent)]"
                      : "border-[var(--studio-border)] hover:bg-[var(--studio-surface)]"
                  }`}
                >
                  {id}
                </button>
              );
            })}
            {filteredModels.length === 0 && (
              <span className="text-[11px] text-[var(--studio-text-muted)]">无匹配模型，可清空筛选词或点击「重新拉取模型」</span>
            )}
          </div>
        </div>
      )}

      <div className="flex justify-end gap-1.5 pt-1">
        <button type="button" onClick={onCancel} className="ui-btn py-1 px-2.5 text-[11px]">
          取消
        </button>
        <button
          type="button"
          disabled={saving || !editModel.modelId.trim()}
          onClick={() =>
            void onSave(editModel, {
              name: editProvName.trim(),
              baseUrl: editBaseUrl.trim(),
              apiKey: editApiKey.trim(),
              fetchedModels: fetched.length > 0 ? fetched : undefined,
            })
          }
          className="ui-btn ui-btn--primary py-1 px-3 text-[11px]"
        >
          <Save className="w-3 h-3" /> {saving ? "保存中..." : "保存修改"}
        </button>
      </div>
    </div>
  );
};
