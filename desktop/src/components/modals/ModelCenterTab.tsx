/**
 * ModelCenterTab.tsx —— 模型中心总控页：.env 双向同步条 + 1→9 步添加/同源补选向导 + 已有模型（一条一个） + 职能分配。
 */

import React, { useEffect, useState } from "react";

import { Cpu, Download, FileEdit, FolderOpen, Plus, Save, Upload } from "lucide-react";

import {
  fetchModelRegistry,
  importEnvToRegistry,
  openWorkspaceEnv,
  saveModelRegistry,
  syncRegistryToEnv,
} from "../../services/modelRegistryService";
import { useStudioStore } from "../../store/useStudioStore";

import { AddModelsWizard } from "./AddModelsWizard";
import { RoleBindingsSection } from "./RoleBindingsSection";
import { SavedModelsList } from "./SavedModelsList";

import type { ModelRoleId } from "../../types/audiobook";
import {
  REUSE_PROSE_ID,
  type ApiProviderInput,
  type EffectiveRoleStatus,
  type MaskedApiProviderView,
  type MaskedModelRegistryView,
  type ModelProfile,
  type RoleBinding,
} from "../../types/modelRegistry";

interface ModelCenterTabProps {
  modalOpen: boolean;
}

export const ModelCenterTab: React.FC<ModelCenterTabProps> = ({ modalOpen }) => {
  const pushToast = useStudioStore((s) => s.pushToast);

  const [providers, setProviders] = useState<ApiProviderInput[]>([]);
  const [maskedById, setMaskedById] = useState<Record<string, MaskedApiProviderView>>({});
  const [models, setModels] = useState<ModelProfile[]>([]);
  const [bindings, setBindings] = useState<Record<string, RoleBinding>>({});
  const [effectiveRoles, setEffectiveRoles] = useState<Record<string, EffectiveRoleStatus>>({});
  const [envPath, setEnvPath] = useState("");
  const [envExists, setEnvExists] = useState(false);

  // null = 关闭向导；"" = 新建连接向导；"prov-xxx" = 回到该来源继续补选模型
  const [wizardProviderId, setWizardProviderId] = useState<string | null>(null);
  const [syncEnvOnSave, setSyncEnvOnSave] = useState(true);
  const [bindingsDirty, setBindingsDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [importing, setImporting] = useState(false);
  const [syncingEnv, setSyncingEnv] = useState(false);

  const applyView = (v: MaskedModelRegistryView) => {
    setMaskedById(Object.fromEntries(v.providers.map((p) => [p.id, p])));
    setProviders(
      v.providers.map((p) => ({
        id: p.id,
        name: p.name,
        protocol: p.protocol,
        baseUrl: p.baseUrl,
        apiKey: "",
        fetchedModels: p.fetchedModels ?? [],
      })),
    );
    setModels(v.models ?? []);
    setBindings(v.bindings ?? {});
    setEffectiveRoles(v.effectiveRoles ?? {});
    setEnvPath(v.envFilePath || "");
    setEnvExists(Boolean(v.envFileExists));
    setBindingsDirty(false);
  };

  useEffect(() => {
    if (!modalOpen) return;
    let alive = true;
    void fetchModelRegistry()
      .then(({ data }) => {
        if (alive) applyView(data);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [modalOpen]);

  const persistRegistry = async (
    nextProviders: ApiProviderInput[],
    nextModels: ModelProfile[],
    nextBindings: Record<string, RoleBinding>,
    successMsg: string,
    alsoSyncEnv = false,
  ) => {
    setSaving(true);
    try {
      const { data } = await saveModelRegistry({
        providers: nextProviders,
        models: nextModels,
        bindings: nextBindings,
      });
      applyView(data);
      if (alsoSyncEnv) {
        try {
          await syncRegistryToEnv();
          pushToast("success", `${successMsg}（已同步更新 .env）`);
          return;
        } catch {
          // 尚无有效槽位可同步时忽略，不影响主保存成功提示
        }
      }
      pushToast("success", successMsg);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleWizardCommit = async (
    provider: ApiProviderInput,
    newModels: ModelProfile[],
    isExistingProvider: boolean,
  ) => {
    const nextProviders = isExistingProvider
      ? providers.map((p) =>
          p.id === provider.id
            ? {
                ...p,
                name: provider.name || p.name,
                protocol: provider.protocol,
                baseUrl: provider.baseUrl,
                apiKey: provider.apiKey || p.apiKey,
                fetchedModels: provider.fetchedModels.length > 0 ? provider.fetchedModels : p.fetchedModels,
              }
            : p,
        )
      : [...providers, provider];
    const nextModels = [...models, ...newModels];
    await persistRegistry(nextProviders, nextModels, bindings, `已保存 ${newModels.length} 个新模型到「已有模型」`);
    setWizardProviderId(null);
  };

  const handleUpdateModel = async (
    updated: ModelProfile,
    providerPatch?: { name: string; baseUrl: string; apiKey: string; fetchedModels?: string[] },
  ) => {
    const nextModels = models.map((m) => (m.id === updated.id ? updated : m));
    const nextProviders = providerPatch
      ? providers.map((p) =>
          p.id === updated.providerId
            ? {
                ...p,
                name: providerPatch.name || p.name,
                baseUrl: providerPatch.baseUrl || p.baseUrl,
                apiKey: providerPatch.apiKey || p.apiKey,
                fetchedModels: providerPatch.fetchedModels?.length ? providerPatch.fetchedModels : p.fetchedModels,
              }
            : p,
        )
      : providers;
    await persistRegistry(
      nextProviders,
      nextModels,
      bindings,
      `已更新模型「${updated.alias || updated.modelId}」`,
      syncEnvOnSave,
    );
  };

  const handleDeleteModel = async (modelId: string) => {
    const nextModels = models.filter((m) => m.id !== modelId);
    const usedProvIds = new Set(nextModels.map((m) => m.providerId));
    const nextProviders = providers.filter((p) => usedProvIds.has(p.id));
    const nextBindings: Record<string, RoleBinding> = {};
    for (const [k, b] of Object.entries(bindings)) {
      nextBindings[k] = {
        primaryModelId:
          b.primaryModelId === modelId ? (k === "prose" || k === "decision" ? "" : REUSE_PROSE_ID) : b.primaryModelId,
        fallbackModelId: b.fallbackModelId === modelId ? "" : b.fallbackModelId,
        thinkingOverride: b.thinkingOverride ?? "inherit",
      };
    }
    await persistRegistry(nextProviders, nextModels, nextBindings, "已删除模型", syncEnvOnSave);
  };

  const handleSaveBindings = async () => {
    await persistRegistry(providers, models, bindings, "职能分配已保存并立即生效", syncEnvOnSave);
  };

  const handleImportEnv = async () => {
    setImporting(true);
    try {
      const { data } = await importEnvToRegistry();
      applyView(data);
      pushToast("success", "已从工作区 .env 同步最新连接与槽位到模型中心");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  const handleSyncToEnv = async () => {
    setSyncingEnv(true);
    try {
      const { data } = await syncRegistryToEnv();
      setEnvExists(true);
      pushToast("success", `已将当前模型分配同步写入：${data}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSyncingEnv(false);
    }
  };

  const handleOpenEnv = async (openDirectly: boolean) => {
    try {
      const { data } = await openWorkspaceEnv(openDirectly);
      pushToast("info", openDirectly ? `已打开编辑：${data}` : `已在文件管理器定位：${data}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="space-y-4 text-xs">
      {/* .env 快捷入口 + 双向同步 */}
      <div className="rounded-lg bg-[var(--studio-elevated)] border border-[var(--studio-border)] p-3 flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0 flex-1 space-y-0.5">
          <div className="font-semibold text-[11.5px]">工作区 .env 快捷入口（支持双向同步）</div>
          <div className="text-[11px] font-mono text-[var(--studio-text-muted)] truncate" title={envPath}>
            {envExists ? envPath : `${envPath || ".env"}（尚不存在，点打开或同步将自动创建）`}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
          <button type="button" onClick={() => void handleOpenEnv(true)} className="ui-btn py-1 px-2 text-[11px]">
            <FileEdit className="w-3 h-3" /> 编辑 .env
          </button>
          <button type="button" onClick={() => void handleOpenEnv(false)} className="ui-btn py-1 px-2 text-[11px]">
            <FolderOpen className="w-3 h-3" /> Finder
          </button>
          <button type="button" disabled={importing} onClick={() => void handleImportEnv()} className="ui-btn py-1 px-2 text-[11px]">
            <Download className="w-3 h-3" /> {importing ? "同步中..." : "从 .env 导入"}
          </button>
          <button type="button" disabled={syncingEnv} onClick={() => void handleSyncToEnv()} className="ui-btn py-1 px-2 text-[11px]">
            <Upload className="w-3 h-3" /> {syncingEnv ? "写入中..." : "同步到 .env"}
          </button>
        </div>
      </div>

      {/* 已有模型 + 已接入来源快捷补选 + 向导 */}
      <section className="space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Cpu className="w-4 h-4 text-[var(--studio-accent)]" />
            <span className="font-bold text-xs">已有模型（{models.length} 个 · 一条一个，点「补选」可回原来源继续勾选）</span>
          </div>
          {wizardProviderId === null && (
            <button
              type="button"
              onClick={() => setWizardProviderId("")}
              className="ui-btn ui-btn--primary py-1 px-2.5 text-[11px]"
            >
              <Plus className="w-3.5 h-3.5" /> 添加新来源/模型
            </button>
          )}
        </div>

        {providers.length > 0 && wizardProviderId === null && (
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] text-[var(--studio-text-muted)]">快捷补选来源：</span>
            {providers.map((p) => {
              const count = models.filter((m) => m.providerId === p.id).length;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => setWizardProviderId(p.id)}
                  className="ui-btn py-0.5 px-2 text-[11px]"
                  title={`回到「${p.name}」的模型列表继续勾选，无需重填 URL 和 API Key`}
                >
                  <Plus className="w-3 h-3" />
                  <span>
                    {p.name}（已选 {count} 个）· 补选模型
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {wizardProviderId !== null && (
          <AddModelsWizard
            key={wizardProviderId || "__new__"}
            initialProviderId={wizardProviderId}
            existingProviders={providers}
            existingModels={models}
            maskedById={maskedById}
            saving={saving}
            onCommit={handleWizardCommit}
            onCancel={() => setWizardProviderId(null)}
          />
        )}

        <SavedModelsList
          providers={providers}
          maskedById={maskedById}
          models={models}
          saving={saving}
          onUpdateModel={handleUpdateModel}
          onDeleteModel={handleDeleteModel}
          onAddMoreFromProvider={(pid) => setWizardProviderId(pid)}
        />
      </section>

      {/* 职能分配 */}
      <RoleBindingsSection
        providers={providers}
        models={models}
        bindings={bindings}
        effectiveRoles={effectiveRoles}
        onUpdateBinding={(roleId: ModelRoleId, patch) => {
          setBindingsDirty(true);
          setBindings((prev) => {
            const cur = prev[roleId] ?? { primaryModelId: "", fallbackModelId: "", thinkingOverride: "inherit" };
            return { ...prev, [roleId]: { ...cur, ...patch } };
          });
        }}
      />

      <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-[var(--studio-border)]">
        <label className="inline-flex items-center gap-1.5 text-[11px] text-[var(--studio-text-muted)] cursor-pointer">
          <input
            type="checkbox"
            checked={syncEnvOnSave}
            onChange={(e) => setSyncEnvOnSave(e.target.checked)}
          />
          <span>
            保存时同步更新工作区 .env（保留注释与其他变量）
            {bindingsDirty ? " · 有未保存改动" : ""}
          </span>
        </label>
        <button
          type="button"
          disabled={saving}
          onClick={() => void handleSaveBindings()}
          className="ui-btn ui-btn--primary px-4 py-1.5 text-xs"
        >
          <Save className="w-3.5 h-3.5" />
          <span>{saving ? "保存中..." : "保存职能分配"}</span>
        </button>
      </div>
    </div>
  );
};
