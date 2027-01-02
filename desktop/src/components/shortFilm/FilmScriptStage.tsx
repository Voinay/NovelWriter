/**
 * FilmScriptStage.tsx —— 短片「剧本与导演分镜」工作台（挂接于顶层 script 路由）。
 *
 * 允许在未选稿时直接导入已有剧本，不强制逐关闯关；复用 FilmScript 与 FilmBoard 并共享跨台会话。
 */

import { useI18n } from "../../i18n";
import { confirmLeaveUnsavedAsync } from "../../store/unsavedGuard";
import { useStudioStore } from "../../store/useStudioStore";
import { FilmBoard } from "./FilmBoard";
import { FilmScript } from "./FilmScript";
import { filmView } from "./filmState";
import type { Submit } from "./useProduction";

export function FilmScriptStage({ slug }: { slug: string }) {
  const { t } = useI18n();
  const view = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmWorkspace : null));
  const state = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmProduction : null));
  const busy = useStudioStore((s) => s.filmBusy);
  const error = useStudioStore((s) => s.filmError);
  const page = useStudioStore((s) => s.filmScriptView);
  const uiLang = useStudioStore((s) => s.uiLang);
  const requestNavigate = useStudioStore((s) => s.requestNavigate);
  const runProdJob = useStudioStore((s) => s.runFilmProductionJob);
  const loadFilmSession = useStudioStore((s) => s.loadFilmSession);

  const submit: Submit = (job, label, target) => {
    const next = target === "delivery"
      ? { stage: "export" as const }
      : target
        ? { filmScriptView: target }
        : undefined;
    return runProdJob(slug, job, label, next);
  };

  const script = state?.activeScript;
  const shots = state?.activeStoryboard;
  const hasBrief = Boolean(view?.enabled && view.latestCommission);

  return (
    <div className="ui-scroll h-full p-4 sm:p-6" aria-busy={!!busy}>
      <div className="max-w-6xl mx-auto space-y-4">
        <div className="flex items-center gap-2 flex-wrap">
          <h1 className="serif-heading text-lg font-semibold m-0">{t("短片剧本与导演分镜", "Short-Film Script & Director Shots")}</h1>
          {hasBrief && (
            <div className="flex items-center gap-2 ml-2">
              <button
                type="button"
                className={`ui-btn text-xs ${page !== "storyboard" ? "ui-btn--primary" : ""}`}
                onClick={() => void requestNavigate({ filmScriptView: "script" }, t("切换至短片剧本", "switching to script"))}
              >
                {t("剧本", "Script")}{script ? ` · v${script.scriptRev}` : ""}
              </button>
              <button
                type="button"
                className={`ui-btn text-xs ${page === "storyboard" ? "ui-btn--primary" : ""}`}
                disabled={!shots}
                onClick={() => void requestNavigate({ filmScriptView: "storyboard" }, t("切换至导演分镜", "switching to director shots"))}
              >
                {t("导演分镜", "Director Shots")}{shots ? ` · v${shots.storyboardRev} (${shots.shots.length} ${t("镜", "shots")})` : ""}
              </button>
            </div>
          )}
          <div className="flex items-center gap-2 ml-auto">
            <button
              type="button"
              className="ui-btn text-xs"
              onClick={() => void requestNavigate({ stage: "assets" }, t("前往资产与配乐", "opening assets & audio"))}
            >
              {t("资产与配乐", "Assets & Audio")}
            </button>
            <button
              type="button"
              className="ui-btn text-xs"
              onClick={() => void requestNavigate({ stage: "board" }, t("前往总览核验", "opening overview"))}
            >
              {t("总览核验", "Overview")}
            </button>
            <button
              type="button"
              className="ui-btn text-xs"
              disabled={!!busy}
              onClick={async () => {
                if (await confirmLeaveUnsavedAsync(t("刷新", "reloading"), uiLang)) void loadFilmSession(slug, true);
              }}
            >
              {t("刷新", "Reload")}
            </button>
          </div>
        </div>

        {error && <p role="alert" className="text-[var(--studio-warn)] text-sm whitespace-pre-wrap break-words">{error}</p>}
        {busy && <p role="status" className="text-sm">{busy}</p>}

        {!view && !busy && (
          <div className="ui-card p-6 text-sm text-[var(--studio-muted)]">
            {t("正在加载短片工作区…", "Loading short-film workspace…")}
          </div>
        )}

        {view && !hasBrief && (
          <div className="ui-card p-6 space-y-3 text-sm">
            <p className="m-0">{t("当前尚未建立短片委托，请先在「立项与创意」保存委托或导入原稿。", "Create a short-film brief first in Brief & Ideas.")}</p>
            <button
              type="button"
              className="ui-btn ui-btn--primary text-xs"
              onClick={() => void requestNavigate({ stage: "setup", filmSetupView: "read" }, t("前往立项与创意", "opening brief"))}
            >
              {t("前往立项与创意", "Go to Brief & Ideas")}
            </button>
          </div>
        )}

        {hasBrief && state && view && (
          <fieldset disabled={!!busy} className="space-y-4 min-w-0 p-0 border-0 m-0">
            {state.lastNotice && <p className="text-sm" role="status">{state.lastNotice}</p>}
            {state.staleness.reasons.map((msg, i) => (
              <p className="text-sm text-[var(--studio-warn)]" key={i}>{msg}</p>
            ))}
            <p className="text-xs text-[var(--studio-muted)]">
              {t(
                "手动保存和导入免费。生成、更新和审读调用文本模型，可能计费。修改剧本或分镜不会影响历史版本与商业审批。",
                "Manual saves and imports are free. Generating, updating, and reviewing use a text model and may incur fees.",
              )}
            </p>
            {page === "storyboard" && shots ? (
              <FilmBoard
                key={shots.storyboardRev}
                state={state}
                submit={submit}
                canGenerate={filmView(view).canGenerate}
                next={() => void requestNavigate({ stage: "export" }, t("前往导出中心", "opening export hub"))}
              />
            ) : (
              <FilmScript
                key={`${page}:${script?.scriptRev ?? 0}`}
                importing={page === "import"}
                openImport={() => void requestNavigate({ filmScriptView: "import" }, t("导入已有剧本", "importing script"))}
                view={view}
                state={state}
                submit={submit}
              />
            )}
          </fieldset>
        )}
      </div>
    </div>
  );
}
