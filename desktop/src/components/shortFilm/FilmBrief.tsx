/** 创作委托与用户授权分开保存。版本化活动通过同步引用，短片端不回写活动条款。 */
import { confirmFilm } from "./filmConfirm";
import { useState } from "react";
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import type { ShortFilmAuthScope, ShortFilmConstraints, ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import { DurationField } from "../script/DurationField";
import { FilmSkills } from "./FilmSkills";
import { GoalPicker } from "../inspiration/GoalPicker";
import { useFilmUnsaved } from "./useFilmWorkspace";
import { commissionForm, scopes } from "./filmState";
import type { FilmRun } from "./useFilmWorkspace";

const limits = {
  hardKeep: ["必须保留", "Must keep"],
  accurateIfCited: ["用到时要准确", "Accurate if cited"],
  creativeFreedom: ["可以自由创作", "Free to invent"],
  explicitlyRevoked: ["已撤销的要求", "Withdrawn requirements"],
} as const;
const sounds = {
  noDialogue: ["无对白", "No dialogue"], noCharacterVoice: ["无角色发声", "No character voices"],
  noNarration: ["无旁白", "No narration"], noSfx: ["无音效", "No effects"],
} as const;

function Scope({value, change}: {value: ShortFilmAuthScope; change: (v: ShortFilmAuthScope) => void}) {
  const { t } = useI18n();
  return <label className="flex flex-wrap items-center gap-2 text-xs">
    {t("允许怎样改编", "Adaptation permission")}
    <select value={value} onChange={e => change(e.target.value as ShortFilmAuthScope)} className="ui-select text-xs">
      {Object.entries(scopes).map(([id, names]) => <option key={id} value={id}>{t(names[0], names[1])}</option>)}
    </select>
  </label>;
}

interface LinkProps { slug: string; initialText?: string; briefRev?: number; run: FilmRun }
export function LinkFilm({ slug, initialText, briefRev, run }: LinkProps) {
  const { t } = useI18n();
  const [scope, change] = useState<ShortFilmAuthScope>("fidelity");
  const [raw, edit] = useState(initialText ?? "");
  useFilmUnsaved(raw !== (initialText ?? "") || scope !== "fidelity");
  return <section className="ui-card p-5 space-y-4 text-sm">
    <h3 className="font-semibold">{briefRev ? t("沿用已保存的活动要求", "Use saved campaign brief") + " · v" + briefRev :
      t("为现有作品另存短片想法", "Start a film alongside this work")}</h3>
    <p>{t("原作品与批准状态保留。只保存本次委托，无需调用模型。", "Keep the original work and approvals. Saving does not call a model.")}</p>
    {!briefRev && <label className="block">{t("想法或原文", "Idea or source")}
      <textarea rows={6} className="ui-textarea w-full" value={raw} onChange={e => edit(e.target.value)} /></label>}
    {briefRev && <p className="whitespace-pre-wrap">{initialText}</p>}
    <Scope value={scope} change={change} />
    <button type="button" className="ui-btn ui-btn--primary" disabled={!briefRev && !raw.trim()}
      onClick={() => void run(() => shortFilm.open({ slug, authScope: scope, expectedBriefRev: briefRev,
        rawRequestOverride: briefRev ? null : raw }), t("保存委托…","Saving…"))}>
      {t("进入短片选稿", "Start planning")}</button>
  </section>;
}

export function FilmBrief({ view, run, close }: {view: Film; run: FilmRun; close: () => void}) {
  const { t } = useI18n();
  const original = commissionForm(view);
  const [data, set] = useState(original);
  const [rules, update] = useState(() => Object.fromEntries(Object.entries(original.constraints ?? {}).map(([k, v]) => [k, v.join("\n")])));
  const rows = data.materials ?? [];
  const linked = view.briefSync.linked;
  const constraints = Object.fromEntries(Object.entries(rules).map(([key, text]) => [key, text.split("\n").map(s => s.trim()).filter(Boolean)]));
  const dirty = JSON.stringify({...data, constraints}) !== JSON.stringify(original);
  useFilmUnsaved(dirty);
  const sound = data.sound ?? {noDialogue: false, noCharacterVoice: false, noNarration: false, noSfx: false, requireSpokenPitch: false};
  return <section className="ui-card p-5 space-y-4 text-sm">
    <div className="flex flex-wrap justify-between items-center gap-3">
      <h3 className="font-semibold">{t("修改短片委托","Edit film brief")} · v{original.expectedRev}</h3>
      <Scope value={data.authScope} change={authScope => set({...data, authScope})} />
    </div>
    <label className="block">{t("想表达什么","What should the audience take away?")}
      <textarea rows={5} className="ui-textarea w-full" value={data.rawRequest} onChange={e => set({...data, rawRequest: e.target.value})} />
    </label>
    {linked && <p className="text-xs">{t("活动的目标、时长和声音要求请回到 Brief 修改并同步。","Edit timing, sound and purpose in the campaign brief, then sync.")}</p>}
    <GoalPicker context="short" disabled={linked} value={data.deliveryGoal ?? undefined} change={deliveryGoal => set({...data, deliveryGoal})}/>
    <DurationField single disabled={linked} value={data.targetDurationSec ? {seconds: data.targetDurationSec, mode: data.durationMode ?? "ceiling"} : undefined}
      change={v => set({...data, targetDurationSec: v?.seconds ?? 0, durationMode: v?.mode ?? null})} />
    <div className="flex flex-wrap gap-4 text-xs">
      {(Object.keys(sounds) as (keyof typeof sounds)[]).map(key => <label className="inline-flex gap-1" key={key}>
        <input type="checkbox" disabled={linked} checked={sound[key]} onChange={e => set({...data, sound:{...sound, [key]:e.target.checked}})} />
        {t(sounds[key][0], sounds[key][1])}</label>)}
    </div>
    <FilmSkills slug={view.slug} ids={data.enabledSkillIds ?? []} change={enabledSkillIds => set({...data, enabledSkillIds})}/>
    <details className="space-y-3" open={rows.length > 0 || undefined}>
      <summary className="cursor-pointer">{t("补充材料与创作边界（可选）", "Source materials and limits (optional)")}</summary>
      <p className="text-xs">{t("生成时会把这些文字交给模型。只添加可用于创作的资料。", "Only include material you can share with the model.")}</p>
      {rows.map((row, i) => <div className="space-y-2" key={i}>
        <div className="flex gap-2">
          <input className="ui-input flex-1" aria-label={t("资料名","Label")} value={row.label}
            onChange={e => set({...data, materials: rows.map((r,n) => i === n ? {...r,label:e.target.value} : r)})} />
          <button type="button" className="ui-btn text-xs" onClick={() => set({...data, materials: rows.filter((_,n) => n !== i)})}>{t("移除", "Remove")}</button>
        </div>
        <textarea aria-label={t("原始材料","Material")} className="ui-textarea w-full" rows={4} value={row.content}
          onChange={e => set({...data, materials: rows.map((r,n) => i === n ? {...r,content:e.target.value} : r)})} />
      </div>)}
      <button type="button" className="ui-btn text-xs" onClick={() => set({...data, materials: [...rows,
        {label: t("材料","Source") + " " + (rows.length+1), kind:"source_text", content:""}]})}>{t("添加材料","Add material")}</button>
      <div className="grid gap-3 sm:grid-cols-2 text-xs">
        {(Object.keys(limits) as (keyof ShortFilmConstraints)[]).map(k => <label key={k}>{t(limits[k][0], limits[k][1])}
          <textarea rows={2} className="ui-textarea w-full" placeholder={t("一行一项","One per line")} value={rules[k] ?? ""}
            onChange={e => update({...rules, [k]: e.target.value})} /></label>)}
      </div>
    </details>
    <p className="text-xs">{t("保存后旧方案可回看，重新选稿由你决定。","Saving keeps prior drafts. You decide when to choose again.")}</p>
    <div className="flex gap-2">
      <button type="button" className="ui-btn ui-btn--primary" disabled={!data.rawRequest.trim() || !dirty || rows.some(r => !r.content.trim())}
        onClick={async () => { if (await run(() => shortFilm.save({...data, constraints}), t("保存委托…", "Saving…"))) close(); }}>
        {t("保存新版本", "Save new version")}</button>
      <button type="button" className="ui-btn" onClick={async () => {
        if (!dirty || await confirmFilm(t, t("放弃未保存的修改？", "Discard unsaved changes?"))) close();
      }}>{t("取消","Cancel")}</button>
    </div>
  </section>;
}
