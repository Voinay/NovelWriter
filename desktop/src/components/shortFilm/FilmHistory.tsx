/** 审读绑定当前版本，只提建议。恢复历史时追加修订，禁止覆盖未保存编辑。 */
import { confirmFilm } from "./filmConfirm";
import { useI18n } from "../../i18n";
import { filmProduction as api } from "../../services/filmProductionService";
import type { FilmProductionState } from "../../types/filmProduction";
import {displayStamp} from "./filmState";
import type { Submit } from "./useProduction";

export function FilmHistory({state:s, kind, disabled, canGenerate, submit}: {
  state: FilmProductionState; kind:"script"|"storyboard"; disabled:boolean; canGenerate:boolean; submit: Submit;
}) {
  const {t} = useI18n();
  const target = kind === "script" ? s.activeScript : s.activeStoryboard;
  const rev = kind === "script" ? s.activeScript?.scriptRev : s.activeStoryboard?.storyboardRev;
  const history = kind === "script" ? s.scriptRevisions : s.storyboardRevisions;
  const reviews = s.reviews.filter(r => r.targetKind === kind && r.targetRev === rev &&
    !r.staleAfterEdit && r.targetContentSha256 === target?.contentSha256);
  const args = {slug:s.slug, targetKind:kind};
  if (!target && !history.length) return null;
  return <div className="text-xs space-y-3">
    {target && <div className="flex gap-2 flex-wrap items-center">
      <button className="ui-btn text-xs" disabled={!canGenerate || disabled}
        onClick={() => void submit(() => api.review({...args, expectedRev:rev, expectedContentSha256:target.contentSha256}),
          t("独立审读中…","Reviewing…"))}>{t("请模型审读","Request review")}</button>
      <span>{t("仅给建议，不改稿。","Suggestions only. No changes.")}</span>
    </div>}
    {reviews.map(r => <details key={r.reviewId} open className="ui-card p-4 leading-6">
      <summary className="cursor-pointer font-semibold">{r.overallSummary}</summary>
      {r.strengths.map((text,i) => <p key={i}>{text}</p>)}
      {r.findings.map((f,i) => <div className="mt-2" key={i}>
        <b>{f.location} · {f.summary}</b><p>{f.evidence}</p><p>{f.suggestion}</p>
      </div>)}
    </details>)}
    {history.length > 0 && <details>
      <summary className="cursor-pointer">{t("版本记录","History")} · {history.length}</summary>
      {history.map(item => {
        const number = "scriptRev" in item ? item.scriptRev : item.storyboardRev;
        return <div key={number} className="flex flex-wrap gap-3 items-center mt-2">
          <b>v{number}</b>{displayStamp(item.createdAt)}
          {item.staleBranch && t("旧来源分支","Earlier source")}
          {item.editedByUser && t("手改","Manual edit")}
          {item.isActive ? t("当前","Current") : <button disabled={disabled} className="ui-btn text-xs" onClick={async () => {
            if (await confirmFilm(t, t("将此版另存为新版本并启用？","Restore this as a new active revision?")))
              void submit(() => api.restore({...args,targetRev:number}), t("正在恢复…","Restoring…"), kind);
          }}>{t("恢复为新版","Restore as new")}</button>}
        </div>;
      })}
    </details>}
  </div>;
}
