/**
 * HappyShrimpGuard.ts —— HappyShrimp 账号站点快照、报价绑定校验与 SUBMIT_OUTCOME_UNKNOWN 异常分类。
 *
 * 安全不变量：
 * 1. 报价强绑定规范输入指纹与账号/站点快照，任何参数变动、切号或切站立即失效；
 * 2. 区分明确拒单错误与提交结果未知（SUBMIT_OUTCOME_UNKNOWN），后者强制引导先核查最近任务；
 * 3. 纯函数无副作用，可直接做单测覆盖边界条件。
 */

import { serializeHappyShrimpMusicInput } from "./HappyShrimpPromptCompiler";

import type {
  HappyShrimpMusicInput,
  HappyShrimpQuote,
  HappyShrimpRegion,
  HappyShrimpStatusView,
} from "../../types/happyshrimp";

export interface HappyShrimpAccountSnapshot {
  region: HappyShrimpRegion;
  signedIn: boolean;
  profileId: string;
  appId: string;
  webOrigin: string;
  cliGenerationAllowed: boolean;
}

export interface HappyShrimpBoundQuote {
  quote: HappyShrimpQuote;
  canonicalInput: HappyShrimpMusicInput;
  inputFingerprint: string;
  accountSnapshot: HappyShrimpAccountSnapshot;
  accountFingerprint: string;
  quotedAt: number;
}

export interface HappyShrimpSubmitErrorClassification {
  outcomeUnknown: boolean;
  code?: string;
  message: string;
}

const DEFINITE_REJECT_CODE_PATTERNS = [
  /INSUFFICIENT/i,
  /INVALID/i,
  /BAD_REQUEST/i,
  /UNAUTHORIZED/i,
  /UNAUTHENTICATED/i,
  /FORBIDDEN/i,
  /AUTH_/i,
  /NOT_SIGNED_IN/i,
  /MEMBERSHIP/i,
  /PRICE_/i,
  /MAX_CREDITS/i,
  /CREDITS_/i,
  /QUOTA/i,
  /RATE_LIMIT/i,
  /CONTENT_POLICY/i,
  /MODERATION/i,
  /VALIDATION/i,
];

const UNKNOWN_OUTCOME_CODE_PATTERNS = [
  /SUBMIT_OUTCOME_UNKNOWN/i,
  /OUTCOME_UNKNOWN/i,
  /TIMEOUT/i,
  /NETWORK/i,
  /CONNECTION/i,
  /TRANSPORT/i,
  /DISCONNECT/i,
];

const UNKNOWN_OUTCOME_MSG_PATTERNS = [
  /SUBMIT_OUTCOME_UNKNOWN/i,
  /outcome\s*unknown/i,
  /提交结果未知/,
  /结果未知/,
  /timed?\s*out/i,
  /超时/,
  /connection\s*(reset|closed|aborted)/i,
  /broken\s*pipe/i,
  /unexpected\s*eof/i,
];

export function createAccountSnapshot(
  account: HappyShrimpStatusView | null,
): HappyShrimpAccountSnapshot | null {
  if (!account || !account.signedIn) return null;
  return {
    region: account.region,
    signedIn: true,
    profileId: account.profile?.id?.trim() ?? "",
    appId: account.profile?.appId?.trim() ?? "",
    webOrigin: account.webOrigin.trim(),
    cliGenerationAllowed: Boolean(account.limits?.cliGenerationAllowed),
  };
}

/**
 * 账号会话域键：同一账号仅刷新积分/额度时保持不变；登录/登出/切号/切站时必然变化。
 */
export function getAccountScopeKey(account: HappyShrimpStatusView | null): string {
  if (!account) return "signed-out:none";
  if (!account.signedIn) {
    return `signed-out:${account.region}:${account.webOrigin.trim()}`;
  }
  const appId = account.profile?.appId?.trim() ?? "";
  const profileId = account.profile?.id?.trim() ?? "";
  return `signed-in:${account.region}:${account.webOrigin.trim()}:${appId}:${profileId}`;
}

export function getAccountSnapshotFingerprint(
  snapshot: HappyShrimpAccountSnapshot | null,
): string {
  if (!snapshot || !snapshot.signedIn) return "";
  return JSON.stringify({
    region: snapshot.region,
    webOrigin: snapshot.webOrigin,
    appId: snapshot.appId,
    profileId: snapshot.profileId,
  });
}

export function hasAccountSessionChanged(
  prev: HappyShrimpStatusView | null,
  next: HappyShrimpStatusView | null,
): boolean {
  return getAccountScopeKey(prev) !== getAccountScopeKey(next);
}

export function createBoundQuote(params: {
  quote: HappyShrimpQuote;
  canonicalInput: HappyShrimpMusicInput;
  accountSnapshot: HappyShrimpAccountSnapshot;
  quotedAt?: number;
}): HappyShrimpBoundQuote {
  return {
    quote: params.quote,
    canonicalInput: params.canonicalInput,
    inputFingerprint: serializeHappyShrimpMusicInput(params.canonicalInput),
    accountSnapshot: params.accountSnapshot,
    accountFingerprint: getAccountSnapshotFingerprint(params.accountSnapshot),
    quotedAt: params.quotedAt ?? Date.now(),
  };
}

/**
 * 校验已有报价是否仍然精确匹配当前规范输入、账号/站点快照及会员状态。
 */
export function isBoundQuoteMatching(
  bound: HappyShrimpBoundQuote | null,
  currentInputFingerprint: string,
  currentSnapshot: HappyShrimpAccountSnapshot | null,
): boolean {
  if (!bound || !currentSnapshot) return false;
  if (!currentSnapshot.profileId || !currentSnapshot.signedIn || !currentSnapshot.cliGenerationAllowed) return false;
  if (bound.inputFingerprint !== currentInputFingerprint) return false;
  if (bound.accountFingerprint !== getAccountSnapshotFingerprint(currentSnapshot)) {
    return false;
  }
  if (bound.quote.batchSize !== bound.canonicalInput.batchSize || bound.quote.model !== bound.canonicalInput.model) return false;
  if (bound.quote.region !== currentSnapshot.region) return false;
  if (bound.canonicalInput.region !== currentSnapshot.region) return false;
  return true;
}

export function isActiveGenerationStatus(status: string): boolean {
  return status === "PENDING" || status === "RUNNING";
}

function readErrorRecord(err: unknown): { code?: string; message: string } {
  if (err instanceof Error) {
    const rec = err as unknown as Record<string, unknown>;
    const rawCode = typeof rec.code === "string"
      ? rec.code
      : typeof rec.errorCode === "string"
        ? rec.errorCode
        : undefined;
    return { code: rawCode?.trim() || undefined, message: err.message || String(err) };
  }
  if (typeof err === "object" && err !== null) {
    const rec = err as Record<string, unknown>;
    const nested = typeof rec.error === "object" && rec.error !== null
      ? (rec.error as Record<string, unknown>)
      : null;
    const rawCode = typeof rec.code === "string"
      ? rec.code
      : typeof rec.errorCode === "string"
        ? rec.errorCode
        : nested && typeof nested.code === "string"
          ? nested.code
          : undefined;
    const rawMsg = typeof rec.message === "string"
      ? rec.message
      : nested && typeof nested.message === "string"
        ? nested.message
        : String(err);
    return { code: rawCode?.trim() || undefined, message: rawMsg };
  }
  return { message: String(err) };
}

/**
 * 对生成提交异常进行分类：识别 SUBMIT_OUTCOME_UNKNOWN 及可能已扣费的超时/断连异常。
 */
export function classifySubmitError(
  err: unknown,
): HappyShrimpSubmitErrorClassification {
  const { code, message } = readErrorRecord(err);

  if (code && /SUBMIT_OUTCOME_UNKNOWN/i.test(code)) {
    return { outcomeUnknown: true, code, message };
  }
  if (/SUBMIT_OUTCOME_UNKNOWN/i.test(message)) {
    return { outcomeUnknown: true, code: code ?? "SUBMIT_OUTCOME_UNKNOWN", message };
  }
  if (code && DEFINITE_REJECT_CODE_PATTERNS.some((re) => re.test(code))) {
    return { outcomeUnknown: false, code, message };
  }
  if (code && UNKNOWN_OUTCOME_CODE_PATTERNS.some((re) => re.test(code))) {
    return { outcomeUnknown: true, code, message };
  }
  if (UNKNOWN_OUTCOME_MSG_PATTERNS.some((re) => re.test(message))) {
    return { outcomeUnknown: true, code, message };
  }

  return { outcomeUnknown: false, code, message };
}

// 同一桌面会话内，即使关闭弹窗或切换项目也保留待核查状态。只记账号域，不记令牌或歌词。
type Submission = "pending" | "unknown";
const submissions = new Map<string, Submission>();
const subscribers = new Set<() => void>();
export function observeSubmissions(listener: () => void) {
  subscribers.add(listener);
  return () => { subscribers.delete(listener); };
}
export function submission(scope: string) {
  return submissions.get(scope);
}
export function beginSubmission(scope: string) {
  if (submissions.has(scope)) return false;
  submissions.set(scope, "pending");
  subscribers.forEach(notify => notify());
  return true;
}
export function finishSubmission(scope: string, unknown = false) {
  if (unknown) submissions.set(scope, "unknown");
  else submissions.delete(scope);
  subscribers.forEach(notify => notify());
}
