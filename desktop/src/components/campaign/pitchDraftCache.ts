/**
 * pitchDraftCache.ts —— 按项目、Brief 版本、批次、候选 ID 与编辑会话 ID 隔离暂存未保存草稿。
 *
 * 同基线多窗口各自持有独立 `sessionId`：单窗口还原原文只清除自身会话缓存，绝不误删另一窗口的草稿。
 */

export interface CachedPitchDraft {
  sessionId: string;
  slug: string;
  briefRev: number;
  batchId: string;
  pitchId: string;
  baseRev: number | null;
  baseSha: string | null;
  storyDraft: string;
  promoCopy: string;
  savedAt: number;
}

const KEY_PREFIX = "nw-pitch-draft-v2:";
const SESSION_STORAGE_KEY = "nw-pitch-editor-session-id";

function makeKey(slug: string, briefRev: number, batchId: string, pitchId: string, sessionId: string): string {
  return `${KEY_PREFIX}${slug}|${briefRev}|${batchId}|${pitchId}|${sessionId}`;
}

/** 获取当前标签页/窗口稳定的编辑会话 ID（同窗口切台不变，多窗口天然隔离）。 */
export function getEditorSessionId(): string {
  if (typeof window === "undefined") return "sess-default";
  try {
    const existing = window.sessionStorage?.getItem(SESSION_STORAGE_KEY);
    if (existing) return existing;
    const created = `sess-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
    window.sessionStorage?.setItem(SESSION_STORAGE_KEY, created);
    return created;
  } catch {
    return `sess-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  }
}

/** 按会话写入本地草稿缓存，明确返回是否写入成功（失败时绝不向用户承诺可安全离开）。 */
export function savePitchDraftCache(entry: CachedPitchDraft): boolean {
  if (typeof window === "undefined" || !window.localStorage) return false;
  try {
    window.localStorage.setItem(
      makeKey(entry.slug, entry.briefRev, entry.batchId, entry.pitchId, entry.sessionId),
      JSON.stringify(entry),
    );
    return true;
  } catch {
    return false;
  }
}

/** 仅清除指定编辑会话的草稿缓存，绝不影响同基线其他窗口的暂存条目。 */
export function clearPitchDraftCache(
  slug: string,
  briefRev: number,
  batchId: string,
  pitchId: string,
  sessionId: string,
): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.removeItem(makeKey(slug, briefRev, batchId, pitchId, sessionId));
  } catch {
    // 忽略存储异常
  }
}

/** 仅当指定编辑会话的缓存条目仍匹配当前基线（baseRev 与 baseSha）时清除。 */
export function clearPitchDraftCacheIfMatching(
  slug: string,
  briefRev: number,
  batchId: string,
  pitchId: string,
  sessionId: string,
  baseRev: number | null,
  baseSha: string | null,
): boolean {
  if (typeof window === "undefined" || !window.localStorage) return false;
  const key = makeKey(slug, briefRev, batchId, pitchId, sessionId);
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return false;
    const parsed = JSON.parse(raw) as CachedPitchDraft;
    if (parsed.sessionId === sessionId && parsed.baseRev === baseRev && parsed.baseSha === baseSha) {
      window.localStorage.removeItem(key);
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

/** 查找当前项目与批次的未保存草稿：优先匹配本会话，重开应用新会话时回退恢复最近一条。 */
export function findPitchDraftCache(
  slug: string,
  briefRev: number,
  batchId: string,
  pitchIds: string[],
  preferredSessionId?: string,
): CachedPitchDraft | null {
  if (typeof window === "undefined" || !window.localStorage) return null;
  const idSet = new Set(pitchIds);
  const scanPrefix = `${KEY_PREFIX}${slug}|${briefRev}|${batchId}|`;
  let ownLatest: CachedPitchDraft | null = null;
  let anyLatest: CachedPitchDraft | null = null;
  try {
    for (let i = 0; i < window.localStorage.length; i += 1) {
      const k = window.localStorage.key(i);
      if (!k || !k.startsWith(scanPrefix)) continue;
      const raw = window.localStorage.getItem(k);
      if (!raw) continue;
      const parsed = JSON.parse(raw) as CachedPitchDraft;
      if (!parsed || parsed.slug !== slug || parsed.briefRev !== briefRev || !idSet.has(parsed.pitchId)) continue;
      if (preferredSessionId && parsed.sessionId === preferredSessionId) {
        if (!ownLatest || parsed.savedAt > ownLatest.savedAt) ownLatest = parsed;
      }
      if (!anyLatest || parsed.savedAt > anyLatest.savedAt) anyLatest = parsed;
    }
  } catch {
    return null;
  }
  return ownLatest ?? anyLatest;
}
