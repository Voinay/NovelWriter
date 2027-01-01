/**
 * AddModelsWizard.tsx —— 1→9 步线性「添加模型」向导（支持一键同源补选，免重填 URL/Key）。
 */

import { initialThinking } from "./thinkingModes";
import React, { useEffect, useMemo, useState } from "react";

import { CheckCircle2, RefreshCw, Save, Settings2, Wifi, X, XCircle } from "lucide-react";

import { fetchConnectionModels, testConnection } from "../../services/modelRegistryService";

import { WizardModelPicker, type DraftModel } from "./WizardModelPicker";

import type { ApiProtocol } from "../../types/audiobook";
import {
  PROTOCOL_PRESETS,
  protocolShortLabel,
  type ApiProviderInput,
  type ConnectionTestResult,
  type MaskedApiProviderView,
  type ModelProfile,
} from "../../types/modelRegistry";

interface AddModelsWizardProps {
  initialProviderId?: string;
  existingProviders: ApiProviderInput[];
  existingModels: ModelProfile[];
  maskedById: Record<string, MaskedApiProviderView>;
  saving: boolean;
  onCommit: (provider: ApiProviderInput, newModels: ModelProfile[], isExistingProvider: boolean) => Promise<void>;
  onCancel: () => void;
}

function inferSourceName(baseUrl: string, protocol: ApiProtocol): string {
  try {
    const host = new URL(baseUrl.trim()).hostname.replace(/^www\./, "");
    if (host) return host;
  } catch {
    // ignore malformed URL while typing
  }
  return protocolShortLabel(protocol);
}

const DEFAULT_BASE_SET = new Set(PROTOCOL_PRESETS.map((p) => p.defaultBase));

export const AddModelsWizard: React.FC<AddModelsWizardProps> = ({
  initialProviderId = "",
  existingProviders,
  existingModels,
  maskedById,
  saving,
  onCommit,
  onCancel,
}) => {
  const initProv = existingProviders.find((p) => p.id === initialProviderId);

  const [reuseProviderId, setReuseProviderId] = useState(initProv?.id ?? "");
  const [showConnFields, setShowConnFields] = useState(!initProv);
  const [protocol, setProtocol] = useState<ApiProtocol>(initProv?.protocol ?? "openai_chat");
  const [sourceName, setSourceName] = useState(initProv?.name ?? "");
  const [baseUrl, setBaseUrl] = useState(initProv?.baseUrl ?? PROTOCOL_PRESETS[0].defaultBase);
  const [apiKey, setApiKey] = useState("");
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<ConnectionTestResult | null>(null);
  const [fetching, setFetching] = useState(false);
  const [fetchError, setFetchError] = useState("");
  const [fetchedModels, setFetchedModels] = useState<string[]>(initProv?.fetchedModels ?? []);
  const [drafts, setDrafts] = useState<DraftModel[]>([]);

  const reusedMasked = reuseProviderId ? maskedById[reuseProviderId] : undefined;
  const currentPreset = PROTOCOL_PRESETS.find((p) => p.id === protocol) ?? PROTOCOL_PRESETS[0];

  const alreadySavedIds = useMemo(
    () => new Set(reuseProviderId ? existingModels.filter((m) => m.providerId === reuseProviderId).map((m) => m.modelId) : []),
    [reuseProviderId, existingModels],
  );

  // 同源补选且本地尚无缓存模型列表时，自动拉取一次直接展示勾选列表
  useEffect(() => {
    if (!initProv || (initProv.fetchedModels?.length ?? 0) > 0) return;
    let alive = true;
    setFetching(true);
    void fetchConnectionModels({ protocol: initProv.protocol, baseUrl: initProv.baseUrl, providerId: initProv.id })
      .then(({ data }) => {
        if (!alive) return;
        setFetchedModels(data);
        if (data.length === 0) setFetchError("接口连通但未返回列表，可直接在下方手填 Model ID。");
      })
      .catch((err) => {
        if (alive) setFetchError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (alive) setFetching(false);
      });
    return () => { alive = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialProviderId]);

  const handleSelectReuse = (pid: string) => {
    setReuseProviderId(pid);
    setTestResult(null);
    setFetchError("");
    setDrafts([]);
    const found = pid ? existingProviders.find((p) => p.id === pid) : undefined;
    if (!found) {
      setShowConnFields(true);
      setSourceName("");
      setApiKey("");
      setFetchedModels([]);
      return;
    }
    setShowConnFields(false);
    setProtocol(found.protocol);
    setSourceName(found.name);
    setBaseUrl(found.baseUrl);
    setApiKey("");
    setFetchedModels(found.fetchedModels ?? []);
  };

  const handleSelectProtocol = (next: ApiProtocol) => {
    const preset = PROTOCOL_PRESETS.find((p) => p.id === next);
    setProtocol(next);
    setTestResult(null);
    if (preset && (!baseUrl.trim() || DEFAULT_BASE_SET.has(baseUrl.trim()))) setBaseUrl(preset.defaultBase);
  };

  const handleTest = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const { data } = await testConnection({ protocol, baseUrl, apiKeyOverride: apiKey, providerId: reuseProviderId || undefined });
      setTestResult(data);
    } catch (err) {
      setTestResult({ ok: false, statusCode: 0, elapsedMs: 0, modelCount: 0, message: err instanceof Error ? err.message : String(err) });
    } finally {
      setTesting(false);
    }
  };

  const handleFetch = async () => {
    setFetching(true);
    setFetchError("");
    try {
      const { data } = await fetchConnectionModels({ protocol, baseUrl, apiKeyOverride: apiKey, providerId: reuseProviderId || undefined });
      setFetchedModels(data);
      if (data.length === 0) setFetchError("接口连通但未返回列表，可直接在下方手动填入 Model ID。");
    } catch (err) {
      setFetchError(err instanceof Error ? err.message : String(err));
    } finally {
      setFetching(false);
    }
  };

  const toggleModelId = (modelId: string) => {
    const trimmed = modelId.trim();
    if (!trimmed || alreadySavedIds.has(trimmed)) return;
    setDrafts((prev) =>
      prev.some((d) => d.modelId === trimmed)
        ? prev.filter((d) => d.modelId !== trimmed)
        : [...prev, { modelId: trimmed, alias: "", maxTokens: null, temperature: null, thinking: initialThinking(protocol, trimmed) }],
    );
  };

  const addManualIds = (ids: string[]) => {
    setDrafts((prev) => {
      const existing = new Set(prev.map((d) => d.modelId));
      const added: DraftModel[] = ids
        .filter((id) => !existing.has(id) && !alreadySavedIds.has(id))
        .map((id) => ({ modelId: id, alias: "", maxTokens: null, temperature: null, thinking: initialThinking(protocol, id) }));
      return [...prev, ...added];
    });
  };

  const updateDraft = (modelId: string, patch: Partial<DraftModel>) => {
    setDrafts((prev) => prev.map((d) => (d.modelId === modelId ? { ...d, ...patch } : d)));
  };

  const displaySource = sourceName.trim() || inferSourceName(baseUrl, protocol);
  const canCommit = !saving && drafts.length > 0 && baseUrl.trim().length > 0;

  const handleSubmit = async () => {
    if (!canCommit) return;
    const isExisting = Boolean(reuseProviderId);
    const providerId = reuseProviderId || `prov-${Date.now().toString(36)}`;
    const provider: ApiProviderInput = {
      id: providerId,
      name: displaySource,
      protocol,
      baseUrl: baseUrl.trim(),
      apiKey: apiKey.trim(),
      fetchedModels,
    };
    const stamp = Date.now().toString(36);
    const newModels: ModelProfile[] = drafts.map((d, idx) => ({
      id: `model-${stamp}-${idx}`,
      providerId,
      modelId: d.modelId,
      alias: d.alias.trim(),
      thinking: d.thinking,
      maxTokens: d.maxTokens,
      temperature: d.temperature,
      timeoutSec: null,
    }));
    await onCommit(provider, newModels, isExisting);
  };

  return (
    <div className="rounded-lg border-2 border-[var(--studio-accent)]/40 bg-[var(--studio-surface)] p-3.5 space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2 pb-2 border-b border-[var(--studio-border)]">
        <span className="font-bold text-[12.5px]">
          {reuseProviderId ? `从「${displaySource}」补选模型（免重填连接）` : "新增模型向导（步骤 1 → 9）"}
        </span>
        <div className="flex items-center gap-2">
          {existingProviders.length > 0 && (
            <select value={reuseProviderId} onChange={(e) => handleSelectReuse(e.target.value)} className="ui-select py-1 text-[11px] max-w-[230px]">
              <option value="">✨ 新建连接</option>
              {existingProviders.map((p) => (
                <option key={p.id} value={p.id}>
                  复用来源：{p.name} ({protocolShortLabel(p.protocol)})
                </option>
              ))}
            </select>
          )}
          <button type="button" onClick={onCancel} className="ui-btn ui-btn--ghost p-1" title="收起向导">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* 步骤 1~3：复用时默认折叠成摘要条，点「修改连接」可随时展开 */}
      {reuseProviderId && !showConnFields ? (
        <div className="rounded-md bg-[var(--studio-elevated)] border border-[var(--studio-border)] px-2.5 py-2 flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-1.5 min-w-0">
            <span className="ui-badge ui-badge--success text-[10px]">已复用连接</span>
            <span className="font-semibold">{displaySource}</span>
            <span className="ui-badge text-[10px]">{protocolShortLabel(protocol)}</span>
            <span className="font-mono text-[11px] text-[var(--studio-text-muted)] truncate max-w-[240px]">{baseUrl}</span>
            {reusedMasked?.keyConfigured && (
              <span className="text-[10.5px] text-[var(--studio-text-muted)]">密钥 {reusedMasked.keyMasked}</span>
            )}
          </div>
          <button type="button" onClick={() => setShowConnFields(true)} className="ui-btn py-0.5 px-2 text-[11px] shrink-0">
            <Settings2 className="w-3 h-3" /> 修改连接
          </button>
        </div>
      ) : (
        <>
          <div className="space-y-1.5">
            <div className="font-semibold text-[11.5px]">1. 选择接口类型与归属名称</div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
              {PROTOCOL_PRESETS.map((p) => (
                <button key={p.id} type="button" onClick={() => handleSelectProtocol(p.id)} className={`ui-btn py-1.5 px-2 text-[11px] justify-center ${protocol === p.id ? "ui-btn--primary" : ""}`}>
                  {p.label}
                </button>
              ))}
            </div>
            <input value={sourceName} onChange={(e) => setSourceName(e.target.value)} placeholder={`归属名称（可选，如「ali token plan」，留空自动命名 ${inferSourceName(baseUrl, protocol)}）`} className="ui-input py-1 text-xs" />
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
            <label className="space-y-1">
              <span className="font-semibold text-[11.5px]">2. 填入 Base URL</span>
              <input value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder={currentPreset.placeholder} className="ui-input py-1 text-xs font-mono" />
            </label>
            <label className="space-y-1">
              <span className="font-semibold text-[11.5px]">3. 填入 API Key</span>
              <input type="password" value={apiKey} onChange={(e) => setApiKey(e.target.value)} placeholder={reusedMasked?.keyConfigured ? `已保存 (${reusedMasked.keyMasked})，留空沿用` : "sk-... / AIza...（本地 0600 隔离保存）"} className="ui-input py-1 text-xs font-mono" />
            </label>
          </div>
        </>
      )}

      {/* 步骤 4 & 5 */}
      <div className="flex flex-wrap items-center gap-2 pt-0.5">
        <button type="button" disabled={testing || !baseUrl.trim()} onClick={() => void handleTest()} className="ui-btn py-1 px-2.5 text-[11px]">
          <Wifi className={`w-3 h-3 ${testing ? "animate-pulse" : ""}`} />
          <span>{testing ? "测试中..." : "4. 测试连接（可选）"}</span>
        </button>
        <button type="button" disabled={fetching || !baseUrl.trim()} onClick={() => void handleFetch()} className="ui-btn py-1 px-2.5 text-[11px]">
          <RefreshCw className={`w-3 h-3 ${fetching ? "animate-spin" : ""}`} />
          <span>{fetching ? "拉取中..." : fetchedModels.length > 0 ? "5. 重新拉取模型" : "5. 拉取模型（可选）"}</span>
        </button>
        {testResult && (
          <span className={`ui-badge text-[10.5px] inline-flex items-center gap-1 ${testResult.ok ? "ui-badge--success" : "ui-badge--warn"}`}>
            {testResult.ok ? <CheckCircle2 className="w-3 h-3" /> : <XCircle className="w-3 h-3" />}
            <span>{testResult.message}{testResult.elapsedMs > 0 ? ` (${testResult.elapsedMs}ms)` : ""}</span>
          </span>
        )}
        {fetchError && <span className="text-[11px] text-amber-600 dark:text-amber-400">{fetchError}</span>}
      </div>

      {/* 步骤 6～8 */}
      <WizardModelPicker
        protocol={protocol}
        displaySource={displaySource}
        fetchedModels={fetchedModels}
        alreadySavedIds={alreadySavedIds}
        drafts={drafts}
        onToggleModel={toggleModelId}
        onAddManualIds={addManualIds}
        onUpdateDraft={updateDraft}
      />

      {/* 步骤 9 */}
      <div className="flex items-center justify-end gap-2 pt-1">
        <button type="button" onClick={onCancel} className="ui-btn py-1 px-3 text-xs">取消</button>
        <button type="button" disabled={!canCommit} onClick={() => void handleSubmit()} className="ui-btn ui-btn--primary py-1 px-3.5 text-xs">
          <Save className="w-3.5 h-3.5" />
          <span>{saving ? "保存中..." : `9. 保存${drafts.length > 0 ? `新增的 ${drafts.length} 个模型` : "模型"}`}</span>
        </button>
      </div>
    </div>
  );
};
