/** 对时估算只读。原始分镜为切点、时长和音画关系的唯一来源。 */
export interface TimingShot {
  id: string;
  start_ms: number;
  end_ms: number;
  available_ms: number;
  minimum_ms: number | null;
  natural_ms: number | null;
  status: "short" | "tight" | "fits" | "unknown";
  sequence: string;
  reason: string;
  adjust?: string;
}

export type ActionTimingReview =
  | { status: "reviewed"; shots: TimingShot[] }
  | { status: "unavailable"; message?: string }
  | { status: "stale" };
