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
import { clearAllUnsavedGuards, confirmLeaveUnsavedAsync } from "../../store/unsavedGuard";

import { AudioTtsSettingsSection } from "./AudioTtsSettingsSection";
import { ModelCenterTab } from "./ModelCenterTab";
import { NetworkAndDefaultsTab } from "./NetworkAndDefaultsTab";
import { WritingAccounts } from "./WritingAccounts";

import type {
  ApiProtocol,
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

  const [globalProxy, setGlobalProxy] = useState("");
  const [bypassDomestic, setBypassDomestic] = useState(true);
  const [rolesDraft, setRolesDraft] = useState<Record<string, RoleSlotInput>>(DEFAULT_ROLES);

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
      pushToast("success", data.length > 0 ? `已拉取 ${data.length} 个模型，推荐在「模型中心」按接入源管理与复用` : "连接成功，但网关未返回模型列表");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setFetchingModels(false);
    }
  };

  const handleSaveProjectsDir = async () => {
    const rootChanged = Boolean(settings?.projectsDir && projectsDir.trim() && projectsDir.trim() !== settings.projectsDir);
    if (rootChanged) {
      const lang = useStudioStore.getState().uiLang;
      const ok = await confirmLeaveUnsavedAsync(lang === "en" ? "switching project root folder" : "切换项目保存目录", lang);
      if (!ok) return;
    }
    setSavingProjectsDir(true);
    try {
      const { data } = await saveProjectsDir(projectsDir);
      if (rootChanged) clearAllUnsavedGuards();
      setSettingsState(data);
      setProjectsDir(data.projectsDir);
      if (!await refreshProjects()) return;
      const en = useStudioStore.getState().uiLang === "en";
      pushToast("success", en ? `Projects folder switched to: ${data.projectsDir}; bookshelf refreshed.` : `项目保存位置已切换至：${data.projectsDir}，书架已刷新`);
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
      // 串行写入避免并发覆盖 desktop_settings.json；留空 slot* 保持与 .env 实时联动，界面覆盖统一走 roleConfigs
      const stRes = await saveStudioSettings({
        llmBaseUrl,
        llmApiKey,
        slotReasoning: "",
        slotProse: "",
        slotFast: "",
        slotDecision: "",
        qwenBaseUrl: settings?.qwenBaseUrl ?? "",
        qwenApiKey: "",
        googleBaseUrl: settings?.googleBaseUrl ?? "",
        googleApiKey: "",
        openaiBaseUrl: settings?.openaiBaseUrl ?? "",
        openaiApiKey: "",
        minimaxBaseUrl: settings?.minimaxBaseUrl ?? "",
        minimaxApiKey: "",
      });
      await saveRoleAndProxySettings({
        globalProxy,
        bypassDomesticProxy: bypassDomestic,
        roles: rolesDraft,
      });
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
              <span>模型中心（接入源与复用）</span>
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
            <WritingAccounts>
              <ModelCenterTab modalOpen={open} />
            </WritingAccounts>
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
