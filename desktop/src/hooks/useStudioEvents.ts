/**
 * useStudioEvents.ts —— 根级生命周期订阅 Hook（Tauri 进度事件 + 深浅主题 DOM 同步）。
 *
 * 仅由 `App.tsx` 挂载一次，组件卸载时自动清理原生事件监听。
 */

import { useEffect } from "react";

import { listen } from "@tauri-apps/api/event";

import { isTauriEnv } from "../services/ipcService";
import { useStudioStore } from "../store/useStudioStore";

import type { StudioLogEvent, StudioProgressEvent } from "../types";

export function useStudioEvents(): void {
  const theme = useStudioStore((s) => s.theme);
  const bootstrapStudio = useStudioStore((s) => s.bootstrapStudio);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const appendRuntimeLog = useStudioStore((s) => s.appendRuntimeLog);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  useEffect(() => {
    void bootstrapStudio();
  }, [bootstrapStudio]);

  useEffect(() => {
    const onFocus = () => {
      if (!useStudioStore.getState().busyLabel) {
        void refreshProjects();
      }
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refreshProjects]);

  useEffect(() => {
    if (!isTauriEnv()) return;
    let disposed = false;
    let unlistenProgress: (() => void) | undefined;
    let unlistenLog: (() => void) | undefined;

    void listen<StudioProgressEvent>("studio-progress", (ev) => {
      if (disposed) return;
      if (ev.payload.stage === "idle") {
        setProgressEvent(null);
      } else {
        setProgressEvent(ev.payload);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlistenProgress = fn;
    });

    void listen<StudioLogEvent>("studio-log", (ev) => {
      if (disposed) return;
      appendRuntimeLog(ev.payload);
    }).then((fn) => {
      if (disposed) fn();
      else unlistenLog = fn;
    });

    return () => {
      disposed = true;
      unlistenProgress?.();
      unlistenLog?.();
    };
  }, [setProgressEvent, appendRuntimeLog]);
}
