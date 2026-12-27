/** 管理模型中心的一次打开周期。原生修订号抵御交错响应，关闭面板时取消未决登录。 */
import { useCallback, useEffect, useRef, useState } from "react";

import {
  writingAccount,
  type AccountRequest,
  type AccountView,
  type WritingProvider,
} from "../../services/writingAccountService";

type Target = WritingProvider | "panel";
type Feedback = Partial<Record<Target, string | undefined>>;

export function useWritingAccounts() {
  const [view, setView] = useState<AccountView>();
  const [busy, setBusy] = useState<Feedback>({});
  const [errors, setErrors] = useState<Feedback>({});
  const requests = useRef(new Map<Target, AccountRequest>());
  const revision = useRef({ id: -1, timestamp: 0 });

  const run = useCallback(async (request: AccountRequest): Promise<AccountView | undefined> => {
    const key = "provider" in request ? request.provider : "panel";
    if (requests.current.has(key) && request.action !== "cancel") return;
    requests.current.set(key, request);
    setErrors((prev) => ({ ...prev, [key]: undefined }));
    setBusy((prev) => ({ ...prev, [key]: request.action }));
    const isCurrent = () => requests.current.get(key) === request;
    const read = async (action: AccountRequest) => {
      const { data, timestamp } = await writingAccount(action);
      if (!isCurrent()) return;
      const last = revision.current;
      if (data.revision < last.id || (data.revision === last.id && timestamp < last.timestamp)) return;
      revision.current = { id: data.revision, timestamp };
      setView(data);
      return data;
    };
    try {
      return await read(request);
    } catch (error) {
      if (isCurrent()) {
        setErrors((prev) => ({ ...prev, [key]: error instanceof Error ? error.message : "账号操作失败，请重试。" }));
        if (key !== "panel") await read({ action: "status" }).catch(() => undefined);
      }
    } finally {
      if (isCurrent()) {
        requests.current.delete(key);
        setBusy((prev) => ({ ...prev, [key]: undefined }));
      }
    }
  }, []);

  useEffect(() => {
    const inFlight = requests.current;
    let active = true;
    void run({ action: "status" }).then((snapshot) => {
      if (!active || !snapshot) return;
      for (const provider of ["chatgpt", "google"] as const) {
        if (snapshot[provider].linked && !snapshot[provider].pending) {
          void run({ action: "refresh", provider });
        }
      }
    });
    return () => {
      active = false;
      for (const [provider, request] of inFlight) {
        if (provider !== "panel" && ["connect", "reauthorize", "refresh"].includes(request.action)) {
          void writingAccount({ action: "cancel", provider }).catch(() => undefined);
        }
      }
      inFlight.clear();
    };
  }, [run]);

  return { view, busy, errors, run };
}
