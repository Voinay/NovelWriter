/**
 * useStudioStore.ts —— 全局 Zustand 状态聚合入口。
 *
 * 对齐 AI-Canvas-tauri 的 Slice 组合规范：
 * 组件消费状态时必须使用精确 selector（如 `useStudioStore((s) => s.activeStage)`），
 * 严禁无参调用 `useStudioStore()` 订阅全量对象引发无关重渲染。
 */

import { create } from "zustand";

import { createGenerationSlice, type GenerationSlice } from "./store.generation";
import { createProjectSlice, type ProjectSlice } from "./store.projects";
import { createToastSlice, type ToastSlice } from "./store.toast";
import { createUISlice, type UISlice } from "./store.ui";
import { createWorkspaceSlice, type WorkspaceSlice } from "./store.workspace";

export type StudioStoreState = ProjectSlice & UISlice & WorkspaceSlice & ToastSlice & GenerationSlice;

export const useStudioStore = create<StudioStoreState>()((...args) => ({
  ...createToastSlice(...args),
  ...createUISlice(...args),
  ...createWorkspaceSlice(...args),
  ...createGenerationSlice(...args),
  ...createProjectSlice(...args),
}));
