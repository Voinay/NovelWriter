/**
 * LocalBreezeSettingsCard.tsx —— 跨平台本地 Breeze-TTS-2 接入配置与实时结构/连通性检测卡片。
 *
 * 绝不打包模型、不做硬编码下载指引，不限制目录名称、量化精度或操作系统：
 * - `local_cli`：检测任意目录内 `config.json` 架构指纹与权重文件 + 本机 `speech` 运行时；
 * - `http`：跨平台（Windows / Linux / macOS）通过健康探针检测本地 HTTP TTS 服务连通性。
 */

import React, { useEffect, useState } from "react";

import { AlertCircle, CheckCircle2, Loader2, RefreshCw } from "lucide-react";

import {
  fetchBreezeSettings,
  probeBreezeStatus,
  saveBreezeSettings,
} from "../../services/audiobookService";
import { useStudioStore } from "../../store/useStudioStore";

import type { BreezeSettingsInput, BreezeStatusView, MaskedBreezeSettings } from "../../types/audiobook";

interface LocalBreezeSettingsCardProps {
  modalOpen: boolean;
}

const DEFAULT_FORM: BreezeSettingsInput = {
  mode: "local_cli",
  modelDir: "",
  cliPath: "",
  serverUrl: "",
  apiKey: "",
};

export const LocalBreezeSettingsCard: React.FC<LocalBreezeSettingsCardProps> = ({ modalOpen }) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [form, setForm] = useState<BreezeSettingsInput>(DEFAULT_FORM);
  const [masked, setMasked] = useState<MaskedBreezeSettings | null>(null);
  const [status, setStatus] = useState<BreezeStatusView | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!modalOpen) return;
    let alive = true;
    void Promise.all([fetchBreezeSettings(), probeBreezeStatus()])
      .then(([cfgRes, stRes]) => {
        if (!alive) return;
        setMasked(cfgRes.data);
        setStatus(stRes.data);
        setForm({
          mode: cfgRes.data.mode || "local_cli",
          modelDir: cfgRes.data.modelDir,
          cliPath: cfgRes.data.cliPath,
          serverUrl: cfgRes.data.serverUrl,
          apiKey: "",
        });
      })
      .catch(() => {
        /* 静默降级 */
      });
    return () => {
      alive = false;
    };
  }, [modalOpen]);

  const handleSaveAndProbe = async () => {
    setBusy(true);
    try {
      const { data: saved } = await saveBreezeSettings(form);
      setMasked(saved);
      setForm((prev) => ({ ...prev, apiKey: "" }));
      const { data: probed } = await probeBreezeStatus();
      setStatus(probed);
      if (probed.ready) {
        pushToast("success", `本地 Breeze-TTS-2 检测通过：${probed.summary}`);
      } else {
        pushToast("info", `配置已保存，但尚未就绪：${probed.summary}`);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="font-bold">🍃 本地 Breeze-TTS-2（纯离线 · 中英双语与方言 · 绝不内置模型）</span>
        {status && (
          <span
            className={`inline-flex items-center gap-1 text-[11px] font-medium ${
              status.ready ? "text-[var(--studio-success)]" : "text-[var(--studio-warn)]"
            }`}
          >
            {status.ready ? <CheckCircle2 className="w-3.5 h-3.5" /> : <AlertCircle className="w-3.5 h-3.5" />}
            <span>{status.ready ? "已就绪" : "未就绪"}</span>
          </span>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-3 text-[11px]">
        <label className="inline-flex items-center gap-1 cursor-pointer">
          <input
            type="radio"
            name="breeze-mode"
            checked={form.mode !== "http"}
            onChange={() => setForm((p) => ({ ...p, mode: "local_cli" }))}
          />
          <span>本地模型目录直连（按模型架构指纹校验，不限目录名与精度）</span>
        </label>
        <label className="inline-flex items-center gap-1 cursor-pointer">
          <input
            type="radio"
            name="breeze-mode"
            checked={form.mode === "http"}
            onChange={() => setForm((p) => ({ ...p, mode: "http" }))}
          />
          <span>本地 HTTP 服务（Windows / Linux / macOS 通用）</span>
        </label>
      </div>

      {form.mode !== "http" ? (
        <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
          <input
            value={form.modelDir}
            onChange={(e) => setForm((p) => ({ ...p, modelDir: e.target.value }))}
            placeholder="填写本机 Breeze-TTS-2 模型目录绝对路径（任意目录名 / 任意量化精度）"
            className="ui-input font-mono text-xs py-1 sm:col-span-7"
          />
          <input
            value={form.cliPath}
            onChange={(e) => setForm((p) => ({ ...p, cliPath: e.target.value }))}
            placeholder="speech 路径（留空自动探测 PATH）"
            className="ui-input font-mono text-xs py-1 sm:col-span-3"
          />
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleSaveAndProbe()}
            className="ui-btn ui-btn--primary text-xs py-1 sm:col-span-2 justify-center"
          >
            {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
            <span>保存并检测</span>
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
          <input
            value={form.serverUrl}
            onChange={(e) => setForm((p) => ({ ...p, serverUrl: e.target.value }))}
            placeholder="本地服务地址，例如 http://127.0.0.1:8000"
            className="ui-input font-mono text-xs py-1 sm:col-span-6"
          />
          <input
            type="password"
            value={form.apiKey}
            onChange={(e) => setForm((p) => ({ ...p, apiKey: e.target.value }))}
            placeholder={masked?.apiKeyConfigured ? "留空保持现有 Key" : "可选 API Key（本地服务可空）"}
            className="ui-input font-mono text-xs py-1 sm:col-span-4"
          />
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleSaveAndProbe()}
            className="ui-btn ui-btn--primary text-xs py-1 sm:col-span-2 justify-center"
          >
            {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
            <span>保存并检测</span>
          </button>
        </div>
      )}

      {status && (
        <p className="m-0 text-[11px] text-[var(--studio-text-secondary)]">
          检测结果：{status.summary}
          {status.ready && " · 已自动开放「④ 资产 → 角色音色面板」本地捏音色与「⑤ 有声工坊」本地渲染。"}
        </p>
      )}
    </div>
  );
};
