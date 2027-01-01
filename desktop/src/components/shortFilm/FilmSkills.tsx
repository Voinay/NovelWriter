/** 不变更全局/小说偏好。委托选用与岗位实际生效分别展示。 */
import { useEffect, useState } from "react";
import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import type { SkillSummary } from "../../types";
import type { ShortFilmSkillEvaluation } from "../../types/filmProduction";

export function FilmSkills({ slug, ids, change }: { slug: string; ids: string[]; change: (ids: string[]) => void }) {
  const { t } = useI18n();
  const [list, set] = useState<SkillSummary[]>([]);
  const [error, show] = useState("");
  const [search, find] = useState("");
  useEffect(() => {
    let live = true;
    skillsService.listSkills(slug).then(items => { if (live) set(items); })
      .catch(e => { if (live) show(String(e)); });
    return () => { live = false; };
  }, [slug]);
  return <details className="space-y-2">
    <summary className="cursor-pointer">{t("本片创作技法","Skills for this film")} · {ids.length} / 5</summary>
    <p className="text-xs">{t("本片最多选 5 项。保存后可查看各环节实际采用和跳过的技法。","Choose up to 5 for this film. Check each role after saving.")}</p>
    {error && <p role="alert">{error}</p>}
    <input className="ui-input w-full" value={search} onChange={e => find(e.target.value)} placeholder={t("查找技法","Find a skill")} />
    <div className="ui-scroll max-h-60 space-y-2">
      {ids.filter(id => !list.some(s => s.id === id)).map(id =>
        <button className="ui-btn text-xs" key={id} onClick={() => change(ids.filter(x => x !== id))}>{id} ×</button>)}
      {list.filter(s => (s.name + s.id + s.description).toLowerCase().includes(search.trim().toLowerCase())).map(s =>
        <label className="flex gap-2 text-xs items-start" key={s.id}>
          <input type="checkbox" disabled={ids.length>=5 && !ids.includes(s.id)} checked={ids.includes(s.id)} onChange={e =>
            change(e.target.checked ? [...ids, s.id] : ids.filter(id => id !== s.id))}/>
          <span><b>{s.name}</b> · {s.description}</span>
        </label>)}
    </div>
  </details>;
}

export function SkillPreview({value}: {value?: ShortFilmSkillEvaluation}) {
  const {t} = useI18n();
  if (!value) return null;
  const job = value.role === "director" ? t("导演","Director") : value.role === "writer" ? t("编剧","Writer") : t("创意","Idea");
  return <details className="text-xs leading-6 break-words text-[var(--studio-muted)]">
    <summary className="cursor-pointer">{job} · {t("将采用","Enabled")} {value.injectedIds.length} · {t("跳过","Skipped")} {value.skipped.length}</summary>
    <p>{value.injectedIds.join(" · ") || t("本环节不附加技法", "No extra skills for this step")}</p>
    {value.truncatedIds.length > 0 && <p>{t("部分节选","Excerpted")} · {value.truncatedIds.join(", ")}</p>}
    {value.skipped.map(s => <p key={s.id}>{s.name || s.id} · {s.reasonText}</p>)}
  </details>;
}
