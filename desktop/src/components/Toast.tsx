/**
 * Toast.tsx —— 右下角悬浮任务进度横幅与非阻塞操作反馈队列。
 */

import React from "react";

import { AlertCircle, CheckCircle2, Info, Loader2, X } from "lucide-react";

import { useStudioStore } from "../store/useStudioStore";

export const ToastLayer: React.FC = () => {
  const toasts = useStudioStore((s) => s.toasts);
  const dismissToast = useStudioStore((s) => s.dismissToast);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const progressEvent = useStudioStore((s) => s.progressEvent);

  if (toasts.length === 0 && !busyLabel && !progressEvent) {
    return null;
  }

  return (
    <div className="fixed bottom-4 right-4 z-[80] flex flex-col gap-2 max-w-sm w-full pointer-events-none">
      {(busyLabel || progressEvent) && (
        <div className="ui-card p-3 shadow-lg pointer-events-auto flex items-center gap-2.5 border-[var(--studio-accent)]">
          <Loader2 className="w-4 h-4 animate-spin text-[var(--studio-accent)] shrink-0" />
          <div className="min-w-0 flex-1">
            <div className="text-xs font-semibold truncate">
              {progressEvent?.message ?? busyLabel}
            </div>
            {progressEvent && (
              <div className="text-[11px] text-[var(--studio-text-muted)]">
                阶段 {progressEvent.stage} · {progressEvent.percent}%
              </div>
            )}
          </div>
        </div>
      )}

      {toasts.map((item) => {
        const Icon =
          item.tone === "success"
            ? CheckCircle2
            : item.tone === "error"
              ? AlertCircle
              : Info;
        const badgeClass =
          item.tone === "success"
            ? "text-[var(--studio-success)]"
            : item.tone === "error"
              ? "text-[var(--studio-danger)]"
              : "text-[var(--studio-accent)]";

        return (
          <div
            key={item.id}
            className="ui-card p-3 shadow-md pointer-events-auto flex items-start gap-2.5"
          >
            <Icon className={`w-4 h-4 mt-0.5 shrink-0 ${badgeClass}`} />
            <p className="m-0 text-xs leading-relaxed flex-1 break-words">{item.message}</p>
            <button
              type="button"
              onClick={() => dismissToast(item.id)}
              className="ui-btn--ghost p-0.5 rounded border-0 cursor-pointer"
              aria-label="关闭通知"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
};
