/** 短片交付只读预检。切换版本、模型或素材后立即作废旧清单，不进入转写和发布。 */
import { useEffect, useRef, useState } from "react";
import {
  filmProduction, type DeliveryInput, type DeliveryPreview,
} from "../../services/filmProductionService";
import { useStudioStore } from "../../store/useStudioStore";

type Result = { request: DeliveryInput; attempt: number; plan?: DeliveryPreview; error?: string };

export function useFilmPreflight(request: DeliveryInput, enabled: boolean) {
  const [result, setResult] = useState<Result>();
  const stamp = useRef(0);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    const timer = window.setTimeout(() => {
      void filmProduction.preflight(request).then(({ data, timestamp }) => {
        if (!active) return;
        if (timestamp < stamp.current) {
          const en = useStudioStore.getState().uiLang === "en";
          throw new Error(en ? "Preflight result is stale; please review again." : "预检结果已过期，请重新核对。");
        }
        stamp.current = timestamp;
        setResult({ request, attempt, plan: data });
      }).catch((e: unknown) => {
        if (active) setResult({ request, attempt, error: e instanceof Error ? e.message : String(e) });
      });
    }, 150);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [request, enabled, attempt]);
  const current = enabled && result?.request === request && result.attempt === attempt ? result : undefined;
  return { plan: current?.plan, error: current?.error, refresh: () => retry(n => n + 1) };
}
