/**
 * HappyShrimpAccountCard.tsx —— HappyShrimp 官网账号 PKCE 浏览器登录、会员等级与积分余额卡片。
 *
 * 安全边界：仅通过系统默认浏览器完成官网授权，令牌由 Rust 侧写入操作系统安全存储（Keychain / DPAPI / Secret Service）。
 */

import React, { useCallback, useEffect, useRef, useState } from "react";

import { listen } from "@tauri-apps/api/event";
import {
  CheckCircle2,
  CircleAlert,
  Copy,
  ExternalLink,
  Loader2,
  LogIn,
  LogOut,
  Music2,
  RefreshCw,
  ShieldCheck,
  XCircle,
} from "lucide-react";

import {
  cancelHappyShrimpLogin,
  fetchHappyShrimpStatus,
  logoutHappyShrimp,
  startHappyShrimpLogin,
} from "../../services/happyshrimpService";
import { useStudioStore } from "../../store/useStudioStore";

import type { HappyShrimpRegion, HappyShrimpStatusView } from "../../types/happyshrimp";

interface HappyShrimpAccountCardProps {
  modalOpen: boolean;
  compact?: boolean;
  onStatusChange?: (view: HappyShrimpStatusView | null) => void;
}

const REGION_LABELS: Record<HappyShrimpRegion, string> = {
  cn: "国内站 (happyshrimp.cn)",
  global: "海外站 (happyshrimp.ai)",
};

export const HappyShrimpAccountCard: React.FC<HappyShrimpAccountCardProps> = ({
  modalOpen,
  compact = false,
  onStatusChange,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [region, setRegion] = useState<HappyShrimpRegion>("cn");
  const [view, setView] = useState<HappyShrimpStatusView | null>(null);
  const [loading, setLoading] = useState(false);
  const [loggingIn, setLoggingIn] = useState(false);
  const [authUrl, setAuthUrl] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const sequence = useRef(0);
  const onStatusChangeRef = useRef(onStatusChange);
  onStatusChangeRef.current = onStatusChange;

  const loadStatus = useCallback(
    async (targetRegion?: HappyShrimpRegion, refreshRemote = true) => {
      const id = ++sequence.current;
      setLoading(true);
      setErrorMsg(null);
      try {
        const { data } = await fetchHappyShrimpStatus(targetRegion, refreshRemote);
        if (id !== sequence.current) return;
        setView(data);
        setRegion(data.region);
        setAuthUrl(data.pendingAuthUrl ?? null);
        onStatusChangeRef.current?.(data);
      } catch (err) {
        if (id !== sequence.current) return;
        onStatusChangeRef.current?.(null);
        setErrorMsg(err instanceof Error ? err.message : String(err));
      } finally {
        if (id === sequence.current) setLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    if (!modalOpen) return;
    void loadStatus(undefined, true);
    const onUpdated = () => { void loadStatus(undefined, true); };
    window.addEventListener("nw-happyshrimp-updated", onUpdated);
    return () => window.removeEventListener("nw-happyshrimp-updated", onUpdated);
  }, [modalOpen, loadStatus]);

  useEffect(() => {
    if (!modalOpen) return;
    let unlisten: (() => void) | undefined;
    void listen<{ region: string; authUrl: string }>("happyshrimp-auth-url", (event) => {
      if (event.payload?.authUrl) setAuthUrl(event.payload.authUrl);
    })
      .then((fn) => { unlisten = fn; })
      .catch(() => {});
    return () => { unlisten?.(); };
  }, [modalOpen]);

  const handleSwitchRegion = (next: HappyShrimpRegion) => {
    setView(null);
    onStatusChangeRef.current?.(null);
    setRegion(next);
    setAuthUrl(null);
    void loadStatus(next, true);
  };

  const handleLogin = async () => {
    setLoggingIn(true);
    setErrorMsg(null);
    setAuthUrl(null);
    try {
      const { data } = await startHappyShrimpLogin(region);
      setView(data);
      setAuthUrl(null);
      onStatusChange?.(data);
      window.dispatchEvent(new CustomEvent("nw-happyshrimp-updated"));
      pushToast("success", `HappyShrimp ${REGION_LABELS[region]} 登录成功！`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setErrorMsg(msg);
      pushToast("error", msg);
    } finally {
      setLoggingIn(false);
    }
  };

  const handleCancel = async () => {
    try {
      const { data } = await cancelHappyShrimpLogin(region);
      setView(data);
      setAuthUrl(null);
      onStatusChange?.(data);
    } catch { /* ignore */ }
  };

  const handleLogout = async (allDevices: boolean) => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const { data } = await logoutHappyShrimp(region, allDevices);
      setView(data);
      onStatusChange?.(data);
      window.dispatchEvent(new CustomEvent("nw-happyshrimp-updated"));
      pushToast("success", allDevices ? "已退出当前站点全部 CLI 会话并清空本地令牌" : "已退出 HappyShrimp 并清空本地令牌");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setErrorMsg(msg);
      pushToast("error", msg);
    } finally {
      setLoading(false);
    }
  };

  const copyAuthUrl = () => {
    if (!authUrl) return;
    void navigator.clipboard.writeText(authUrl);
    pushToast("success", "已复制官网授权链接，可粘贴到已登录目标账号的浏览器窗口打开");
  };

  const webOrigin = view?.webOrigin ?? (region === "global" ? "https://www.happyshrimp.ai" : "https://www.happyshrimp.cn");
  const isMember = Boolean(view?.limits?.cliGenerationAllowed);

  return (
    <div className={`rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] ${compact ? "p-2.5 space-y-2" : "p-3 space-y-2.5"} text-xs`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-semibold">
          <Music2 className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>HappyShrimp 官网账号（非官方接入 · 使用本人会员额度）</span>
        </div>
        <div className="flex items-center gap-1.5">
          <select
            aria-label="HappyShrimp 站点区域"
            value={region}
            disabled={loggingIn}
            onChange={(e) => handleSwitchRegion(e.target.value as HappyShrimpRegion)}
            className="ui-select py-0.5 text-[11px]"
          >
            <option value="cn">{REGION_LABELS.cn}</option>
            <option value="global">{REGION_LABELS.global}</option>
          </select>
          <button
            type="button"
            disabled={loading || loggingIn}
            onClick={() => void loadStatus(region, true)}
            className="ui-btn py-0.5 px-2 text-[11px]"
            title="刷新账号、会员等级与积分余额"
          >
            {loading ? <Loader2 className="w-3 h-3 animate-spin" /> : <RefreshCw className="w-3 h-3" />}
            <span>刷新</span>
          </button>
        </div>
      </div>

      {!compact && (
        <p className="m-0 text-[11px] leading-relaxed text-[var(--studio-text-muted)]">
          使用与官方 CLI 0.1.0 相同的系统浏览器 PKCE 回环授权流程，不依赖安装 CLI，不使用百炼 API Key，令牌仅保存在本机
          <strong> {view?.storageBackend || "系统安全存储"}</strong>。非官方客户端，可能随官网更新失效。
        </p>
      )}

      {view?.signedIn ? (
        <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1 font-semibold text-[var(--studio-text)]">
                <CheckCircle2 className="w-3.5 h-3.5 text-[var(--studio-success)]" />
                {view.profile?.nickname || view.profile?.id || "已登录"}
              </span>
              <span className={`ui-badge text-[10px] ${isMember ? "ui-badge--success" : ""}`}>
                会员：{view.limits?.tier ?? "查询中"}
              </span>
              <span className="ui-badge text-[10px]">
                积分：{typeof view.creditsBalance === "number" ? view.creditsBalance : "--"}
              </span>
              <span className="text-[10px] text-[var(--studio-text-muted)] inline-flex items-center gap-0.5">
                <ShieldCheck className="w-3 h-3" /> {view.storageBackend}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={loading}
                onClick={() => void handleLogout(false)}
                className="ui-btn py-0.5 px-2 text-[11px]"
              >
                <LogOut className="w-3 h-3" /> 退出登录
              </button>
              {!compact && (
                <button
                  type="button"
                  disabled={loading}
                  onClick={() => void handleLogout(true)}
                  className="ui-btn ui-btn--ghost py-0.5 px-2 text-[11px]"
                  title="吊销当前站点所有设备的 CLI 授权会话并清空本地令牌"
                >
                  全部设备退出
                </button>
              )}
            </div>
          </div>
          {view.notice && (
            <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--studio-warn)]">
              <span>{view.notice}</span>
              <a
                href={webOrigin}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1 underline text-[var(--studio-accent)]"
              >
                前往官网 <ExternalLink className="w-3 h-3" />
              </a>
            </div>
          )}
        </div>
      ) : (
        <div className="rounded-md border border-dashed border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 flex flex-wrap items-center justify-between gap-2">
          <div className="text-[11px] text-[var(--studio-text-secondary)]">
            {loggingIn ? (
              <span className="inline-flex items-center gap-1.5">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-[var(--studio-accent)]" />
                <span>请在系统浏览器中完成 HappyShrimp 登录授权（默认超时 180 秒）…</span>
              </span>
            ) : (
              <span>尚未登录 {REGION_LABELS[region]}，登录自己的官网账号即可报价与生成音乐。</span>
            )}
          </div>
          <div className="flex items-center gap-1.5">
            {loggingIn ? (
              <>
                {authUrl && (
                  <button type="button" onClick={copyAuthUrl} className="ui-btn py-1 px-2 text-[11px]">
                    <Copy className="w-3 h-3" /> 复制授权链接
                  </button>
                )}
                <button type="button" onClick={() => void handleCancel()} className="ui-btn py-1 px-2 text-[11px]">
                  <XCircle className="w-3 h-3" /> 取消登录
                </button>
              </>
            ) : (
              <>
                <a
                  href={webOrigin}
                  target="_blank"
                  rel="noreferrer"
                  className="ui-btn ui-btn--ghost py-1 px-2 text-[11px]"
                >
                  官网入口 <ExternalLink className="w-3 h-3" />
                </a>
                <button
                  type="button"
                  disabled={loading}
                  onClick={() => void handleLogin()}
                  className="ui-btn ui-btn--primary py-1 px-3 text-[11px]"
                >
                  <LogIn className="w-3.5 h-3.5" /> 登录 HappyShrimp
                </button>
              </>
            )}
          </div>
        </div>
      )}

      {errorMsg && (
        <div role="alert" className="flex items-start gap-1.5 text-[11px] text-[var(--studio-danger)]">
          <CircleAlert className="w-3.5 h-3.5 shrink-0 mt-0.5" />
          <span className="break-words">{errorMsg}</span>
        </div>
      )}
    </div>
  );
};
