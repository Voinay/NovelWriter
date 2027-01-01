/** Explicit local handoff of a finished text. Reuses the protected manuscript importer; no generation. */
import { useRef, useState } from "react";
import { useI18n } from "../../i18n";
import { importExternalNovel } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";
import { availableSlug } from "../setup/invitation";
import type { AdaptationGoal } from "../../types/adaptation";
import type { CreationProfile } from "../../types";

type Props = {
  text: string;
  goal: AdaptationGoal;
  profile: CreationProfile;
  pending: boolean;
  otherText: boolean;
  lock: (busy: boolean) => void;
  close: () => void;
};

export function SingleText({ otherText, text, goal, profile, pending, lock, close }: Props) {
  const { t } = useI18n();
  const [title, setTitle] = useState("");
  const [slug, setSlug] = useState(availableSlug);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState(false);
  const select = useStudioStore(s => s.selectProject);
  const running = useRef(false);
  const stage = useStudioStore(s => s.setActiveStage);
  async function create(confirmed = false) {
    if (running.current || !text.trim() || !title.trim() || !slug.trim()) return;
    if (otherText && !confirmed) { setConfirm(true); return; }
    setConfirm(false);
    running.current = true;
    lock(true);
    setError("");
    try {
      const { data } = await importExternalNovel({
        slug: slug.trim(), seriesTitle: title.trim(), singleText: true, rawManuscript: text,
        profile: { ...profile, adaptationGoal: goal },
      });
      await select(data.slug);
      if (useStudioStore.getState().activeDetail?.overview.slug !== data.slug) {
        setError(t("单篇已建好，请从书架打开。","Created. Open it from the bookshelf."));
        return;
      }
      close();
      stage("script");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      running.current = false;
      lock(false);
    }
  }
  return <details className="ui-card p-3 text-sm">
    <summary className="cursor-pointer font-semibold text-[var(--studio-accent)]">{t("已有完整文字？直接做剧本和分镜","Finished text? Go straight to script and shots")}</summary>
    <p className="text-xs my-3 leading-relaxed">{t("把上面的正文保存为一个新作品，整篇作为一集。只带正文和改编目标，不带样稿、写法或当前选角。打开剧本台后由你决定何时编译。","Save the text as one episode in a new project. No examples, writing tips or cast are copied. Compile separately when ready.")}</p>
    <div className="flex gap-2 flex-wrap items-center">
      <input className="ui-input flex-1 min-w-36" placeholder={t("作品名称","Title")} aria-label={t("单篇名称","Title")}
        disabled={pending} value={title} onChange={e => setTitle(e.target.value)} />
      <input className="ui-input flex-1 min-w-36" aria-label={t("单篇英文标识","Project ID")} value={slug}
        disabled={pending} onChange={e => setSlug(e.target.value)} />
      <button type="button" className="ui-btn ui-btn--primary" disabled={pending || !title.trim() || !text.trim() || !slug.trim()}
        onClick={() => void create()}>{t("本地建稿，打开剧本台","Create locally & open script")}</button>
    </div>
    {confirm && <div role="alert" className="mt-3 p-3 rounded-lg bg-[var(--studio-warn-soft)]">
      {t("立项页还有其他文字。离开后可能丢失，请先存稿，或确认只用本篇。","Other unsaved setup text may be lost. Save it first or continue with this text only.")}
      <div className="mt-2 flex gap-2">
        <button type="button" className="ui-btn" onClick={() => setConfirm(false)}>{t("取消","Cancel")}</button>
        <button type="button" className="ui-btn ui-btn--danger" onClick={() => void create(true)}>{t("只用本篇建稿","Continue with this text")}</button>
      </div>
    </div>}
    {error && <p role="alert" className="text-xs text-[var(--studio-danger)] mt-2">{error}</p>}
  </details>;
}
