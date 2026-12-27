/** 模型中心的账号选择区。登录与用于写作是两个独立动作，停用账号不会激活 API。 */
import { useState, type ReactNode } from "react";
import { Bot, Check, CircleAlert, LoaderCircle, LogIn, RefreshCw, Sparkles } from "lucide-react";

import type { WritingProvider } from "../../services/writingAccountService";
import { useWritingAccounts } from "./useWritingAccounts";

const providers = {
  chatgpt: {
    name: "ChatGPT",
    program: "Codex App Server",
    login: "登录 ChatGPT",
    hint: "使用独立授权，写作内容发送至 OpenAI。",
    icon: Bot,
  },
  google: {
    name: "Google",
    program: "Antigravity ACP",
    login: "连接 Google",
    hint: "与本机 agy 共享登录，写作内容发送至 Google。",
    icon: Sparkles,
  },
} as const;

type Controls = ReturnType<typeof useWritingAccounts>;

function AccountCard({ provider, controls }: { provider: WritingProvider; controls: Controls }) {
  const { view, busy, errors, run } = controls;
  const info = providers[provider];
  const Icon = info.icon;
  const [draft, setDraft] = useState("");
  if (!view) return null;
  const card = view[provider];
  const selected = view.active?.provider === provider ? view.active.model : "";
  const operation = busy[provider];
  const pending = card.pending || operation === "connect" || operation === "reauthorize" || operation === "refresh";
  const unavailable = selected && card.connected && !card.models.some((item) => item.id === selected);
  const candidate = [draft, selected].find((id) => card.models.some((m) => m.id === id)) ?? card.models[0]?.id;
  const status = pending ? "连接中" : card.connected ? "已连接" : card.linked ? "待重连" : "未连接";
  const disabled = Boolean(operation || busy.panel || busy.google === "select" || busy.chatgpt === "select");

  return (
    <div
      role="group"
      aria-label={info.name}
      className={`flex min-w-0 flex-col gap-3 rounded-lg border p-3.5 ${
        selected ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]" : "border-[var(--studio-border)]"
      }`}
    >
      <div className="flex items-center gap-2">
        <Icon aria-hidden="true" className="h-5 w-5 shrink-0 text-[var(--studio-accent)]" />
        <div className="min-w-0 flex-1">
          <h4 className="text-sm font-semibold">{info.name}</h4>
          <p className="text-[11px] text-[var(--studio-text-secondary)]">{info.program}</p>
        </div>
        <span role="status" className={`ui-badge ${card.connected && !pending ? "ui-badge--success" : ""}`}>{status}</span>
      </div>
      <p className="text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)]">{info.hint}</p>
      {errors[provider] && <p role="alert" className="text-[var(--studio-danger)]">{errors[provider]}</p>}
      {unavailable && <p role="alert" className="text-[var(--studio-warn)]">原模型已不可用，请另选模型并应用。</p>}
      <div className="mt-auto space-y-2">
        {pending ? (
          <div className="flex flex-wrap items-center justify-between gap-2" role="status">
            <span className="inline-flex items-center gap-1">
              <LoaderCircle aria-hidden="true" className="size-3.5 motion-safe:animate-spin" />
              {operation === "refresh" ? "正在刷新模型…" : "请在浏览器中授权…"}
            </span>
            <button type="button" className="ui-btn text-xs" disabled={operation === "cancel"}
              onClick={() => void run({ action: "cancel", provider })}>
              {operation === "refresh" ? "取消刷新" : "取消登录"}
            </button>
          </div>
        ) : (
          <>
            {card.connected && (
              <div className="flex items-center gap-2">
                <select aria-label={info.name + " 写作模型"} className="ui-select min-w-0 flex-1 text-xs"
                  value={candidate} disabled={disabled} onChange={(event) => setDraft(event.target.value)}>
                  {card.models.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
                </select>
                <button type="button" className="ui-btn ui-btn--primary shrink-0 text-xs"
                  disabled={disabled || !candidate || selected === candidate}
                  onClick={() => void run({ action: "select", provider, model: candidate })}>
                  {selected === candidate ? <><Check aria-hidden="true" className="size-3" /> 已应用</> : "用于写作"}
                </button>
              </div>
            )}
            <div className="flex flex-wrap items-center gap-2">
              {!card.connected && (
                <button type="button" className="ui-btn ui-btn--primary text-xs" disabled={disabled}
                  onClick={() => void run({ action: "connect", provider })}>
                  <LogIn className="size-3.5" aria-hidden="true" />{info.login}
                </button>
              )}
              {card.connected && (
                <button type="button" className="ui-btn text-[11px]" disabled={disabled}
                  onClick={() => void run({ action: "refresh", provider })}>
                  <RefreshCw className="size-3" aria-hidden="true" /> 刷新模型
                </button>
              )}
              {(card.connected || card.linked) && (
                <>
                  <button type="button" className="ui-btn ui-btn--ghost text-[11px]" disabled={disabled}
                    onClick={() => void run({ action: "reauthorize", provider })}>重新授权</button>
                  <button type="button" className="ui-btn ui-btn--ghost text-[11px]" disabled={disabled}
                    title="仅停用 NovelWriter 中的连接，保留官方程序登录"
                    onClick={() => { setDraft(""); void run({ action: "disconnect", provider }); }}>断开连接</button>
                </>
              )}
            </div>
          </>
        )}
      </div>
    </div>
  );
}

export function WritingAccounts({ children }: { children: ReactNode }) {
  const controls = useWritingAccounts();
  const { view, busy, errors, run } = controls;
  const choice = view?.active;
  const card = choice && view?.[choice.provider];
  const currentModel = card?.models.find((m) => m.id === choice?.model)?.name ?? choice?.model;
  const suffix = !choice || !card || card.connected ? "" : busy[choice.provider] ? " · 检查中" : card.linked ? " · 待重连" : " · 已断开";
  return (
    <div className="space-y-4 text-xs">
      <section aria-label="账号写作" className={choice ? "space-y-3" : "space-y-3 border-b border-[var(--studio-border)] pb-4"}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 role="status" className="min-w-0 break-words text-[13px] font-semibold">
            {choice ? `当前写作模型 · ${providers[choice.provider].name} · ${currentModel}${suffix}`
              : view ? "当前使用 API 配置" : busy.panel ? "正在读取写作设置…" : "写作账号"}
          </h3>
          {choice && (
            <button type="button" className="ui-btn text-xs" disabled={Boolean(busy.panel || busy.google || busy.chatgpt)}
              onClick={() => void run({ action: "useApi" })}>切回 API 配置</button>
          )}
        </div>
        {errors.panel && (
          <div role="alert" className="flex items-center gap-2 text-[var(--studio-danger)]">
            <CircleAlert className="size-4 shrink-0" aria-hidden="true" />{errors.panel}
            <button type="button" className="ui-btn text-xs" onClick={() => void run({ action: "status" })}>重试</button>
          </div>
        )}
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <AccountCard provider="chatgpt" controls={controls} />
          <AccountCard provider="google" controls={controls} />
        </div>
        <div className="space-y-1 text-[11.5px] leading-relaxed text-[var(--studio-text-secondary)]">
          <p>{choice && !card?.linked && !card?.connected ? "请重新连接账号或手动切回 API。"
            : "选择「用于写作」后，正文、推理、快速处理和资产审校共用该模型，独立概率评分暂停。"}</p>
          <p>账号用量受套餐限制，失败时不会自动改用 API Key。断开仅影响本软件。</p>
        </div>
      </section>
      <div hidden={Boolean(choice)}>{children}</div>
    </div>
  );
}
