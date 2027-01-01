/** 一份原稿可以直接用。改编权限与生成份数独立，调用模型的按钮显示费用边界。 */
import { confirmFilm } from "./filmConfirm";
import { useState } from "react";
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import { goals, validGoal } from "../../types/adaptation";
import type { ShortFilmPitchMode, ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import { useFilmUnsaved } from "./useFilmWorkspace";
import { commissionForm, filmView, scopes } from "./filmState";
import type { FilmRun } from "./useFilmWorkspace";

interface Props { view: Film; run: FilmRun; customize: () => void; original: () => void; script: () => void }

export function FilmOptions({ view, run, customize, original, script }: Props) {
  const { t } = useI18n();
  const c = view.latestCommission!;
  const { synced, editable, canGenerate } = filmView(view);
  const { briefSync: sync } = view;
  const [mode, setMode] = useState<ShortFilmPitchMode>("single_fast");
  const [note, setNote] = useState("");
  const faithful = c.authScope === "fidelity";
  const goal = validGoal(c.deliveryGoal) ? goals[c.deliveryGoal] : goals.short;
  const target = c.targetDurationSec;
  const timing = !target ? t("时长自动","Auto timing") : target + t(" 秒"," s") +
    (c.durationMode === "exact" ? t("正好"," exact") : c.durationMode === "ceiling" ? t("以内"," max") : t("左右"," approx."));
  const message = sync.message ?? t("活动要求有变化，请先核对。","Review changes to the campaign brief.");
  return <section className="ui-card p-4 sm:p-5 space-y-3 text-sm">
    <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--studio-muted)]">
      <span>{t("委托","Brief")} v{c.revision} · {t(goal[0],goal[1])} · {timing}</span>
      {c.ipBinding && <span>· {c.ipBinding.ipName}</span>}
      {sync.linked && <span>· Brief v{sync.linkedBriefRev}</span>}
      <button type="button" className="ui-btn ml-auto text-xs" disabled={!editable || !synced} onClick={customize}>
        {t("修改想法、材料与时长","Edit idea, sources and timing")}</button>
    </div>
    <p className="max-h-40 ui-scroll whitespace-pre-wrap break-words leading-6">{c.rawRequest}</p>
    {(c.materials.length > 0 || c.enabledSkillIds.length > 0) && <details className="text-xs">
      <summary className="cursor-pointer">{t("随稿材料与技能","Sources and skills")}</summary>
      {c.materials.map(r => <p className="whitespace-pre-wrap py-2" key={r.materialId}><b>{r.label}</b> {r.content}</p>)}
      <p>{c.enabledSkillIds.join(" · ")}</p>
    </details>}
    {!synced && <div className="space-y-2 text-[var(--studio-warn)]" role="alert">
      <p>{message}</p>
      {editable && sync.latestBriefValid && sync.latestBriefRev && <button type="button" className="ui-btn" onClick={async () => {
        if (await confirmFilm(t, t("引用最新活动要求并另存委托？旧选稿会保留供核对。","Link the latest campaign brief? Prior drafts will remain available."))) {
          void run(() => shortFilm.save({...commissionForm(view), syncLatestBrief:true, expectedBriefRev: sync.latestBriefRev}), t("正在同步…","Syncing…"));
        }
      }}>{t("同步活动要求","Sync campaign")} v{sync.latestBriefRev}</button>}
    </div>}
    {synced && <div className="flex flex-wrap items-center gap-2 text-xs border-t border-[var(--studio-border)] pt-3">
      <span className="font-semibold">{t("改编范围","Permission")}</span>
      {Object.entries(scopes).map(([id, words]) => <button type="button" key={id} aria-pressed={id === c.authScope}
        className={"ui-btn text-xs " + (id === c.authScope ? "ui-btn--primary" : "")} disabled={!editable}
        onClick={async () => {
          if (id === c.authScope) return;
          if (view.batches.length && !await confirmFilm(t, t("更改授权会生成新委托，旧方案保留供回看。继续吗？","Create a new brief with these permissions and keep the old drafts?"))) return;
          void run(() => shortFilm.save({...commissionForm(view), authScope: id as typeof c.authScope}), t("保存授权…","Saving permission…"));
        }}>{t(words[0], words[1])}</button>)}
    </div>}
    {synced && <div className="flex flex-wrap gap-2 items-center">
      {!faithful && <select disabled={!canGenerate} className="ui-select w-auto text-xs" value={mode}
        aria-label={t("创意数量","Number of directions")} onChange={e => setMode(e.target.value as ShortFilmPitchMode)}>
        <option value="single_fast">{t("直接做一版","One direction")}</option>
        <option value="dual_compare">{t("两个不同方向","Two directions")}</option>
        <option value="triple_deep">{t("三个不同方向","Three directions")}</option>
      </select>}
      <button type="button" className="ui-btn ui-btn--primary" disabled={!canGenerate}
        onClick={async () => {
          const ok = await run(() => shortFilm.generate({slug:view.slug, mode: faithful ? "fidelity_only" : mode,
            expectedCommissionRev:c.revision, userNote:note.trim() || null}), t("正在创作完整梗概…","Developing the synopsis…"));
          if (ok) setNote("");
        }}>{faithful ? t("整理成梗概","Organize synopsis") : mode === "single_fast" ? t("生成一稿","Develop one idea") : t("生成备选方案","Develop alternatives")}</button>
      <button type="button" className="ui-btn" disabled={!editable} onClick={original}>{t("用已有故事","Use my story")}</button>
      <button type="button" className="ui-btn" disabled={!editable} onClick={script}>{t("用已有剧本","Use my script")}</button>
      <span className="text-xs text-[var(--studio-muted)]">{t("生成、整理可能计费。导入已有故事或剧本免费。","Generation or organizing uses one model call and may incur a charge.")}</span>
    </div>}
    {view.batches.length > 0 && synced && <input value={note} onChange={e => setNote(e.target.value)} className="ui-input text-xs w-full"
      placeholder={t("给下一组的一句话（可选，只影响当次生成）","Optional direction for the next batch only")} />}
  </section>;
}

export function UseOriginal({view, run, close}: {view: Film; run: FilmRun; close: (adopted: boolean) => void}) {
  const { t } = useI18n();
  const c = view.latestCommission!;
  const [text, edit] = useState(c.rawRequest);
  const dirty = text !== c.rawRequest;
  useFilmUnsaved(dirty);
  return <section className="ui-card p-5 space-y-3">
    <label className="block font-semibold">{t("确认用作选稿的原文","Confirm the exact source")}
      <textarea rows={12} className="ui-textarea w-full" value={text} onChange={e => edit(e.target.value)} /></label>
    <p className="text-xs">{t("可粘贴已有故事或梗概。只保存到短片选稿，不会写入正文或替换商业批准。","Paste a story or synopsis. Only the film selection changes. Chapters and approvals stay intact.")}</p>
    <div className="flex gap-2">
      <button type="button" disabled={!text.trim()} className="ui-btn ui-btn--primary" onClick={async () => {
        if (await run(() => shortFilm.useOriginal({ slug:view.slug, expectedCommissionRev:c.revision, synopsis:text, selectImmediately:true }),
          t("保存原稿…","Saving…"))) close(true);
      }}>{t("保存并采用原稿","Save and use source")}</button>
      <button type="button" className="ui-btn" onClick={async () => {
        if (!dirty || await confirmFilm(t, t("放弃未保存的文字？", "Discard unsaved text?"))) close(false);
      }}>{t("取消","Cancel")}</button>
    </div>
  </section>;
}
