/**
 * RuntimeLogDrawer.tsx —— 底部可折叠「实时运行日志」面板（展示模型调用链、流式字数、重试报错原因与历史日志）。
 */

import React, { useEffect, useMemo, useRef, useState } from "react";

import { ChevronDown, ChevronUp, Copy, RefreshCw, Terminal, Trash2, X } from "lucide-react";

import { clearRuntimeLogs, readRuntimeLogs } from "../../services/modelRegistryService";
import { useStudioStore } from "../../store/useStudioStore";

const LEVEL_STYLES: Record<string, string> = {
  error: "text-rose-500 font-semibold",
  warn: "text-amber-500 font-semibold",
  success: "text-emerald-600 dark:text-emerald-400 font-semibold",
  info: "text-[var(--studio-text-secondary)]",
};

const LEVEL_TAG: Record<string, string> = {
  error: "ERR",
  warn: "WARN",
  success: "OK",
  info: "INFO",
};

export const RuntimeLogDrawer: React.FC = () => {
  const open = useStudioStore((s) => s.logDrawerOpen);
  const setOpen = useStudioStore((s) => s.setLogDrawerOpen);
  const logs = useStudioStore((s) => s.runtimeLogs);
  const setRuntimeLogs = useStudioStore((s) => s.setRuntimeLogs);
  const clearRuntimeLogsState = useStudioStore((s) => s.clearRuntimeLogsState);
  const progressEvent = useStudioStore((s) => s.progressEvent);
  const slug = useStudioStore((s) => s.activeDetail?.overview.slug ?? "");
  const pushToast = useStudioStore((s) => s.pushToast);

  const [alertsOnly, setAlertsOnly] = useState(false);
  const [tall, setTall] = useState(false);
  const [loading, setLoading] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const loadHistory = async (targetSlug: string) => {
    if (!targetSlug) return;
    setLoading(true);
    try {
      const { data } = await readRuntimeLogs(targetSlug, 200);
      setRuntimeLogs(data ?? []);
    } catch {
      // ignore if no log file yet
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (open && slug && logs.length === 0) {
      void loadHistory(slug);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, slug]);

  const visibleLogs = useMemo(
    () => (alertsOnly ? logs.filter((l) => l.level === "error" || l.level === "warn") : logs),
    [logs, alertsOnly],
  );

  useEffect(() => {
    if (!open || !scrollRef.current) return;
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [open, visibleLogs.length]);

  if (!open) return null;

  const handleCopy = async () => {
    const text = visibleLogs
      .map((l) => `[${l.ts}] [${LEVEL_TAG[l.level] ?? l.level}] [${l.stage}] ${l.message}`)
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      pushToast("success", `已复制 ${visibleLogs.length} 条运行日志`);
    } catch {
      pushToast("error", "复制失败，请手动选中复制");
    }
  };

  const handleClear = async () => {
    clearRuntimeLogsState();
    if (slug) {
      try {
        await clearRuntimeLogs(slug);
      } catch {
        // ignore
      }
    }
  };

  return (
    <section
      className={`shrink-0 border-t border-[var(--studio-border)] bg-[var(--studio-surface)] flex flex-col text-xs ${
        tall ? "h-96" : "h-56"
      }`}
    >
      <div className="px-3 py-1.5 border-b border-[var(--studio-border)] bg-[var(--studio-elevated)] flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <Terminal className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
          <span className="font-bold text-[11.5px]">实时运行日志</span>
          <span className="ui-badge text-[10px]">{visibleLogs.length} 条</span>
          {progressEvent && (
            <span className="text-[11px] text-[var(--studio-accent)] truncate max-w-[420px]">
              · {progressEvent.message}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <label className="inline-flex items-center gap-1 text-[11px] text-[var(--studio-text-muted)] cursor-pointer mr-1">
            <input type="checkbox" checked={alertsOnly} onChange={(e) => setAlertsOnly(e.target.checked)} />
            <span>仅告警/报错</span>
          </label>
          {slug && (
            <button
              type="button"
              disabled={loading}
              onClick={() => void loadHistory(slug)}
              className="ui-btn py-0.5 px-2 text-[11px]"
              title="从项目 logs/runtime.log 刷新历史日志"
            >
              <RefreshCw className={`w-3 h-3 ${loading ? "animate-spin" : ""}`} /> 刷新
            </button>
          )}
          <button type="button" onClick={() => void handleCopy()} className="ui-btn py-0.5 px-2 text-[11px]">
            <Copy className="w-3 h-3" /> 复制
          </button>
          <button type="button" onClick={() => void handleClear()} className="ui-btn py-0.5 px-2 text-[11px]">
            <Trash2 className="w-3 h-3" /> 清空
          </button>
          <button
            type="button"
            onClick={() => setTall((v) => !v)}
            className="ui-btn ui-btn--ghost p-1"
            title={tall ? "恢复默认高度" : "展开更高日志视图"}
          >
            {tall ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronUp className="w-3.5 h-3.5" />}
          </button>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn ui-btn--ghost p-1" title="收起日志面板">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <div ref={scrollRef} className="flex-1 overflow-y-auto px-3 py-2 font-mono text-[11px] space-y-1 select-text">
        {visibleLogs.length === 0 ? (
          <div className="text-[var(--studio-text-muted)] py-6 text-center font-sans">
            暂无运行日志。发起正文生成、分镜编译或提示词适配后，这里会实时显示模型调用链、流式输出字数与每次重试的具体原因。
          </div>
        ) : (
          visibleLogs.map((l, i) => (
            <div key={`${l.ts}-${i}`} className="flex items-start gap-2 leading-relaxed">
              <span className="text-[var(--studio-text-muted)] shrink-0">[{l.ts}]</span>
              <span className={`w-10 shrink-0 ${LEVEL_STYLES[l.level] ?? LEVEL_STYLES.info}`}>
                {LEVEL_TAG[l.level] ?? l.level.toUpperCase()}
              </span>
              <span className="text-[var(--studio-text-muted)] shrink-0">[{l.stage}]</span>
              <span className={`break-all ${LEVEL_STYLES[l.level] ?? LEVEL_STYLES.info}`}>{l.message}</span>
            </div>
          ))
        )}
      </div>
    </section>
  );
};
