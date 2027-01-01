/** 剧本先行的断点与拍前提示。只有制片人确认后才从指定工序继续。 */
import { useEffect, useState } from "react";
import { listPendingDirectors, recompileSingleEpisode, type PendingDirector } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

export function PreflightNotes({ notes }: { notes?: string[] }) {
  if (!Array.isArray(notes) || !notes.length) return null;
  return (
    <details open className="rounded-xl border border-[var(--studio-border)] p-3 text-xs">
      <summary className="cursor-pointer font-semibold">拍前核对 · {notes.length} 项</summary>
      <ul className="mt-2 space-y-2 pl-4">
        {notes.map((text) => <li key={text}>{text}</li>)}
      </ul>
      <p className="m-0 text-[var(--studio-text-muted)]">请对照实际素材和镜头确认。缺失必需引用仍由生成检查单独拦截。</p>
    </details>
  );
}

interface Props {
  slug: string;
  dirty: boolean;
  select: (ep: number) => void;
}

export function DirectorRecovery({ slug, dirty, select }: Props) {
  const busy = useStudioStore((s) => Boolean(s.busyLabel));
  const setBusy = useStudioStore((s) => s.setBusyLabel);
  const progress = useStudioStore((s) => s.setProgressEvent);
  const apply = useStudioStore((s) => s.applyUpdatedDetail);
  const toast = useStudioStore((s) => s.pushToast);
  const [items, setItems] = useState<PendingDirector[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    if (busy) return;
    let stale = false;
    void listPendingDirectors(slug).then(({ data }) => {
      if (!stale) { setItems(data); setError(""); }
    }).catch((err: unknown) => {
      if (!stale) setError(err instanceof Error ? err.message : String(err));
    });
    return () => { stale = true; };
  }, [busy, slug]);

  async function resume(row: PendingDirector, accept: boolean, low = false) {
    if (busy || dirty) return;
    const step = accept ? "采用上面的时长调整，继续编写提示词和终审" : "保留剧本，重新导演分镜，再编写提示词和终审";
    const thinking = low ? "仅本次导演使用低档思考，可能增加用量和等待时间。" : "";
    const timing = row.config.actionTiming ? "包含额外的动作对时校对。" : "";
    const replace = row.replace ? "成功后将替换该集现有分镜。" : "";
    if (!window.confirm(`第 ${row.ep} 集将沿用断点参数，${step}。后续文本调用可能计费。${timing}${thinking}${replace}继续吗？`)) return;
    setBusy(`正在继续第 ${row.ep} 集…`);
    try {
      const { data, timestamp } = await recompileSingleEpisode(slug, row.ep, row.config, { token: row.token, accept, low });
      if (useStudioStore.getState().activeSlug !== slug) return;
      apply(data, timestamp);
      select(row.ep);
      toast("success", `第 ${row.ep} 集已续编，请核对分镜与素材。`);
    } catch (err) {
      toast("error", err instanceof Error ? err.message : String(err));
    } finally {
      progress(null);
      setBusy(null);
    }
  }
  if (error) return <p role="status" className="m-2 text-xs">读取导演断点失败，{error}</p>;
  if (!items.length) return null;
  return (
    <section aria-label="继续编译" className="max-h-56 shrink-0 overflow-y-auto border-b border-[var(--studio-border)] px-4 py-2 text-xs">
      {items.map((row) => (
        <div key={row.token} className="space-y-2 py-1">
          <strong>第 {row.ep} 集 · 剧本已保留 {row.beats} 拍</strong>
          <span className="ml-2">{row.config.aspectRatio} · {row.config.targetEpisodeSec ? `${row.config.durationExact ? "正好 " : row.config.durationCeiling ? "不超过 " : "参考 "}${row.config.targetEpisodeSec} 秒` : "自由时长"} · 每段上限 {row.config.blockDurationSec} 秒</span>
          {row.preview && <p className="whitespace-pre-line leading-relaxed">{row.preview}</p>}
          <div className="flex flex-wrap items-center gap-2">
            {row.preview && <button className="ui-btn ui-btn--primary" type="button" disabled={busy || dirty} onClick={() => void resume(row, true)}>采用调整，从提示词继续</button>}
            <button className="ui-btn" type="button" disabled={busy || dirty} onClick={() => void resume(row, false)}>沿用剧本，重新导演</button>
            {row.low && <button className="ui-btn" type="button" disabled={busy || dirty} onClick={() => void resume(row, false, true)}>仅本次导演开启低档思考</button>}
            <span className="text-[var(--studio-text-muted)]">{dirty ? "请先保存已有修改" : "沿用断点参数 · 后续文本调用可能计费"}</span>
          </div>
        </div>
      ))}
    </section>
  );
}
