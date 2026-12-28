/** 制片人按任务内切点复核排演。紧张镜头优先显示，保留完整的逐镜记录。 */
import type { ActionTimingReview, TimingShot } from "../../types/actionTiming";

const labels = { short: "可能不足", tight: "偏紧", unknown: "待判断", fits: "可容纳" };
const seconds = (ms: number) => ms / 1000;

function TimingRow({ shot }: { shot: TimingShot }) {
  const [task, number] = shot.id.split(".");
  return (
    <details className="border-t border-[var(--studio-border)] py-2" open={shot.status !== "fits"}>
      <summary className="cursor-pointer">
        <strong>{labels[shot.status]}</strong> · 任务 {task} 第 {number} 镜 · {seconds(shot.start_ms)}–{seconds(shot.end_ms)} 秒
        （可用 {seconds(shot.available_ms)} 秒）
        {shot.minimum_ms != null && shot.natural_ms != null &&
          <span> · 紧凑约 {seconds(shot.minimum_ms)} 秒 · 自然约 {seconds(shot.natural_ms)} 秒</span>}
      </summary>
      <div className="mt-1 space-y-1 leading-relaxed">
        <div>{shot.sequence}</div>
        <div className="text-[var(--studio-text-secondary)]">{shot.reason}</div>
        {shot.adjust && <div>排演建议 · {shot.adjust}</div>}
      </div>
    </details>
  );
}

export function ActionTimingPanel({ review }: { review?: ActionTimingReview }) {
  if (!review) return null;
  if (review.status === "stale") return <p className="text-xs">分镜或剧本已变动，原动作对时已失效。</p>;
  if (review.status !== "reviewed" || !review.shots?.length) {
    return <p className="text-xs">动作对时未完成。{review.status === "unavailable" && review.message}</p>;
  }
  const risks = review.shots.filter((s) => s.status !== "fits");
  const rest = review.shots.filter((s) => s.status === "fits");
  return (
    <details className="rounded-xl border border-[var(--studio-border)] p-3 text-xs">
      <summary className="cursor-pointer font-semibold">
        动作对时 · {review.shots.length} 镜 · {risks.length} 镜建议复核
      </summary>
      <p className="my-2 text-[var(--studio-text-muted)]">
        按任务内切点估算表演用时。仅供排演参考，未测量成片，也未自动改动时长。
      </p>
      {[...risks, ...rest].map((s) => <TimingRow key={s.id} shot={s} />)}
    </details>
  );
}
