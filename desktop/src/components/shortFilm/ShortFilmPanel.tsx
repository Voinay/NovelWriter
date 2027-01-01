/** 短片工作区从委托到交付。单一编辑器、单向委托绑定，不会写小说或批准活动。 */
import {FilmScript} from "./FilmScript";
import {FilmBoard} from "./FilmBoard";
import {FilmDelivery} from "./FilmDelivery";
import {SkillPreview} from "./FilmSkills";
import {useProduction, type StudioPage} from "./useProduction";
import { useState } from "react";
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import { confirmFilm, confirmFilmNavigation } from "./filmConfirm";
import type { ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import { FilmBatch } from "./FilmBatch";
import { FilmBrief, LinkFilm } from "./FilmBrief";
import { FilmEditor } from "./FilmEditor";
import { FilmOptions, UseOriginal } from "./FilmOptions";
import { displayStamp, filmView } from "./filmState";
import { useFilmWorkspace, type FilmRun } from "./useFilmWorkspace";

interface Props { slug: string; onBack?: () => void; initialText?: string; briefRev?: number }

function FilmSelection({view, run}: {view: Film; run: FilmRun}) {
  const { t } = useI18n();
  const {selection, editable} = filmView(view);
  const [message, report] = useState("");
  if (!selection) return null;
  const text = [selection.workingTitle, selection.ideaLine, selection.synopsis].filter(Boolean).join("\n\n");
  return <section className="ui-card p-4 text-sm space-y-2">
    <div className="flex gap-2 items-center flex-wrap">
      <h3 className="font-semibold">{t("我的选稿","My selection")} · {t("委托","Brief")} v{selection.commissionRev} · {t("稿件","Draft")} v{selection.candidateRev}</h3>
      <button type="button" className="ui-btn ml-auto text-xs" onClick={async () => {
        try { await navigator.clipboard.writeText(text); report(t("已复制","Copied")); }
        catch { report(t("复制失败，请展开选稿手动复制。","Expand to copy the text manually.")); }
      }}>{t("复制全文","Copy text")}</button>
      {editable && <button type="button" className="ui-btn text-xs" onClick={async () => {
        if (await confirmFilm(t, t("撤回当前选择？所有方案和版本都将保留。", "Clear this choice and keep all versions?")))
          void run(() => shortFilm.revoke(view.slug, selection.selectionId), t("撤回选择…", "Clearing…"));
      }}>{t("撤选", "Clear selection")}</button>}
    </div>
    {message && <p role="status" className="text-xs">{message}</p>}
    {view.selectionOutdated && <p className="text-[var(--studio-warn)]">{t("来源有更新，以下仍是你当时选择的版本。","Source changed. The selection below is the version you picked.")}</p>}
    <details>
      <summary className="cursor-pointer truncate">{selection.workingTitle || selection.ideaLine || selection.synopsis}</summary>
      <p className="whitespace-pre-wrap break-words leading-7 mt-3">{text}</p>
    </details>
  </section>;
}

export function ShortFilmPanel({slug, onBack, initialText, briefRev}: Props) {
  const {t} = useI18n();
  const { view, run, progress, error, reload } = useFilmWorkspace(slug);
  const [mode, show] = useState<"read" | "brief" | "original" | "edit" | StudioPage>("read");
  const [id, select] = useState("");
  const close = () => show("read");
  const batch = view?.activeBatch;
  const card = batch?.candidates.find(c => c.candidateId === id);
  const c = view?.latestCommission;
  const [generation, refresh] = useState(0);
  const anchor = c ? JSON.stringify([slug,c.commissionHash,view?.currentSelection?.selectionId,view?.currentSelection?.revoked,
    view?.selectionOutdated,view?.briefSync.latestBriefRev,generation]) : "";
  const production = useProduction(slug,anchor,show);
  const state = production.state;
  const script = state?.activeScript;
  const shots = state?.activeStoryboard;
  const waiting = progress || production.busy;
  const nav = async (where:"read"|StudioPage) => {
    if (mode !== where && await confirmFilmNavigation(t, t("切换环节","switching steps"))) show(where);
  };
  const [hidden, hide] = useState(() => {
    try {return localStorage.getItem("nw-film-shelved:" + slug) ?? "";} catch {return "";}
  });
  const shelve = (id:string) => {
    hide(id);
    try {localStorage.setItem("nw-film-shelved:" + slug,id);} catch { /* 版本仍完整保存在项目中 */ }
  };
  const inStudio = (["script","import","storyboard","delivery"] as string[]).includes(mode);
  const back = async () => { if (await confirmFilmNavigation(t, t("返回活动工作区", "leaving the film view"))) onBack?.(); };
  const checks = view?.pendingChecks.filter(p => p.status === "open" || p.status === "needs_recheck") ?? [];

  return <div className="ui-scroll h-full p-4 sm:p-6" aria-busy={!!waiting}>
    <div className="max-w-6xl mx-auto space-y-4">
      <div className="flex items-center gap-3 flex-wrap">
        {onBack && <button type="button" className="ui-btn text-xs" disabled={!!waiting} onClick={back}>
          {t("返回活动", "Back to campaign")}</button>}
        <h2 className="serif-heading text-lg font-semibold">{t("短片工作台", "Short film studio")}</h2>
        <span className="text-xs text-[var(--studio-muted)]">{t("独立保存，保留原正文与审批记录。", "Film drafts leave chapters and approvals intact.")}</span>
        {mode === "read" && <button type="button" className="ui-btn ml-auto text-xs" disabled={!!waiting} onClick={async () => {
          if (await confirmFilmNavigation(t, t("刷新","reloading"))) {refresh(v=>v+1); void reload();}
        }}>{t("刷新","Reload")}</button>}
      </div>
      {error && <p role="alert" className="text-[var(--studio-warn)] text-sm whitespace-pre-wrap break-words">{error}</p>}
      {waiting && <p role="status" className="text-sm">{waiting}</p>}
      {production.error && <p role="alert" className="text-sm text-[var(--studio-warn)] break-words whitespace-pre-wrap">{production.error}</p>}
      {view?.lastNotice && <p className="text-sm" role="status">{view.lastNotice}</p>}
      {view && <fieldset disabled={!!waiting} className="space-y-4 min-w-0 p-0 border-0 m-0">
        {!view.enabled && (filmView(view).canOpen ?
          <LinkFilm slug={slug} initialText={initialText} briefRev={briefRev} run={run} /> :
          <p>{view.workspace.blockedReasons.short_film || t("当前项目不能打开短片方案。","Film planning is unavailable here.")}</p>)}
        {view.enabled && !c && <p role="alert">{t("没有可读取的委托，请检查项目版本。", "Brief unreadable. Check the project version.")}</p>}
        {c && (mode === "read" || inStudio) && <nav aria-label={t("制作步骤","Production steps")} className="flex flex-wrap items-center gap-2">
          {(["read","script","storyboard","delivery"] as const).map((key,i) => {
            const active = mode === key || (mode==="import" && key==="script");
            return <button key={key} type="button" aria-current={active?"step":undefined}
              className={"ui-btn text-sm " + (active ? "ui-btn--primary" : "")}
              disabled={key !== "read" && (!state || !filmView(view).editable || (key==="storyboard" && !shots) || (key==="delivery" && !script))}
              onClick={()=>nav(key)}>{i+1} {[t("创意与选稿","Idea"),t("剧本","Script"),t("导演分镜","Shots"),t("交付","Delivery")][i]}
              {key==="script" && script && " · v"+script.scriptRev}
              {key==="storyboard" && shots && " · v"+shots.storyboardRev}</button>;
          })}
        </nav>}
        {inStudio && state && c && <>
          {state.lastNotice && <p className="text-sm" role="status">{state.lastNotice}</p>}
          {state.staleness.reasons.map((msg,i)=><p className="text-sm text-[var(--studio-warn)]" key={i}>{msg}</p>)}
          {mode!=="delivery" && <p className="text-xs text-[var(--studio-muted)]">{t("手动保存和导入免费。生成、更新和审读调用文本模型，可能计费。",
            "Manual saves and imports are free. Generating, updating and reviewing use a text model and may incur fees.")}</p>}
          {(mode==="script" || mode==="import") && <FilmScript key={mode+":"+script?.scriptRev}
            importing={mode==="import"} openImport={()=>nav("import")} view={view} state={state} submit={production.submit}/>}
          {mode==="storyboard" && shots && <FilmBoard key={shots.storyboardRev} state={state}
            submit={production.submit} canGenerate={filmView(view).canGenerate} next={()=>nav("delivery")}/>}
          {mode==="delivery" && script && <FilmDelivery state={state} production={production} rev={c.revision}
            commercial={view.workspace.projectMode==="commercial_campaign"}/>}
        </>}
        {c && mode === "brief" && <FilmBrief view={view} run={run} close={close} />}
        {c && mode === "original" && <UseOriginal view={view} run={run} close={adopted=>show(adopted ? "script" : "read")}/>}
        {mode === "edit" && batch && card && <FilmEditor key={card.candidateId} slug={slug} batch={batch} card={card} run={run} close={close}/>}
        {mode === "read" && c && <>
          <FilmOptions key={c.revision} view={view} run={run} customize={() => show("brief")} original={() => show("original")} script={()=>nav("import")} />
          <SkillPreview value={state?.skillEvaluations.idea}/>
          {checks.length > 0 && <details className="ui-card px-4 py-3 text-xs">
            <summary className="cursor-pointer">{t("待核实事项","To verify")} · {checks.length}</summary>
            {checks.map(p => <p key={p.checkId} className="mt-2">{p.summary}</p>)}
          </details>}
          <FilmSelection key={view.currentSelection?.selectionId} view={view} run={run} />
          {view.batches.length > 0 && <div className="flex gap-3 items-center flex-wrap text-xs">
            <label className="flex items-center gap-2">{t("查看方案","Browse batches")}
              <select value={batch?.batchId ?? ""} disabled={!filmView(view).editable} className="ui-select w-auto text-xs"
                onChange={e => {
                  const batchId = e.target.value;
                  shelve("");
                  if (batchId) void run(() => shortFilm.restore({slug, targetKind:"batch", batchId}), t("读取历史方案…","Loading batch…"));
                }}>
                {!batch && <option value="">{t("查看以往方案","View earlier drafts")}</option>}
                {view.batches.map((b,i) => <option value={b.batchId} key={b.batchId}>
                  {i+1} · v{b.commissionRev} · {displayStamp(b.createdAt)} · {b.origin === "user_import" ? t("原稿","Source") : b.candidateCount + t(" 案"," drafts")}
                  {b.staleBranch ? t("（历史分支）"," (archived)") : ""}
                </option>)}
              </select>
            </label>
            <span>{t("查看历史方案不会改变你的选稿。", "Browsing does not change your selection.")}</span>
          </div>}
          {batch && <button type="button" className="ui-btn text-xs" onClick={()=>shelve(hidden === batch.batchId ? "" : batch.batchId)}>
            {hidden===batch.batchId ? t("重新展开已归档方案","Reopen filed drafts") : t("先放下 · 收入方案历史","Set aside in history")}</button>}
          {batch && hidden !== batch.batchId && <FilmBatch next={()=>nav("script")} view={view} run={run} edit={key => {select(key); show("edit");}} />}
        </>}
      </fieldset>}
    </div>
  </div>;
}
