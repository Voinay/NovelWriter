/** 成片时长与每次生成的规格分离。未指定时长时，不传递上一次选择的限制。 */
import type { DramaEpisode, ScriptCompileConfig } from "./drama";

export type DurationMode = "reference" | "ceiling" | "exact";
export interface CutLength { seconds: number; mode: DurationMode }
export interface DurationChange {
  source: string;
  ms: [number, number];
  shots: [number, number];
  frames: [string, string];
}
export interface DurationReport {
  changes?: DurationChange[];
  settled_ms?: number;
  adjustment?: { before_ms: number; moves: { from: [number, number]; to: [number, number]; ms: number }[] } | null;
  script_edited?: boolean;
  generated_sec: number;
  retained_extra_sec: number;
  note?: string | null;
  previous_sec?: number;
  before?: string[];
  after?: string[];
}

export function compileLength(goal?: CutLength) {
  return {
    targetEpisodeSec: goal?.seconds || 0,
    durationCeiling: !!goal?.seconds && goal.mode === "ceiling",
    durationExact: !!goal?.seconds && goal.mode === "exact",
  };
}

export function fromConfig(cfg: ScriptCompileConfig): CutLength {
  return { seconds: cfg.targetEpisodeSec, mode: cfg.durationExact ? "exact" : cfg.durationCeiling ? "ceiling" : "reference" };
}

export function fromEpisode(ep: DramaEpisode): CutLength {
  return { seconds: ep.director_target_sec ?? 0, mode: ep.duration_exact ? "exact" : ep.duration_ceiling ? "ceiling" : "reference" };
}

/** 多集共用规格时，本集已保存的意图优先，切集不能把其他集的新时长套过来。 */
export function initialLength(profile?: CutLength, saved?: ScriptCompileConfig, ep?: DramaEpisode) {
  if (ep?.director_target_sec != null) return compileLength(fromEpisode(ep));
  return compileLength(saved ? fromConfig(saved) : profile);
}

/** 模式变化也需要重新安排内容，即便输入的秒数没有变。 */
export function changedLength(ep: DramaEpisode, cfg: ScriptCompileConfig) {
  const before = fromEpisode(ep);
  const after = fromConfig(cfg);
  return before.seconds !== after.seconds || (!!before.seconds && before.mode !== after.mode);
}
