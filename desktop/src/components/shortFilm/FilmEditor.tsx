/** 一次只编辑一份候选。暂存内容与服务端版本分离，采用和恢复必须回到已保存的卡片。 */
import { confirmFilm } from "./filmConfirm";
import { useState } from "react";
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import { useFilmUnsaved } from "./useFilmWorkspace";
import type { ShortFilmBatch, ShortFilmCandidate } from "../../types/shortFilm";
import { getEditorSessionId } from "../campaign/pitchDraftCache";
import { candidateRef } from "./filmState";
import { belongsToEditor, forgetDraft, readDraft, saveDraft } from "./filmDraftCache";
import type { FilmRun } from "./useFilmWorkspace";

interface Props {
  slug: string;
  batch: ShortFilmBatch;
  card: ShortFilmCandidate;
  run: FilmRun;
  close: () => void;
}

function draftValue(value?: string) {
  try {
    const item = JSON.parse(value ?? "null");
    if (typeof item?.workingTitle === "string" && typeof item?.ideaLine === "string" && typeof item?.synopsis === "string") {
      return { workingTitle: String(item.workingTitle), ideaLine: String(item.ideaLine), synopsis: String(item.synopsis) };
    }
  } catch { return null; }
  return null;
}

export function FilmEditor({ slug, batch, card, run, close }: Props) {
  const { t } = useI18n();
  const key = { slug, commission: batch.commissionRev, batch: batch.batchId, candidate: card.candidateId,
    baseline: card.candidateRev + "-" + card.contentSha256 };
  const [session] = useState(getEditorSessionId);
  const [saved, track] = useState(() => readDraft(key, session));
  const [fallback, setFallback] = useState(() => belongsToEditor(saved, key, session) ? null : saved);
  const original = { workingTitle: card.workingTitle ?? "", ideaLine: card.ideaLine ?? "", synopsis: card.synopsis };
  const [value, set] = useState(() => fallback ? original : draftValue(saved?.value) ?? original);
  const dirty = JSON.stringify(value) !== JSON.stringify(original);
  const cached = saved?.value === JSON.stringify(value) && belongsToEditor(saved, key, session);
  useFilmUnsaved(dirty, cached);
  const change = (next: typeof original) => {
    set(next);
    if (JSON.stringify(next) === JSON.stringify(original)) {
      if (belongsToEditor(saved, key, session)) forgetDraft(saved);
      track(null);
    } else {
      track(saveDraft(key, session, JSON.stringify(next)));
    }
  };
  const finish = () => {
    if (belongsToEditor(saved, key, session)) forgetDraft(saved);
    close();
  };
  return <section className="ui-card p-5 space-y-4 text-sm">
    <h3 className="font-semibold">{card.slotLabel} · v{card.candidateRev} · {t("编辑副本", "Edit a copy")}</h3>
    {fallback && <details className="text-[var(--studio-warn)]">
      <summary>{fallback.baseline === key.baseline
        ? t("找到另一次编辑的暂存稿，展开查看或恢复", "A draft from another session is available.")
        : t("本地暂存来自不同版本，展开复制需要的文字", "A local draft belongs to another version. Expand to copy.")}</summary>
      <pre className="whitespace-pre-wrap">{Object.values(draftValue(fallback.value) ?? {}).join("\n")}</pre>
      {fallback.baseline === key.baseline && !dirty && <button type="button" className="ui-btn" onClick={() => {
        const prior = draftValue(fallback.value);
        if (prior) { change(prior); setFallback(null); }
      }}>{t("恢复到当前副本", "Restore a copy")}</button>}
      <button type="button" className="ui-btn" onClick={async () => {
        if (await confirmFilm(t, t("删除这份旧暂存？", "Remove this older local copy?"))) {
          forgetDraft(fallback); setFallback(null);
        }
      }}>{t("清除旧暂存", "Remove older draft")}</button>
    </details>}
    <label className="block">{t("片名（可选）","Title (optional)")}
      <input className="ui-input w-full" value={value.workingTitle} onChange={e => change({...value, workingTitle: e.target.value})} />
    </label>
    <label className="block">{t("创意（可选）","Premise (optional)")}
      <input className="ui-input w-full" value={value.ideaLine} onChange={e => change({...value, ideaLine: e.target.value})} />
    </label>
    <label className="block">{t("剧情梗概或原文","Synopsis or source")}
      <textarea className="ui-textarea w-full leading-7" rows={12} value={value.synopsis} onChange={e => change({...value, synopsis: e.target.value})} />
    </label>
    {dirty && <p role="status" className="text-xs">{cached
      ? t("已暂存在本机。保存新版本后，旧推荐不再适用，已选稿仍保留原文。","Saved locally. The new version needs a fresh review. Earlier selections remain intact.")
      : t("本地暂存失败，离开会丢失修改，请先保存或复制。", "Local draft failed. Save or copy before leaving.")}</p>}
    <div className="flex gap-2">
      <button type="button" disabled={!dirty || !value.synopsis.trim()} className="ui-btn ui-btn--primary" onClick={async () => {
        if (await run(() => shortFilm.update({ ...candidateRef(slug, batch, card), ...value }), t("保存中…", "Saving…"))) finish();
      }}>{t("保存为新版本","Save new version")}</button>
      <button type="button" className="ui-btn" onClick={async () => {
        if (!dirty || await confirmFilm(t, t("放弃当前修改和这份本地暂存？", "Discard changes and this local draft?"))) finish();
      }}>{t("取消编辑", "Cancel")}</button>
    </div>
  </section>;
}
