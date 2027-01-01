/** 同等展示所有方案。独立读者的意见、手选版本与制作风险分别展示。 */
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import type { ShortFilmCandidate, ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import { candidateRef, displayStamp, filmView } from "./filmState";
import type { FilmRun } from "./useFilmWorkspace";

import { FilmFollowUp } from "./FilmFollowUp";

interface Props {
  next: () => void;
  view: Film;
  run: FilmRun;
  edit: (id: string) => void;
}
const labels = {
  tie: ["并列，尚无首选", "Tie · no first choice"],
  reject: ["本组都不推荐", "None recommended"],
  split: ["换序后意见不一", "Readers disagree"],
  pick: ["读者首选", "Reader pick"],
} as const;

export function FilmBatch({view, run, edit, next}: Props) {
  const { t } = useI18n();
  const batch = view.activeBatch!;
  const { editable, current, canSelect, canGenerate, verdict, pick, selected } = filmView(view);
  const { slug } = view;
  const cards = batch.candidates;
  const skills = batch.telemetry?.skillManifest;
  const label = (id?: string | null) => cards.find(c => c.candidateId === id)?.slotLabel;
  const read = (rotate: boolean) => run(() => shortFilm.recommend({
    slug, batchId: batch.batchId, mode: rotate ? "deep_rotated" : "standard_single",
  }), t("正在匿名试读…","Reading anonymously…"));
  const choose = async (card: ShortFilmCandidate) => { if (selected(card) || await run(() => shortFilm.choose(candidateRef(slug, batch, card)), t("保存选稿…","Recording selection…"))) next(); };
  return <section aria-label={t("候选方案", "Candidates")} className="space-y-3">
    {!current && <p role="status" className="text-sm text-[var(--studio-warn)]">
      {batch.staleReason || t("旧委托的方案仅供回看。请切回当前版本，或核对后另存原文。","This batch is read-only. Return to a current batch or review and import the text.")}</p>}
    {batch.parseWarnings.map((w,i) => <p className="text-sm text-[var(--studio-warn)]" key={i}>{w}</p>)}
    {skills && (skills.injectedIds.length + skills.skipped.length > 0) && <details className="text-xs space-y-2">
      <summary className="cursor-pointer">{t("本次创意使用的技能", "Skills sent to the writer")} · {skills.injectedIds.length}</summary>
      <p>{skills.injectedIds.join(" · ")}</p>
      {skills.truncatedIds.length > 0 && <p>{t("部分节选","Excerpted")} · {skills.truncatedIds.join(", ")}</p>}
      {skills.skipped.map(s => <p key={s.id}>{t("未发送","Skipped")} · {s.id} · {s.reason}</p>)}
    </details>}
    {current && cards.length > 1 && cards.length <= 3 && <div className="flex flex-wrap items-center gap-2 text-xs">
      <button type="button" disabled={!canGenerate} className="ui-btn text-xs" onClick={() => void read(false)}>
        {t("请模型匿名推荐 · 1 轮","Blind recommendation · 1 round")}</button>
      <button type="button" disabled={!canGenerate} className="ui-btn text-xs" onClick={() => void read(true)}>
        {t("换序复读", "Rotate order")} · {cards.length} {t("轮","rounds")}</button>
      <span className="text-[var(--studio-muted)]">{t("可直接手选。每轮 1 次文本调用，票据无效可能补问 1 次，可能计费。","Pick directly or ask for a reading. Each round uses one call plus up to one clarification. Charges may apply.")}</span>
    </div>}
    {verdict && <details open className="ui-card p-3 text-sm space-y-2">
      <summary className="cursor-pointer font-semibold">{t(labels[verdict.verdict][0], labels[verdict.verdict][1])} {pick?.slotLabel}</summary>
      <p className="whitespace-pre-wrap">{verdict.summaryReason}</p>
      {verdict.rounds.map(r => <div key={r.roundIndex} className="text-xs space-y-1">
        <p className="text-[var(--studio-muted)]">
          {t("轮次", "Round")} {r.roundIndex} · {["甲", "乙", "丙"].filter(k => r.blindMap[k])
            .map(k => k + " = " + label(r.blindMap[k])).join(" · ")}
        </p>
        {verdict.rounds.length > 1 && <p>
          {r.verdict === "pick" ? label(r.topPickId) : t(labels[r.verdict][0], labels[r.verdict][1])} · {r.keyReason}
        </p>}
      </div>)}
    </details>}
    <div className={cards.length === 3 ? "grid gap-4 lg:grid-cols-3" : cards.length === 2 ? "grid gap-4 md:grid-cols-2" : "grid gap-4"}>
      {cards.map(card => {
        const ref = candidateRef(slug, batch, card);
        const note = verdict?.candidateNotes[card.candidateId];
        const issues = [...card.checkFindings, ...(note?.riskNotes ?? [])];
        const chosen = selected(card);
        return <article className="ui-card p-5 min-w-0 break-words flex flex-col gap-3" key={card.candidateId}>
          <div className="flex gap-2 items-center flex-wrap text-xs text-[var(--studio-muted)]">
            <b>{card.slotLabel} · v{card.candidateRev}</b>
            {card.editedByUser && <span>{t("手改", "Edited")}</span>}
            {pick?.candidateId === card.candidateId && <span>{t("读者推荐","Reader pick")}</span>}
            {verdict?.acceptableIds.includes(card.candidateId) && pick && pick.candidateId !== card.candidateId &&
              <span>{t("也可保留", "Also worth keeping")}</span>}
            {chosen && <strong className="text-[var(--studio-accent)]">{t("已采用","Selected")}</strong>}
          </div>
          {card.workingTitle && <h3 className="serif-heading text-lg font-semibold">{card.workingTitle}</h3>}
          {card.ideaLine && <p className="font-semibold leading-6 text-sm">{card.ideaLine}</p>}
          <p className="whitespace-pre-wrap text-sm leading-7">{card.synopsis}</p>
          {note && <div className="space-y-2 pt-3 border-t border-[var(--studio-border)] text-xs leading-5">
            {note.highlight && <p><b>{t("最想看的一幕","Highlight")}</b> {note.highlight}</p>}
            {note.gapOrCondition && <p><b>{t("成立的条件","What needs to work")}</b> {note.gapOrCondition}</p>}
          </div>}
          {issues.length > 0 && <details className="text-xs text-[var(--studio-warn)]">
            <summary className="cursor-pointer">{t("待核对", "Check separately")} · {issues.length}</summary>
            {issues.map((msg,i) => <p key={i}>{msg}</p>)}
          </details>}
          {card.revisions.some(v => v.candidateRev !== card.candidateRev) && <details className="text-xs">
            <summary className="cursor-pointer">{t("查看历史版本", "Version history")}</summary>
            {card.revisions.filter(v => v.candidateRev !== card.candidateRev).map(v => <details className="p-2" key={v.candidateRev}>
              <summary className="cursor-pointer">v{v.candidateRev} · {displayStamp(v.savedAt)}</summary>
              <p className="py-2 whitespace-pre-wrap">{[v.workingTitle, v.ideaLine, v.synopsis].filter(Boolean).join("\n")}</p>
              {editable && current && <button type="button" className="ui-btn text-xs" onClick={() => void run(
                () => shortFilm.restore({...ref, targetKind:"candidate_rev", targetCandidateRev:v.candidateRev}),
                t("恢复版本…","Restoring…"))}>{t("另存为新版本","Restore as new version")}</button>}
            </details>)}
          </details>}
          <div className="flex flex-wrap gap-2 mt-auto">
            <button type="button" className="ui-btn ui-btn--primary text-xs" disabled={!canSelect}
              onClick={() => void choose(card)}>{chosen ? t("进入剧本", "Script") : t("采用并进入剧本", "Use for script")}</button>
            <button type="button" className="ui-btn text-xs" disabled={!current || !editable}
              onClick={() => edit(card.candidateId)}>{t("修改", "Edit")}</button>
          </div>
          {current && canGenerate && <FilmFollowUp key={batch.batchId + card.candidateRev} card={card} view={view} run={run}/>}
        </article>;
      })}
    </div>
  </section>;
}
