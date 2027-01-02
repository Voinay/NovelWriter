/**
 * unsavedGuard.ts —— 跨工作台切换、切换制作来源、切作品与关闭窗口的统一异步未保存编辑守卫。
 *
 * 关键不变量：
 * 1. 按编辑器实例 ID 注册守卫，旧组件卸载时只能注销自己的记录，绝不会误清新组件守卫；
 * 2. 提供应用内 `<dialog>` 异步确认（兼容禁用 `window.confirm` 的桌面 WebView），并防重入穿透；
 * 3. 诚实区分「本地草稿已暂存」与「暂存失败/无本地缓存，离开将丢失修改」。
 */

interface GuardEntry {
  reason: string;
  cachedSafely: boolean;
}

const guards = new Map<string, GuardEntry>();
const LEGACY_KEY = "__legacy_default__";
let pendingConfirm: Promise<boolean> | null = null;

/** 按实例 ID 注册未保存编辑守卫。 */
export function registerUnsavedGuard(id: string, reason: string | null, cachedSafely = false): void {
  const clean = reason?.trim() ?? "";
  if (!clean) {
    guards.delete(id);
    return;
  }
  guards.set(id, { reason: clean, cachedSafely });
}

/** 按实例 ID 注销未保存编辑守卫。 */
export function unregisterUnsavedGuard(id: string): void {
  guards.delete(id);
}

/** 兼容旧调用：写入或清除默认槽位的未保存编辑状态。 */
export function setUnsavedEditGuard(reason: string | null, cachedSafely = false): void {
  registerUnsavedGuard(LEGACY_KEY, reason, cachedSafely);
}

/** 读取当前任一活跃的未保存编辑守卫原因。 */
export function getUnsavedEditGuard(): string | null {
  const first = guards.values().next().value as GuardEntry | undefined;
  return first?.reason ?? null;
}

/** 清除全部未保存编辑守卫（仅在确认离开或彻底重置时使用）。 */
export function clearAllUnsavedGuards(): void {
  guards.clear();
}

function summarizeGuards(targetLabel: string, en: boolean): string | null {
  if (guards.size === 0) return null;
  const entries = [...guards.values()];
  const reasons = entries.map((e) => e.reason).join(en ? "; " : "；");
  const allSafe = entries.every((e) => e.cachedSafely);
  if (en) {
    return allSafe
      ? `${reasons}. ${targetLabel} will keep your local draft (without approving or saving to disk). Leave this editor?`
      : `${reasons}. Leaving to ${targetLabel} will discard unsaved edits. Continue?`;
  }
  return allSafe
    ? `${reasons}。现在${targetLabel}将保留本地暂存草稿（不会自动批准或落盘），确定离开当前编辑区？`
    : `${reasons}。⚠️ 当前修改尚未落盘，现在${targetLabel}将丢失未保存修改，确定放弃并离开？`;
}

function openInAppDialog(message: string, en: boolean): Promise<boolean> {
  if (typeof document === "undefined") return Promise.resolve(true);
  return new Promise((resolve) => {
    const dialog = document.createElement("dialog");
    dialog.className = "ui-card m-auto p-5 max-w-sm text-sm shadow-xl";
    dialog.style.color = "var(--studio-text)";
    dialog.style.backgroundColor = "var(--studio-bg)";
    dialog.style.width = "min(90vw, 26rem)";
    dialog.setAttribute("aria-label", en ? "Confirm navigation" : "请确认离开");
    const content = document.createElement("p");
    content.textContent = message;
    content.className = "leading-6 whitespace-pre-wrap break-words";
    const actions = document.createElement("div");
    actions.className = "flex justify-end gap-3 mt-5";
    const addBtn = (label: string, accept: boolean) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = accept ? "ui-btn ui-btn--primary" : "ui-btn";
      btn.textContent = label;
      btn.onclick = () => dialog.close(accept ? "ok" : "cancel");
      actions.append(btn);
    };
    addBtn(en ? "Stay" : "留在当前页", false);
    addBtn(en ? "Leave" : "确认离开", true);
    dialog.append(content, actions);
    dialog.onclose = () => {
      dialog.remove();
      resolve(dialog.returnValue === "ok");
    };
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** 统一异步离开确认（应用内模态框，防确认期间新导航穿透）。 */
export async function confirmLeaveUnsavedAsync(targetLabel: string, uiLang: "zh" | "en" = "zh"): Promise<boolean> {
  if (pendingConfirm) return false;
  const msg = summarizeGuards(targetLabel, uiLang === "en");
  if (!msg) return true;
  pendingConfirm = openInAppDialog(msg, uiLang === "en");
  try {
    return await pendingConfirm;
  } finally {
    pendingConfirm = null;
  }
}

/** 兼容旧同步路径（例如 beforeunload 或尚未异步化的事件）。 */
export function confirmLeaveUnsaved(targetLabel: string): boolean {
  const msg = summarizeGuards(targetLabel, false);
  if (!msg) return true;
  if (typeof window === "undefined" || typeof window.confirm !== "function") return true;
  return window.confirm(msg);
}
