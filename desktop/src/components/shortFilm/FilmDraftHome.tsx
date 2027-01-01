/** 无章节的独立短片回到立项页时，只提供继续与新建，防止覆盖现有作品。 */
import { useI18n } from "../../i18n";
import { useStudioStore } from "../../store/useStudioStore";

export function FilmDraftHome({ title }: { title: string }) {
  const { t } = useI18n();
  const stage = useStudioStore(s => s.setActiveStage);
  const create = useStudioStore(s => s.startNewProjectDraft);
  return <section className="ui-card mx-auto mt-8 max-w-xl p-6 space-y-4">
    <p className="text-xs text-[var(--studio-muted)]">{t("短片方案 · 试用", "Short film · Preview")}</p>
    <h2 className="serif-heading text-xl break-words">{title}</h2>
    <p className="text-sm">{t("在选稿台修改想法、时长与改编范围，也可以直接使用自己的原稿。", "Adjust the brief, timing and permissions, or use your own writing.")}</p>
    <div className="flex gap-2">
      <button type="button" className="ui-btn ui-btn--primary" onClick={() => stage("novel")}>{t("继续选稿", "Continue")}</button>
      <button type="button" className="ui-btn" onClick={create}>{t("另建作品", "New project")}</button>
    </div>
  </section>;
}
