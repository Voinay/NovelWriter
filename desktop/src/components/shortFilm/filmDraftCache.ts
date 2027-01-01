/** 短片暂存按作品、委托、稿件与编辑会话隔离。过期副本只能取回文字，绝不重放写入参数。 */
export interface DraftKey {
  slug: string;
  commission: number;
  batch: string;
  candidate: string;
  baseline: string;
}

export interface DraftSnapshot {
  key: string;
  baseline: string;
  value: string;
  savedAt: number;
}

function prefix(d: DraftKey) {
  return "nw-short-film-draft-v1:" + [d.slug, d.commission, d.batch, d.candidate, ""].map(String).map(encodeURIComponent).join("|");
}

/** 其他会话的缓存只提供恢复副本，不随本次编辑或取消一同清除。 */
export function belongsToEditor(item: DraftSnapshot | null, d: DraftKey, session: string) {
  return item?.key === prefix(d) + session && item.baseline === d.baseline;
}

export function saveDraft(d: DraftKey, session: string, value: string): DraftSnapshot | null {
  try {
    const key = prefix(d) + session;
    const item = { key, baseline: d.baseline, value, savedAt: Date.now() };
    const previous = window.localStorage.getItem(key);
    if (previous && JSON.parse(previous).baseline !== d.baseline) return null;
    window.localStorage.setItem(key, JSON.stringify(item));
    return item;
  } catch { return null; }
}

export function readDraft(d: DraftKey, session: string): DraftSnapshot | null {
  try {
    const store = window.localStorage;
    const base = prefix(d);
    let recent: DraftSnapshot | null = null;
    for (let i = 0; i < store.length; i++) {
      const key = store.key(i);
      if (!key || !key.startsWith(base)) continue;
      try {
        const v = JSON.parse(store.getItem(key) ?? "null");
        if (v?.key !== key || typeof v.value !== "string" || typeof v.baseline !== "string" || !Number.isFinite(v.savedAt)) continue;
        if (key === base + session) return v;
        if (!recent || v.savedAt > recent.savedAt) recent = v;
      } catch { continue; }
    }
    return recent;
  } catch { return null; }
}

/** 比较暂存内容后再清除，防止其他会话的后续更新丢失。 */
export function forgetDraft(item: DraftSnapshot | null) {
  if (!item) return;
  try {
    const actual = window.localStorage.getItem(item.key);
    if (actual === JSON.stringify(item)) window.localStorage.removeItem(item.key);
  } catch { /* 不可用时由编辑区提示。 */ }
}
