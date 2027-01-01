/** 预检与交付回执共用逐段参考清单，不显示实际媒体。 */
import { useI18n } from "../../i18n";
import type { ReferenceSummary } from "../../services/filmProductionService";
import type { useFilmPreflight } from "./useFilmPreflight";

export function ReferenceList({refs}: { refs: ReferenceSummary[] }) {
  const {t} = useI18n();
  return <details>
        <summary className="cursor-pointer">{t("逐段参考清单","References per task")} · {t("含待定妆卡","Includes pending cards")}</summary>
        <ol className="mt-2 space-y-2">
          {refs.map((r,i)=><li key={i}>
            <b>{i+1} · {r.shots.join(" / ")} · {t("计划用图","Planned images")} {r.images.length} · {t("音色","Voices")} {r.audio.length}
              {r.audioMs>0 && " ("+r.audioMs/1000+"s)"}</b>
            {!!r.images.length && <p>{r.images.join("、")}</p>}
            {!!r.pendingImages.length && <p className="text-[var(--studio-warn)]">{t("待补图","Images needed")} · {r.pendingImages.join("、")}</p>}
            {!!r.audio.length && <p>{t("声纹","Timbre")} · {r.audio.join("、")}</p>}
            {!!r.textOnly.length && <p>{t("仅文字","Text only")} · {r.textOnly.join("、")}</p>}
          </li>)}
        </ol>
      </details>;
}

export function FilmPreflight({ plan, error, refresh }: ReturnType<typeof useFilmPreflight>) {
  const {t} = useI18n();
  if (!plan && !error) return <p role="status">{t("正在本地核对分镜与素材…","Checking shots and references locally…")}</p>;
  const refs = plan?.references ?? [];
  const peak = (key: "images" | "audio") => refs.reduce((n, r) => Math.max(n, r[key].length), 0);
  return <div className="space-y-2 text-xs break-words">
    {error && <p role="alert" className="whitespace-pre-wrap text-[var(--studio-warn)]">{error}</p>}
    {plan && <>
      <p role="status">{t("本地预检","Local preview")} · {refs.length} {t("段","clips")} · {t("申请时长","Requested")} {plan.requestedSec}s
        {" · "}{t("单段上限","Clip limit")} {plan.maxSec}s
        {" · "}{t("图峰值","Peak images")} {peak("images")}/{plan.maxImages}
        {" · "}{t("音色峰值","Peak voices")} {peak("audio")}/{plan.maxAudios}</p>
      <p>{plan.resolution} · {t("画风","Style")} {plan.visualStyle || t("未指定","Unspecified")}
        {!!(plan.captionCount || plan.cardCount) && <> · {t("叠字","Captions")} {plan.captionCount} · {t("后期字卡","Title cards")} {plan.cardCount}</>}</p>
      <ReferenceList refs={refs}/>
      {plan.warnings.length > 0 && <details className="text-[var(--studio-warn)]">
        <summary className="cursor-pointer">{t("核对提示","Review notes")} · {plan.warnings.length}</summary>
        {plan.warnings.map((w,i) => <p key={i}>{w}</p>)}
      </details>}
    </>}
    <button type="button" className="ui-btn" onClick={refresh}>{t("重新核对","Check again")}</button>
  </div>;
}
