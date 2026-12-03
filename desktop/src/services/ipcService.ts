/**
 * ipcService.ts —— 统一 Tauri 原生 IPC 调用网关与固定信封解析器。
 *
 * 不变量：
 * 1. 所有原生命令必须返回 `IpcResponse<T>`（`{ ok, data, error, timestamp }`）；
 * 2. 在纯浏览器模式（`npm run dev:web-only`）下自动识别缺失的 Tauri 运行时并返回可读错误码，
 *    避免直接抛出未捕获的 `window.__TAURI_INTERNALS__` 空指针异常。
 */

import { invoke } from "@tauri-apps/api/core";

import type { IpcResponse } from "../types";

/** 携带稳定错误码与响应时间戳的前端 IPC 异常。 */
export class IpcClientError extends Error {
  public readonly code: string;
  public readonly timestamp: number;

  constructor(code: string, message: string, timestamp = Date.now()) {
    super(message);
    this.name = "IpcClientError";
    this.code = code;
    this.timestamp = timestamp;
  }
}

/** 检测当前是否运行在真实的 Tauri 2 桌面宿主 WebView 内。 */
export function isTauriEnv(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/**
 * 调用后端 Tauri 命令并解包固定信封 `IpcResponse<T>`。
 * 返回 `{ data, timestamp }` 供 Store 层做防陈旧写回比对。
 */
export async function callIpc<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<{ data: T; timestamp: number }> {
  if (!isTauriEnv()) {
    throw new IpcClientError(
      "web_preview_only",
      "当前处于纯浏览器预览模式，本地项目读写与打包需使用 `npm run tauri dev` 在桌面窗口运行。",
    );
  }

  let envelope: IpcResponse<T>;
  try {
    envelope = await invoke<IpcResponse<T>>(command, args);
  } catch (cause) {
    const fallbackMsg = cause instanceof Error ? cause.message : String(cause);
    throw new IpcClientError("ipc_transport_error", `原生通信异常：${fallbackMsg}`);
  }

  if (!envelope || typeof envelope.ok !== "boolean") {
    throw new IpcClientError("invalid_envelope", `命令 ${command} 未返回标准 IpcResponse 信封`);
  }

  if (!envelope.ok || envelope.data === undefined) {
    const code = envelope.error?.code ?? "unknown_error";
    const message = envelope.error?.message ?? "操作未成功完成";
    throw new IpcClientError(code, message, envelope.timestamp);
  }

  return {
    data: envelope.data,
    timestamp: envelope.timestamp,
  };
}
