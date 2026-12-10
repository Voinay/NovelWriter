/**
 * modelRegistryService.ts —— 模型中心（多接入源、模型库、连通性测试、职能绑定与 `.env` 打开）IPC 客户端。
 */

import { callIpc } from "./ipcService";

import type { StudioLogEvent } from "../types/ipc";
import type {
  ConnectionTestResult,
  MaskedModelRegistryView,
  ModelRegistryInput,
} from "../types/modelRegistry";

export function fetchModelRegistry() {
  return callIpc<MaskedModelRegistryView>("get_model_registry_cmd");
}

export function saveModelRegistry(registry: ModelRegistryInput) {
  return callIpc<MaskedModelRegistryView>("save_model_registry_cmd", { registry });
}

export function importEnvToRegistry() {
  return callIpc<MaskedModelRegistryView>("import_env_to_registry_cmd");
}

export function syncRegistryToEnv() {
  return callIpc<string>("sync_registry_to_env_cmd");
}

export function fetchConnectionModels(params: {
  protocol: string;
  baseUrl: string;
  apiKeyOverride?: string;
  providerId?: string;
}) {
  return callIpc<string[]>("fetch_connection_models_cmd", {
    protocol: params.protocol,
    baseUrl: params.baseUrl,
    apiKeyOverride: params.apiKeyOverride || undefined,
    providerId: params.providerId || undefined,
  });
}

export function testConnection(params: {
  protocol: string;
  baseUrl: string;
  apiKeyOverride?: string;
  providerId?: string;
}) {
  return callIpc<ConnectionTestResult>("test_connection_cmd", {
    protocol: params.protocol,
    baseUrl: params.baseUrl,
    apiKeyOverride: params.apiKeyOverride || undefined,
    providerId: params.providerId || undefined,
  });
}

export function openWorkspaceEnv(openDirectly: boolean) {
  return callIpc<string>("open_workspace_env_cmd", { openDirectly });
}

export function readRuntimeLogs(slug: string, tailLines = 150) {
  return callIpc<StudioLogEvent[]>("read_runtime_log_cmd", { slug, tailLines });
}

export function clearRuntimeLogs(slug: string) {
  return callIpc<void>("clear_runtime_log_cmd", { slug });
}
