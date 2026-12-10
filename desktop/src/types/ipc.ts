/**
 * ipc.ts —— 前后端固定 IPC 响应信封、实时进度事件与脱敏设置类型定义。
 *
 * 不变量：持久化与界面展示类型严禁包含明文密钥、AbortController 或原生句柄。
 */

/** 稳定错误体（与 Rust `AppError` 一一对应）。 */
export interface AppError {
  code: string;
  message: string;
}

/** 全局唯一 Tauri 命令响应信封（与 Rust `IpcResponse<T>` 一一对应）。 */
export interface IpcResponse<T> {
  ok: boolean;
  data?: T;
  error?: AppError;
  timestamp: number;
}

/** Rust 后台长任务推送的 `studio-progress` 事件载荷。 */
export interface StudioProgressEvent {
  project: string;
  stage: string;
  message: string;
  percent: number;
}

/** Rust 后端推送并持久化到 `logs/runtime.log` 的实时运行日志条目。 */
export interface StudioLogEvent {
  ts: string;
  project: string;
  stage: string;
  level: "info" | "warn" | "error" | "success" | string;
  message: string;
}

/** 供前端安全展示的脱敏设置快照（仅包含密钥是否已配置的布尔位）。 */
export interface MaskedSettingsView {
  workspaceRoot: string;
  projectsDir: string;
  aiCanvasAppPath?: string;
  llmBaseUrl: string;
  llmKeyConfigured: boolean;
  slotReasoning: string;
  slotProse: string;
  slotFast: string;
  slotDecision: string;
  qwenBaseUrl: string;
  qwenKeyConfigured: boolean;
  googleBaseUrl: string;
  googleKeyConfigured: boolean;
  openaiBaseUrl: string;
  openaiKeyConfigured: boolean;
  minimaxBaseUrl: string;
  minimaxKeyConfigured: boolean;
  qualityWarnings?: string[];
}

/** 用户在设置弹窗提交更新的表单载荷（留空保持原密钥不变）。 */
export interface StudioSettingsInput {
  llmBaseUrl: string;
  llmApiKey: string;
  slotReasoning: string;
  slotProse: string;
  slotFast: string;
  slotDecision: string;
  qwenBaseUrl: string;
  qwenApiKey: string;
  googleBaseUrl: string;
  googleApiKey: string;
  openaiBaseUrl: string;
  openaiApiKey: string;
  minimaxBaseUrl: string;
  minimaxApiKey: string;
}
