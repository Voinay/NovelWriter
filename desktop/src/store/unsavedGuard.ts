/**
 * unsavedGuard.ts —— 跨工作台切换、切换作品与关闭窗口的轻量未保存编辑守卫。
 *
 * 诚实区分「本地草稿已暂存」与「暂存失败，离开将直接丢失修改」两种状态。
 */

let activeReason: string | null = null;
let draftCachedSafely = false;

/** 注册或清除当前页面上的未保存编辑状态描述及本地草稿是否成功暂存。 */
export function setUnsavedEditGuard(reason: string | null, cachedSafely = false): void {
  activeReason = reason && reason.trim() ? reason.trim() : null;
  draftCachedSafely = Boolean(activeReason && cachedSafely);
}

/** 读取当前是否存在未保存编辑守卫。 */
export function getUnsavedEditGuard(): string | null {
  return activeReason;
}

/** 切换工作台或作品前确认；缓存写入失败时绝不承诺可安全离开。 */
export function confirmLeaveUnsaved(targetLabel: string): boolean {
  if (!activeReason) return true;
  if (typeof window === "undefined" || typeof window.confirm !== "function") return true;
  const detail = draftCachedSafely
    ? `现在${targetLabel}将保留本地暂存草稿（不会自动批准或落盘），确定离开当前编辑区？`
    : `⚠️ 本地草稿暂存失败，现在${targetLabel}将丢失未保存修改，确定放弃修改并离开？`;
  return window.confirm(`${activeReason}。${detail}`);
}
