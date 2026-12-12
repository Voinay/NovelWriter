/** 每次读取得到独立的回包检查器。切换作用域或卸载时，旧请求和旧回调一起失效。 */
import { useLayoutEffect, useMemo } from "react";

export function useLatestRead(scope: string) {
  const session = useMemo(() => {
    let version = 0;
    let mounted = false;
    return {
      scope,
      mount() {
        mounted = true;
        return () => { mounted = false; ++version; };
      },
      begin() {
        const id = ++version;
        return () => mounted && id === version;
      },
    };
  }, [scope]);
  useLayoutEffect(() => session.mount(), [session]);
  return session.begin;
}
