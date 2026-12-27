/** 写作账号仅交换模型与状态。授权地址、令牌及程序路径不经 Renderer。 */
import { callIpc } from "./ipcService";

export type WritingProvider = "chatgpt" | "google";
export type WritingModel = { id: string; name: string };
export interface AccountStatus {
  linked: boolean;
  connected: boolean;
  pending: boolean;
  models: WritingModel[];
}

export interface AccountView {
  revision: number;
  active: { provider: WritingProvider; model: string } | null;
  chatgpt: AccountStatus;
  google: AccountStatus;
}

export type AccountRequest =
  | { action: "status" | "useApi" }
  | { action: "connect" | "refresh" | "reauthorize" | "disconnect" | "cancel"; provider: WritingProvider }
  | { action: "select"; provider: WritingProvider; model: string };

export function writingAccount(request: AccountRequest) {
  return callIpc<AccountView>("writing_account_cmd", { request });
}
