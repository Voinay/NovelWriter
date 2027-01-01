/** 每个动作都由制片人触发，不自动采用模型回稿。 */
import {useState} from "react";
import {useI18n} from "../../i18n";
import {shortFilm} from "../../services/shortFilmService";
import type {ShortFilmCandidate, ShortFilmWorkspaceState} from "../../types/shortFilm";
import {candidateRef} from "./filmState";
import type {FilmRun} from "./useFilmWorkspace";

export function FilmFollowUp({view, card, run}: {
  view: ShortFilmWorkspaceState; card: ShortFilmCandidate; run: FilmRun;
}) {
  const {t} = useI18n();
  const [kind, setKind] = useState<"refine"|"switch">();
  const [note, change] = useState("");
  const batch = view.activeBatch!;
  const c = view.latestCommission!;
  const current = candidateRef(view.slug, batch, card);
  const refine = kind === "refine";
  return <div className="space-y-2">
    <div className="flex gap-2 flex-wrap">
      <button type="button" className="ui-btn text-xs" onClick={() => setKind("refine")}>{t("按意见微调","Refine")}</button>
      {c.authScope !== "fidelity" && <button type="button" className="ui-btn text-xs"
        onClick={() => setKind("switch")}>{t("换个方向","Try another direction")}</button>}
    </div>
    {kind && <>
      <textarea className="ui-textarea w-full text-sm" rows={3} value={note} onChange={e => change(e.target.value)}
        placeholder={refine ? t("希望修改哪里？其余内容尽量保留。","What should change? Keep the rest.") :
          t("想避开什么，或想尝试什么？可留空。","Anything to avoid or try? Optional.")} />
      <p className="text-xs">{refine ? t("根据这一稿局部调整，原稿保留。","Only edit this draft. The original remains.") :
        t("仅参照前案的一句话，保留原委托。","Use only a short reminder of the old idea and the original brief.")}</p>
      <div className="flex gap-2">
        <button type="button" className="ui-btn ui-btn--primary text-xs" disabled={refine && !note.trim()}
          onClick={() => void run(() => refine ? shortFilm.refine({...current,instruction:note.trim(),expectedCommissionRev:c.revision}) :
            shortFilm.rethink({slug:view.slug,expectedCommissionRev:c.revision,avoidNote:note.trim() || null,
              previousIdeaSummaries:batch.candidates.map(x => x.ideaLine || x.workingTitle || x.synopsis.split(/[。！？\n]/)[0])}),
          t("正在创作新稿…","Creating another draft…"))}>{t("另出一稿 · 可能计费","New draft · May incur fees")}</button>
        <button type="button" className="ui-btn text-xs" onClick={() => setKind(undefined)}>{t("取消","Cancel")}</button>
      </div>
    </>}
  </div>;
}
