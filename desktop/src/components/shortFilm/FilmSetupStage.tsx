/**
 * FilmSetupStage.tsx —— 短片「立项与创意」工作台（挂接于顶层 setup 路由）。
 *
 * 复用跨台短片会话，负责委托管理、创意多方案比选、选稿与历史方案浏览，并支持跳过选稿直接去剧本台导入剧本。
 */

import { useState } from "react";
import { useI18n } from "../../i18n";
import { shortFilm } from "../../services/shortFilmService";
import { confirmLeaveUnsavedAsync } from "../../store/unsavedGuard";
import { useStudioStore } from "../../store/useStudioStore";
import type { ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import { FilmBatch } from "./FilmBatch";
import { FilmBrief, LinkFilm } from "./FilmBrief";
import { FilmEditor } from "./FilmEditor";
import { FilmOptions, UseOriginal } from "./FilmOptions";
import { SkillPreview } from "./FilmSkills";
import { confirmFilm } from "./filmConfirm";
import { displayStamp, filmView } from "./filmState";
import type { FilmRun } from "./useFilmWorkspace";

function FilmSelectionCard({ view, run }: { view: Film; run: FilmRun }) {
  const { t } = useI18n();
  const { selection, editable } = filmView(view);
  const [message, setMessage] = useState("");
  if (!selection) return null;
  const text = [selection.workingTitle, selection.ideaLine, selection.synopsis].filter(Boolean).join("\n\n");
  return (
    <section className="ui-card p-4 text-sm space-y-2">
      <div className="flex gap-2 items-center flex-wrap">
        <h3 className="font-semibold">
          {t("我的选稿", "My selection")} · {t("委托", "Brief")} v{selection.commissionRev} · {t("稿件", "Draft")} v{selection.candidateRev}
        </h3>
        <button
          type="button"
          className="ui-btn ml-auto text-xs"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(text);
              setMessage(t("已复制", "Copied"));
            } catch {
              setMessage(t("复制失败，请展开选稿手动复制。", "Expand to copy the text manually."));
            }
          }}
        >
          {t("复制全文", "Copy text")}
        </button>
        {editable && (
          <button
            type="button"
            className="ui-btn text-xs"
            onClick={async () => {
              if (await confirmFilm(t, t("撤回当前选择？所有方案和版本都将保留。", "Clear this choice and keep all versions?"))) {
                void run(() => shortFilm.revoke(view.slug, selection.selectionId), t("撤回选择…", "Clearing…"));
              }
            }}
          >
            {t("撤选", "Clear selection")}
          </button>
        )}
      </div>
      {message && <p role="status" className="text-xs">{message}</p>}
      {view.selectionOutdated && (
        <p className="text-[var(--studio-warn)]">
          {t("来源有更新，以下仍是你当时选择的版本。", "Source changed. The selection below is the version you picked.")}
        </p>
      )}
      <details>
        <summary className="cursor-pointer truncate">{selection.workingTitle || selection.ideaLine || selection.synopsis}</summary>
        <p className="whitespace-pre-wrap break-words leading-7 mt-3">{text}</p>
      </details>
    </section>
  );
}

export function FilmSetupStage({ slug }: { slug: string }) {
  const { t } = useI18n();
  const view = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmWorkspace : null));
  const prod = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmProduction : null));
  const busy = useStudioStore((s) => s.filmBusy);
  const error = useStudioStore((s) => s.filmError);
  const mode = useStudioStore((s) => s.filmSetupView);
  const editId = useStudioStore((s) => s.filmEditCandidateId);
  const campaignCtx = useStudioStore((s) => s.campaignFilmContext);
  const uiLang = useStudioStore((s) => s.uiLang);
  const requestNavigate = useStudioStore((s) => s.requestNavigate);
  const loadFilmSession = useStudioStore((s) => s.loadFilmSession);
  const runWsJob = useStudioStore((s) => s.runFilmWorkspaceJob);

  const [hidden, setHidden] = useState(() => {
    try { return localStorage.getItem("nw-film-shelved:" + slug) ?? ""; } catch { return ""; }
  });

  const run: FilmRun = (job, label) => runWsJob(slug, job, label);
  const closeSub = () => { void requestNavigate({ filmSetupView: "read", filmEditCandidateId: null }, t("返回立项与创意", "returning to brief")); };
  const batch = view?.activeBatch;
  const card = editId ? batch?.candidates.find((item) => item.candidateId === editId) : undefined;
  const effectiveMode = mode === "edit" && (!batch || !card) ? "read" : mode;
  const c = view?.latestCommission;
  const checks = view?.pendingChecks.filter((p) => p.status === "open" || p.status === "needs_recheck") ?? [];

  const shelve = (batchId: string) => {
    setHidden(batchId);
    try { localStorage.setItem("nw-film-shelved:" + slug, batchId); } catch { /* 忽略本地存储异常 */ }
  };

  return (
    <div className="ui-scroll h-full p-4 sm:p-6" aria-busy={!!busy}>
      <div className="max-w-6xl mx-auto space-y-4">
        <div className="flex items-center gap-3 flex-wrap">
          <h1 className="serif-heading text-lg font-semibold m-0">{t("立项与创意", "Film Brief & Ideas")}</h1>
          <span className="text-xs text-[var(--studio-muted)]">
            {t("短片委托与多方案比选独立保存，不影响长篇章节与商业审批。", "Saved independently from chapters and campaign approvals.")}
          </span>
          {c && (
            <button
              type="button"
              className="ui-btn ui-btn--primary text-xs ml-auto"
              onClick={() => void requestNavigate({ stage: "script", filmScriptView: "script" }, t("前往剧本与分镜", "opening script & shots"))}
            >
              {t("前往剧本与分镜 →", "Go to Script & Shots →")}
            </button>
          )}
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

        {error && <p role="alert" className="text-[var(--studio-warn)] text-sm whitespace-pre-wrap break-words">{error}</p>}
        {busy && <p role="status" className="text-sm">{busy}</p>}
        {view?.lastNotice && <p className="text-sm" role="status">{view.lastNotice}</p>}

        {view && (
          <fieldset disabled={!!busy} className="space-y-4 min-w-0 p-0 border-0 m-0">
            {!view.enabled && (
              filmView(view).canOpen ? (
                <LinkFilm slug={slug} initialText={campaignCtx?.initialText} briefRev={campaignCtx?.briefRev} run={run} />
              ) : (
                <p>{view.workspace.blockedReasons.short_film || t("当前项目不能打开短片方案。", "Film planning is unavailable here.")}</p>
              )
            )}
            {view.enabled && !c && (
              <p role="alert">{t("没有可读取的委托，请检查项目版本。", "Brief unreadable. Check the project version.")}</p>
            )}

            {c && effectiveMode === "brief" && <FilmBrief view={view} run={run} close={closeSub} />}
            {c && effectiveMode === "original" && (
              <UseOriginal
                view={view}
                run={run}
                close={(adopted) => {
                  void requestNavigate(
                    adopted ? { stage: "script", filmScriptView: "script", filmSetupView: "read", filmEditCandidateId: null } : { filmSetupView: "read", filmEditCandidateId: null },
                    t("切换步骤", "switching step"),
                  );
                }}
              />
            )}
            {effectiveMode === "edit" && batch && card && (
              <FilmEditor key={card.candidateId} slug={slug} batch={batch} card={card} run={run} close={closeSub} />
            )}

            {effectiveMode === "read" && c && (
              <>
                <FilmOptions
                  key={c.revision}
                  view={view}
                  run={run}
                  customize={() => void requestNavigate({ filmSetupView: "brief" }, t("修改委托", "editing brief"))}
                  original={() => void requestNavigate({ filmSetupView: "original" }, t("使用原稿", "importing original"))}
                  script={() => void requestNavigate({ stage: "script", filmScriptView: "import" }, t("直接导入剧本", "importing script"))}
                />
                <SkillPreview value={prod?.skillEvaluations.idea} />
                {checks.length > 0 && (
                  <details className="ui-card px-4 py-3 text-xs">
                    <summary className="cursor-pointer">{t("待核实事项", "To verify")} · {checks.length}</summary>
                    {checks.map((p) => <p key={p.checkId} className="mt-2">{p.summary}</p>)}
                  </details>
                )}
                <FilmSelectionCard key={view.currentSelection?.selectionId} view={view} run={run} />
                {view.batches.length > 0 && (
                  <div className="flex gap-3 items-center flex-wrap text-xs">
                    <label className="flex items-center gap-2">
                      {t("查看方案", "Browse batches")}
                      <select
                        value={batch?.batchId ?? ""}
                        disabled={!filmView(view).editable}
                        className="ui-select w-auto text-xs"
                        onChange={(e) => {
                          const batchId = e.target.value;
                          shelve("");
                          if (batchId) void run(() => shortFilm.restore({ slug, targetKind: "batch", batchId }), t("读取历史方案…", "Loading batch…"));
                        }}
                      >
                        {!batch && <option value="">{t("查看以往方案", "View earlier drafts")}</option>}
                        {view.batches.map((b, i) => (
                          <option value={b.batchId} key={b.batchId}>
                            {i + 1} · v{b.commissionRev} · {displayStamp(b.createdAt)} · {b.origin === "user_import" ? t("原稿", "Source") : b.candidateCount + t(" 案", " drafts")}
                            {b.staleBranch ? t("（历史分支）", " (archived)") : ""}
                          </option>
                        ))}
                      </select>
                    </label>
                    <span>{t("查看历史方案不会改变你的选稿。", "Browsing does not change your selection.")}</span>
                  </div>
                )}
                {batch && (
                  <button type="button" className="ui-btn text-xs" onClick={() => shelve(hidden === batch.batchId ? "" : batch.batchId)}>
                    {hidden === batch.batchId ? t("重新展开这一批", "Show this batch again") : t("先收起这一批，不影响选稿", "Hide this batch for now")}
                  </button>
                )}
                {batch && hidden !== batch.batchId && (
                  <FilmBatch
                    view={view}
                    run={run}
                    next={() => void requestNavigate({ stage: "script", filmScriptView: "script" }, t("前往剧本与分镜", "opening script"))}
                    edit={(cid) => {
                      void requestNavigate({ filmSetupView: "edit", filmEditCandidateId: cid }, t("编辑方案", "editing draft"));
                    }}
                  />
                )}
              </>
            )}
          </fieldset>
        )}
      </div>
    </div>
  );
}
