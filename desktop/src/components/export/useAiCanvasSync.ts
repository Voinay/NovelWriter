/** 导出中心的本机关联查找与应答等待。原生层负责授权、排队和作品验证。 */
import { useEffect, useRef, useState } from "react";
import {
  getAiCanvasSyncReceipt,
  getAiCanvasSyncTarget,
  launchAiCanvas,
  syncToAiCanvas,
} from "../../services/studioService";
import type { AiCanvasExportOptions } from "../../types";
import type { AiCanvasSyncReceipt, AiCanvasSyncTarget } from "../../types/novel";

interface Delivery {
  requestId: string;
  receipt: AiCanvasSyncReceipt | null;
}

const isPending = (receipt: AiCanvasSyncReceipt | null) => !receipt || receipt.status === "needsReview";

export function useAiCanvasSync(slug: string | undefined) {
  const [link, setLink] = useState<{ slug: string; target: AiCanvasSyncTarget | null }>();
  const [deliveries, setDeliveries] = useState<Record<string, Delivery>>({});
  const [submitting, setSubmitting] = useState(false);
  const busy = useRef(false);
  const target = link?.slug === slug ? link?.target : null;
  const storageKey = target ? `novelwriter:ai-canvas-sync:v1:${target.lineageId}:${target.projectId}` : undefined;
  const current = storageKey ? deliveries[storageKey] : undefined;
  const requestId = current?.requestId;

  useEffect(() => {
    if (!slug) return;
    let attempt = 0;
    const refresh = async () => {
      const currentAttempt = ++attempt;
      const result = await getAiCanvasSyncTarget(slug).catch(() => null);
      if (currentAttempt === attempt) setLink({ slug, target: result?.data ?? null });
    };
    void refresh();
    window.addEventListener("focus", refresh);
    return () => {
      attempt++;
      window.removeEventListener("focus", refresh);
    };
  }, [slug]);

  useEffect(() => {
    if (!storageKey) return;
    try {
      const remembered = window.localStorage.getItem(storageKey);
      if (remembered && /^[0-9a-f]{64}$/.test(remembered)) {
        setDeliveries((previous) => previous[storageKey]?.requestId === remembered ? previous : {
          ...previous, [storageKey]: { requestId: remembered, receipt: null },
        });
      }
    } catch {
      // Storage is only a convenience for restoring the previous status.
    }
  }, [storageKey]);

  useEffect(() => {
    if (!storageKey || !requestId) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      const result = await getAiCanvasSyncReceipt(requestId).catch(() => null);
      if (stopped) return;
      const receipt = result?.data ?? null;
      if (receipt?.requestId === requestId) {
        setDeliveries((previous) => previous[storageKey]?.requestId === requestId ? {
          ...previous, [storageKey]: { requestId, receipt },
        } : previous);
      }
      if (isPending(receipt)) timer = setTimeout(poll, 1500);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [storageKey, requestId]);

  async function start(options: AiCanvasExportOptions) {
    if (!slug || !target || !storageKey || busy.current || current && isPending(current.receipt)) return;
    busy.current = true;
    setSubmitting(true);
    try {
      const { data } = await syncToAiCanvas(slug, options, target);
      setDeliveries((previous) => ({ ...previous, [storageKey]: { requestId: data.requestId, receipt: null } }));
      try { window.localStorage.setItem(storageKey, data.requestId); }
      catch { /* The native receipt remains available for the open panel. */ }
      void launchAiCanvas().catch(() => undefined);
    } finally {
      busy.current = false;
      setSubmitting(false);
    }
  }

  return { target, delivery: current, pending: !!current && isPending(current.receipt), submitting, start };
}
