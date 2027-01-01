/** 可跳过模型直接导入剧本，剧本改动先保存再更新分镜。 */
import { confirmFilm } from "./filmConfirm";
import { useState } from "react";
import { useI18n } from "../../i18n";
import { filmProduction as api } from "../../services/filmProductionService";
import type { FilmProductionState } from "../../types/filmProduction";
import type { ShortFilmWorkspaceState } from "../../types/shortFilm";
import { filmView } from "./filmState";
import { SkillPreview } from "./FilmSkills";
import { useFilmUnsaved } from "./useFilmWorkspace";
import type { Submit } from "./useProduction";
import { FilmHistory } from "./FilmHistory";

interface Props {
  view: ShortFilmWorkspaceState; state: FilmProductionState; submit:Submit;
  importing:boolean; openImport:()=>void;
}

export function FilmScript({view, state, submit, importing, openImport}: Props) {
  const {t} = useI18n();
  const c = view.latestCommission!;
  const {slug, activeScript: script, activeStoryboard: board, staleness} = state;
  const {selection, synced, editable, canGenerate} = filmView(view);
  const source = selection && !view.selectionOutdated && synced ? selection : null;
  const original = importing ? c.rawRequest : script?.scriptText ?? "";
  const name = (importing ? c.title : script?.title) || source?.workingTitle || c.title || slug;
  const [text, edit] = useState(original);
  const [title, rename] = useState(name);
  const [note, change] = useState("");
  const dirty = text !== original || name !== title;
  useFilmUnsaved(dirty);
  const stale = staleness.scriptStaleForSelection || staleness.briefOutdated;
  const canSave = editable && synced && !!text.trim() && !!title.trim();
  const existing = !!script;
  const replace = async () => !existing || await confirmFilm(t, t("启用新版剧本？现有版本会保留，分镜需按需更新。","Activate a new script and keep the current version? You can update the shots later."));
  return <div className="space-y-4 text-sm">
    {!importing && source && <section className="ui-card p-4 space-y-3">
      <details open={!script || stale}>
        <summary className="cursor-pointer font-semibold">{t("选稿","Chosen draft")} · {source.workingTitle || source.ideaLine || source.candidateRev}</summary>
        <p className="mt-2 whitespace-pre-wrap break-words leading-7">{source.synopsis}</p>
      </details>
      <SkillPreview value={state.skillEvaluations.writer} />
      <div className="flex flex-wrap gap-2">
        <input className="ui-input flex-1 min-w-44" placeholder={t("给编剧的意见（可选）","Optional notes for the writer")}
          value={note} onChange={e => change(e.target.value)} />
        <button type="button" disabled={!canGenerate || dirty} className={"ui-btn " + (!script || stale ? "ui-btn--primary" : "")}
          onClick={async () => { if (await replace()) void submit(() => api.generate({slug, expectedCommissionRev:c.revision,
            expectedSelectionId:source.selectionId,userNote:note.trim() || null}), t("正在编剧…","Writing script…"), "script"); }}>
          {script ? t("从选稿更新剧本","Update from selection") : t("生成短片剧本","Write script")}</button>
      </div>
    </section>}
    {!importing && !script && <div className="flex flex-wrap gap-3 items-center">
      {!source && <span>{t("先选定一个故事，或直接导入剧本。","Select a story or bring your script.")}</span>}
      <button className="ui-btn" disabled={!synced || !editable} onClick={openImport}>{t("已有剧本，跳过编剧","Import my script")}</button>
    </div>}
    {(script || importing) && <section className="ui-card p-4 space-y-3">
      <div className="flex flex-wrap items-center gap-3">
        <label className="text-xs font-semibold">{importing ? t("导入剧本","Import script") : t("剧本","Script") + " v" + script?.scriptRev}</label>
        <input className="ui-input flex-1" aria-label={t("片名","Title")} value={title} onChange={e => rename(e.target.value)} />
        {!importing && script?.sourceAnchor.sourceKind === "imported_script" && <span className="text-xs">{t("独立导入","Imported")}</span>}
      </div>
      {importing && <p>{t("已带入立项原文。可直接替换为完整剧本，保存后无需选稿。","Replace the brief below with your script if needed. No selection required.")}</p>}
      <textarea rows={16} aria-label={t("剧本全文","Script text")} className="ui-textarea w-full leading-7" value={text} onChange={e => edit(e.target.value)}/>
      <div className="flex flex-wrap gap-3 items-center">
        <button type="button" className={"ui-btn " + (dirty || importing ? "ui-btn--primary" : "")}
          disabled={!canSave || (!importing && !dirty)} onClick={async () => {
            if (importing && !await replace()) return;
            const body = {slug, title, scriptText:text};
            void submit(() => importing ? api.import({...body,expectedCommissionRev:c.revision,expectedActiveScriptRev:script?.scriptRev ?? null}) :
              api.save({...body,guard:{expectedRev:script!.scriptRev,expectedContentSha256:script!.contentSha256}}),
            t("保存剧本…","Saving script…"), "script");
          }}>{importing ? t("采用此剧本 · 免费","Use this script · Free") : t("保存新版剧本","Save revision")}</button>
        {dirty && <button className="ui-btn text-xs" onClick={() => {edit(original);rename(name);}}>{t("撤销本次修改","Reset edits")}</button>}
        {!importing && script && script.sourceAnchor.sourceKind === "imported_script" && stale && synced &&
          <button className="ui-btn" disabled={!canSave || dirty} onClick={async ()=>{
            if (await confirmFilm(t, t("已核对最新委托，沿用当前剧本并另存新版？旧版与分镜都会保留。",
              "Keep this script for the revised brief? The earlier versions remain available."))) {
              void submit(()=>api.import({slug,title,scriptText:text,expectedCommissionRev:c.revision,
                expectedActiveScriptRev:script.scriptRev}),t("保存新版…","Saving…"),"script");
            }
          }}>{t("按新委托沿用剧本","Keep script for new brief")}</button>}
        {!importing && script && <button disabled={dirty || stale || !canGenerate} className="ui-btn ui-btn--primary ml-auto" onClick={async () => {
          if (board && !await confirmFilm(t, t("按当前剧本重新做分镜？原分镜保留在历史中。","Create new shots and retain the previous version?"))) return;
          void submit(() => api.direct({slug,expectedScriptRev:script.scriptRev,expectedScriptSha256:script.contentSha256}),
            t("导演正在取舍内容、安排分镜…","Directing shots…"),"storyboard");
        }}>{board ? t("更新分镜","Update shots") : t("生成导演分镜","Direct shots")}</button>}
      </div>
      {!importing && <SkillPreview value={state.skillEvaluations.director}/>}
    </section>}
    {!importing && <FilmHistory state={state} submit={submit} kind="script" disabled={dirty} canGenerate={canGenerate}/>}
  </div>;
}
