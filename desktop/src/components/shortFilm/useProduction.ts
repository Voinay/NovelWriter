/** 制作工作区串行处理请求。异步返回必须匹配当前项目、请求编号和版本时间。 */
import { useCallback, useEffect, useRef, useState } from "react";
import { filmProduction as api, type DeliveryReceipt } from "../../services/filmProductionService";
import type {FilmProductionState} from "../../types/filmProduction";

export type StudioPage = "script" | "import" | "storyboard" | "delivery";
export type Submit = (job: () => ReturnType<typeof api.read>, label: string, target?: StudioPage) => Promise<boolean>;
type Result = FilmProductionState | DeliveryReceipt;

export function useProduction(slug:string, anchor:string, go:(target: StudioPage) => void) {
  const [state, set] = useState<FilmProductionState>();
  const [receipt, show] = useState<DeliveryReceipt>();
  const [error, explain] = useState("");
  const [busy, wait] = useState("");
  const token = useRef(0);
  const stamp = useRef(0);
  const lock = useRef(false);
  const submit = useCallback(async (
    job: () => Promise<{data: Result; timestamp:number}>, label: string, target?: StudioPage,
  ) => {
    if (lock.current) return false;
    const ticket = ++token.current;
    lock.current = true;
    wait(label);
    explain("");
    try {
      const {data, timestamp} = await job();
      if (ticket !== token.current) return false;
      if (data.slug !== slug || timestamp < stamp.current) throw new Error("作品已切换或结果已过期，请刷新。");
      stamp.current = timestamp;
      if ("outputDir" in data) show(data);
      else {
        set(data);
        show(undefined);
        if (target && !data.lastBranchRev) go(target);
      }
      return true;
    } catch (e) {
      if (ticket === token.current) explain(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      if (ticket === token.current) {
        lock.current = false;
        wait("");
      }
    }
  }, [go,slug]);
  useEffect(() => {
    const seq = token;
    if (anchor) void submit(() => api.read(slug), "…");
    return () => { ++seq.current; lock.current = false; };
  }, [anchor, slug, submit]);
  return {state, receipt, error, busy, submit};
}
