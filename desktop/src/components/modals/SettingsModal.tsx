/**
 * SettingsModal.tsx —— 三标签页全局配置中心（写作与审计模型 / 有声与盲听质检 / 全局代理与默认网关）。
 *
 * 安全不变量：所有密钥仅驻留 Rust 0600 凭据仓，前端永不接收明文密钥。
 */

import React, { useEffect, useState } from "react";

import { Globe, Headphones, KeyRound, Sparkles, X } from "lucide-react";

import {
  fetchRoleAndProxySettings,
  saveAiCanvasAppPath,
  saveProjectsDir,
  saveRoleAndProxySettings,
} from "../../services/audiobookService";
import { fetchProviderModels, saveStudioSettings } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import { AudioTtsSettingsSection } from "./AudioTtsSettingsSection";
import { ModelRolesSettingsTab } from "./ModelRolesSettingsTab";
import { NetworkAndDefaultsTab } from "./NetworkAndDefaultsTab";

import type {
  ApiProtocol,
  MaskedRoleSlotView,
  ModelRoleId,
  RoleSlotInput,
  ThinkingMode,
} from "../../types/audiobook";

type SettingsTab = "roles" | "audio" | "network";

const DEFAULT_ROLES: Record<ModelRoleId, RoleSlotInput> = {
  prose: { protocol: "openai_chat", baseUrl: "", apiKey: "", model: "", thinking: "off" },
  reasoning: { protocol: "openai_chat", baseUrl: "", apiKey: "", model: "", thinking: "auto" },
  fast: { protocol: "openai_chat", baseUrl: "", apiKey: "", model: "", thinking: "off" },
  asset_review: { protocol: "openai_chat", baseUrl: "", apiKey: "", model: "", thinking: "off" },
  decision: { protocol: "openai_chat", baseUrl: "", apiKey: "", model: "", thinking: "off" },
};

export const SettingsModal: React.FC = () => {
  const open = useStudioStore((s) => s.settingsModalOpen);
  const setOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const settings = useStudioStore((s) => s.settings);
  const setSettingsState = useStudioStore((s) => s.setSettingsState);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [tab, setTab] = useState<SettingsTab>("roles");
  const [saving, setSaving] = useState(false);
  const [savingProjectsDir, setSavingProjectsDir] = useState(false);
  const [savingAiCanvasPath, setSavingAiCanvasPath] = useState(false);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [discoveredModels, setDiscoveredModels] = useState<string[]>([]);

  const [globalProxy, setGlobalProxy] = useState("");
  const [bypassDomestic, setBypassDomestic] = useState(true);
  const [rolesDraft, setRolesDraft] = useState<Record<string, RoleSlotInput>>(DEFAULT_ROLES);
  const [maskedRoles, setMaskedRoles] = useState<Record<string, MaskedRoleSlotView>>({});

  const [llmBaseUrl, setLlmBaseUrl] = useState("");
  const [llmApiKey, setLlmApiKey] = useState("");
  const [projectsDir, setProjectsDir] = useState("");
  const [aiCanvasAppPath, setAiCanvasAppPath] = useState("");

  useEffect(() => {
    if (!open) return;
    if (settings) {
      setLlmBaseUrl(settings.llmBaseUrl);
      setLlmApiKey("");
      setProjectsDir(settings.projectsDir || "");
      setAiCanvasAppPath(settings.aiCanvasAppPath || "");
    }
    let alive = true;
    void fetchRoleAndProxySettings()
      .then(({ data }) => {
        if (!alive) return;
        setGlobalProxy(data.globalProxy);
        setBypassDomestic(data.bypassDomesticProxy);
        setMaskedRoles(data.roles);
        const next: Record<string, RoleSlotInput> = { ...DEFAULT_ROLES };
        for (const [k, v] of Object.entries(data.roles)) {
          next[k] = {
            protocol: (v.protocol || "openai_chat") as ApiProtocol,
            baseUrl: v.baseUrl || "",
            apiKey: "",
            model: v.model || "",
            thinking: (v.thinking || (k === "reasoning" ? "auto" : "off")) as ThinkingMode,
          };
        }
        setRolesDraft(next);
      })
      .catch(() => {
        /* 静默降级 */
      });
    return () => {
      alive = false;
    };
  }, [open, settings]);

  if (!open) return null;

  const updateRole = (roleId: ModelRoleId, patch: Partial<RoleSlotInput>) => {
    setRolesDraft((prev) => ({
      ...prev,
      [roleId]: { ...(prev[roleId] ?? DEFAULT_ROLES[roleId]), ...patch },
    }));
  };

  const handleFetchModels = async () => {
    if (!llmBaseUrl.trim()) {
      pushToast("error", "请先填写默认 Base URL");
      return;
    }
    setFetchingModels(true);
    try {
      const { data } = await fetchProviderModels(llmBaseUrl, llmApiKey);
      setDiscoveredModels(data);
      pushToast("success", data.length > 0 ? `已拉取 ${data.length} 个模型，可在「写作与审计模型」页直接下拉选择` : "连接成功，但网关未返回模型列表");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setFetchingModels(false);
    }
  };

  const handleSaveProjectsDir = async () => {
    setSavingProjectsDir(true);
    try {
      const { data } = await saveProjectsDir(projectsDir);
      setSettingsState(data);
      setProjectsDir(data.projectsDir);
      await refreshProjects();
      pushToast("success", `项目保存位置已切换至：${data.projectsDir}，书架已刷新`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSavingProjectsDir(false);
    }
  };

  const handleSaveAiCanvasAppPath = async () => {
    setSavingAiCanvasPath(true);
    try {
      const { data } = await saveAiCanvasAppPath(aiCanvasAppPath);
      setSettingsState(data);
      setAiCanvasAppPath(data.aiCanvasAppPath || "");
      pushToast(
        "success",
        data.aiCanvasAppPath
          ? `AI Canvas 路径已锁定为：${data.aiCanvasAppPath}`
          : "已清空自定义路径，恢复自动检测 AI Canvas",
      );
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSavingAiCanvasPath(false);
    }
  };

  const handleSaveRoleAndNetwork = async () => {
    setSaving(true);
    try {
      const [rpRes, stRes] = await Promise.all([
        saveRoleAndProxySettings({
          globalProxy,
          bypassDomesticProxy: bypassDomestic,
          roles: rolesDraft,
        }),
        saveStudioSettings({
          llmBaseUrl,
          llmApiKey,
          slotReasoning: rolesDraft.reasoning?.model || settings?.slotReasoning || "",
          slotProse: rolesDraft.prose?.model || settings?.slotProse || "",
          slotFast: rolesDraft.fast?.model || settings?.slotFast || "",
          slotDecision: rolesDraft.decision?.model || settings?.slotDecision || "",
          qwenBaseUrl: settings?.qwenBaseUrl ?? "",
          qwenApiKey: "",
          googleBaseUrl: settings?.googleBaseUrl ?? "",
          googleApiKey: "",
          openaiBaseUrl: settings?.openaiBaseUrl ?? "",
          openaiApiKey: "",
          minimaxBaseUrl: settings?.minimaxBaseUrl ?? "",
          minimaxApiKey: "",
        }),
      ]);
      setMaskedRoles(rpRes.data.roles);
      setSettingsState(stRes.data);
      setLlmApiKey("");
      pushToast("success", "全局代理与各职能模型配置已安全保存（0600 隔离）");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="模型、语音与代理设置">
      <div className="ui-card w-full max-w-3xl max-h-[88vh] flex flex-col overflow-hidden">
        <div className="flex items-center justify-between gap-2 px-5 py-3.5 border-b border-[var(--studio-border)] shrink-0">
          <div className="flex items-center gap-2 font-bold text-sm">
            <KeyRound className="w-4 h-4 text-[var(--studio-accent)]" />
            <span>模型、语音与全局代理设置</span>
          </div>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn ui-btn--ghost p-1">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-5 pt-3 pb-2 border-b border-[var(--studio-border)] shrink-0">
          <div className="ui-tabs" role="tablist">
            <button type="button" role="tab" aria-selected={tab === "roles"} onClick={() => setTab("roles")} className="ui-tab">
              <Sparkles className="w-3.5 h-3.5" />
              <span>写作与审计模型</span>
            </button>
            <button type="button" role="tab" aria-selected={tab === "audio"} onClick={() => setTab("audio")} className="ui-tab">
              <Headphones className="w-3.5 h-3.5" />
              <span>有声 TTS 与盲听</span>
            </button>
            <button type="button" role="tab" aria-selected={tab === "network"} onClick={() => setTab("network")} className="ui-tab">
              <Globe className="w-3.5 h-3.5" />
              <span>全局代理与主网关</span>
            </button>
          </div>
        </div>

        <div className="ui-scroll flex-1 p-5">
          {tab === "roles" && (
            <ModelRolesSettingsTab
              rolesDraft={rolesDraft}
              maskedRoles={maskedRoles}
              discoveredModels={discoveredModels}
              saving={saving}
              onUpdateRole={updateRole}
              onSaveRoles={() => void handleSaveRoleAndNetwork()}
            />
          )}

          {tab === "audio" && <AudioTtsSettingsSection modalOpen={open} />}

          {tab === "network" && (
            <NetworkAndDefaultsTab
              settings={settings}
              globalProxy={globalProxy}
              bypassDomesticProxy={bypassDomestic}
              llmBaseUrl={llmBaseUrl}
              llmApiKey={llmApiKey}
              projectsDir={projectsDir}
              savingProjectsDir={savingProjectsDir}
              aiCanvasAppPath={aiCanvasAppPath}
              savingAiCanvasPath={savingAiCanvasPath}
              fetchingModels={fetchingModels}
              saving={saving}
              onGlobalProxyChange={setGlobalProxy}
              onBypassDomesticChange={setBypassDomestic}
              onLlmBaseUrlChange={setLlmBaseUrl}
              onLlmApiKeyChange={setLlmApiKey}
              onProjectsDirChange={setProjectsDir}
              onSaveProjectsDir={() => void handleSaveProjectsDir()}
              onAiCanvasAppPathChange={setAiCanvasAppPath}
              onSaveAiCanvasAppPath={() => void handleSaveAiCanvasAppPath()}
              onApplyPreset={(p) => {
                setLlmBaseUrl(p.baseUrl);
                updateRole("prose", { model: p.prose, thinking: "off" });
                updateRole("reasoning", { model: p.reasoning, thinking: "auto" });
                updateRole("fast", { model: p.fast, thinking: "off" });
                pushToast("info", `已填充 ${p.label} 推荐连接与各职能建议模型，填好 Key 即可保存`);
              }}
              onFetchModels={() => void handleFetchModels()}
              onSaveAll={() => void handleSaveRoleAndNetwork()}
            />
          )}
        </div>
      </div>
    </div>
  );
};
