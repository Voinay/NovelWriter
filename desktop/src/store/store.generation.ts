/**
 * store.generation.ts —— 异步生成任务锁与实时进度条状态 Slice。
 *
 * 防止同一窗口并发触发冲突的写作或制片编译任务。
 */

import type { StateCreator } from "zustand";

import type { StudioProgressEvent } from "../types";

export interface GenerationSlice {
  busyLabel: string | null;
  progressEvent: StudioProgressEvent | null;
  setBusyLabel: (label: string | null) => void;
  setProgressEvent: (event: StudioProgressEvent | null) => void;
}

export const createGenerationSlice: StateCreator<GenerationSlice, [], [], GenerationSlice> = (
  set,
) => ({
  busyLabel: null,
  progressEvent: null,
  setBusyLabel: (busyLabel) => set({ busyLabel }),
  setProgressEvent: (progressEvent) => set({ progressEvent }),
});
