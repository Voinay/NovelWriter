/** 同时展示上次保存的成片计划和下一次编译的目标。片长取自后端校验，不用生成秒数代替。 */
import { useI18n } from "../../i18n";
import { changedLength, fromConfig, fromEpisode, type CutLength, type DurationChange } from "../../types/cutLength";
import type { DramaEpisode, ScriptCompileConfig } from "../../types";

function TimingChanges({ rows }: { rows: DurationChange[] }) {
  const {t} = useI18n();
  const duration = (ms: number) => ms ? ms / 1000 + "s" : "—";
  return <div className="my-2 max-h-60 overflow-y-auto space-y-1 pr-2">
    <p className="text-[var(--studio-text-secondary)]">
      {t("按原文对照，变化最大的排在前面。展开看两版画面。", "Matched by source, largest changes first. Expand to compare framing.")}
      {rows.some(r => !r.ms[0] || !r.ms[1]) && t("破折号表示未匹配，可能只是引文变了。", " A dash means no match, possibly due to a changed excerpt.")}
    </p>
    {rows.map(({source, ms, shots, frames}, i) => {
      const delta = ms[1] - ms[0];
      return <details key={i}>
        <summary className="break-words cursor-pointer py-0.5">
          <span className="inline-block min-w-32 font-semibold tabular-nums">
            {duration(ms[0])} → {duration(ms[1])}
            {ms[0] && ms[1] && delta ? " (" + (delta > 0 ? "+" : "") + delta / 1000 + "s)" : null}
          </span>{" "}{source}
        </summary>
        {frames.map((frame, k) => frame && <p key={k} className="ml-3 my-1 break-words">
          <strong>{k ? t("本版", "Current") : t("上版", "Previous")} · {shots[k]}{t(" 镜", " shots")}</strong> {frame}
        </p>)}
      </details>;
    })}
  </div>;
}

export function DurationSummary({ep, cfg}: {ep: DramaEpisode; cfg: ScriptCompileConfig}) {
  const {t} = useI18n();
  const plan = ep.planned_cut_sec ?? ep.target_duration_sec;
  const old = fromEpisode(ep);
  const next = fromConfig(cfg);
  const describe = (v: CutLength) => !v.seconds ? t("自动安排", "Auto")
    : (v.mode === "exact" ? t("正好 ", "Exactly ") : v.mode === "ceiling" ? t("不超过 ", "At most ") : t("参考 ", "About ")) + v.seconds + "s";
  const changed = changedLength(ep, cfg);
  const delta = plan == null || !old.seconds ? 0 : Math.round((plan - old.seconds)*1000)/1000;
  const r = ep.duration_report;
  const difference = delta > 0 || (old.mode === "exact" && delta < 0);
  return <div className="mt-1 text-xs leading-relaxed">
    <div className="flex flex-wrap gap-x-3 items-baseline">
      {plan != null && <span className="font-semibold tabular-nums">{t("本集计划", "Plan")} {plan}s · {describe(old)}</span>}
      {ep.quality_gate_status === "needs_review" && <span className="text-[var(--studio-warning)]">{t("需复核", "Review required")}</span>}
      {difference && <span className="text-[var(--studio-warning)]">{delta > 0 ? t("超出 ", "Over by ") : t("还差 ", "Short by ")}{Math.abs(delta)}s</span>}
      {changed && <span role="status" className="text-[var(--studio-warning)]">{t("重编后应用", "On recompile")} · {describe(next)} · {t("从原文重新取舍并排镜", "Readapt from source")}</span>}
      {r && r.retained_extra_sec > 0 && <span>{t("无法安全裁去的补时已计入", "Untrimmed time included")} {r.retained_extra_sec}s</span>}
    </div>
    {r && (r.note || r.adjustment || !!r.settled_ms || r.previous_sec != null || r.generated_sec !== plan) &&
      <details><summary className="cursor-pointer text-[var(--studio-accent)]">
        {t("时长与取舍", "Timing & changes")} {r.previous_sec != null && plan != null && (r.previous_sec + "s → " + plan + "s")}
      </summary>
      {r.note && <p>{t("编剧说明", "Writer’s note")} · {r.note}</p>}
      {r.adjustment?.moves?.map(({from, to, ms}, i) => <p key={i}>
        {t("原声补尾会使全片达到", "Rounding speech would give")} {r.adjustment?.before_ms && r.adjustment.before_ms / 1000}s ·
        {" "}{t("已调配", "Reallocated")} {ms / 1000}s T{from[0]} / {t("镜", "shot ")}{from[1]} → T{to[0]} / {t("镜", "shot ")}{to[1]}
      </p>)}
      {!!r.settled_ms && <p>{t("原声补尾已计入", "Speech padding included")} {r.settled_ms / 1000}s</p>}
      {r.changes?.length ? <TimingChanges rows={r.changes} /> : <>
      {r.before?.length ? <p>{t("上版片段", "Previous excerpts")} · {r.before.join(" / ")}</p> : null}
      {r.after?.length ? <p>{t("新版片段", "New excerpts")} · {r.after.join(" / ")}</p> : null}
      </>}
      <p>{t("预计生成素材", "Generation requests")} {r.generated_sec}s · {t("计划时长按可保留的画面计算，实拍后需复核。", "Based on usable footage. Verify after generation.")}</p>
      </details>}
  </div>;
}
