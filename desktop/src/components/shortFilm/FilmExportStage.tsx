/**
 * FilmExportStage.tsx —— 短片「交付与导出中心」（挂接于顶层 export 路由）。
 *
 * 取消易误导的 adapt 复选框，明确区分「免费导出本地草稿/定妆工程」与「显式确认付费生成正式拍摄提示词并导出」，
 * 共享跨台交付偏好，暂不开放旧小说覆盖式同步以保护 AI-Canvas 下游手工成果。
 */

import { useMemo, useState } from "react";
import { PostDelivery } from "../export/PostDelivery";
import { useI18n } from "../../i18n";
import { filmProduction as api, type DeliveryFormat } from "../../services/filmProductionService";
import { revealOrOpenExport } from "../../services/studioService";
import { DEFAULT_FILM_DELIVERY_PREFS } from "../../store/store.workspace";
import { useStudioStore } from "../../store/useStudioStore";
import { FilmPreflight, ReferenceList } from "./FilmPreflight";
import { confirmFilm } from "./filmConfirm";
import { useFilmPreflight } from "./useFilmPreflight";

const TARGETS = [
  ["minimax_h3", "MiniMax H3"],
  ["happywan", "HappyWan"],
  ["seedance_2_0", "Seedance 2.0"],
  ["seedance_2_5", "Seedance 2.5"],
] as const;

export function FilmExportStage({ slug }: { slug: string }) {
  const { t } = useI18n();
  const view = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmWorkspace : null));
  const state = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmProduction : null));
  const receipt = useStudioStore((s) => (s.filmSessionSlug === slug ? s.filmReceipt : null));
  const busy = useStudioStore((s) => s.filmBusy);
  const error = useStudioStore((s) => s.filmError);
  const prefs = useStudioStore((s) => s.filmDeliveryPrefsBySlug[slug] ?? DEFAULT_FILM_DELIVERY_PREFS);
  const updatePrefs = useStudioStore((s) => s.updateFilmDeliveryPrefs);
  const runProdJob = useStudioStore((s) => s.runFilmProductionJob);
  const requestNavigate = useStudioStore((s) => s.requestNavigate);
  const [localErr, setLocalErr] = useState("");

  const comm = view?.latestCommission;
  const script = state?.activeScript;
  const board = state?.activeStoryboard;
  const ready = Boolean(board && state && !state.staleness.storyboardStaleForScript);
  const stale = Boolean(state && (state.staleness.scriptStaleForSelection || state.staleness.briefOutdated));
  const format: DeliveryFormat = prefs.format !== "script" && !ready ? "script" : prefs.format;
  const full = format !== "script";

  const baseRequest = useMemo(() => {
    if (!comm || !script) return null;
    return {
      slug,
      commissionRev: comm.revision,
      scriptRev: script.scriptRev,
      scriptSha: script.contentSha256,
      storyboardRev: full ? board?.storyboardRev : undefined,
      storyboardSha: full ? board?.contentSha256 : undefined,
      format,
      aspect: prefs.aspect,
      dialect: prefs.dialect,
      assets: full && prefs.assets,
      voices: full && prefs.assets && prefs.voices,
      music: full && prefs.music,
      adapt: false,
      options: {
        visualStyle: full ? prefs.visualStyle.trim() : "",
        resolution: full ? prefs.resolution : "",
        localSound: format === "canvas" && prefs.localSound,
      },
    };
  }, [slug, comm, script, board?.storyboardRev, board?.contentSha256, full, format, prefs]);

  const fallbackReq = baseRequest ?? {
    slug, commissionRev: 0, scriptRev: 0, scriptSha: "", format: "script" as DeliveryFormat,
    aspect: prefs.aspect, dialect: prefs.dialect, assets: false, voices: false, music: false, adapt: false,
  };
  const preview = useFilmPreflight(fallbackReq, Boolean(baseRequest && full && ready && !stale));
  const disabled = !baseRequest || stale || (full && (!ready || !preview.plan)) || Boolean(busy);
  const commercial = view?.workspace.projectMode === "commercial_campaign";

  const runExport = async (adaptFormal: boolean) => {
    if (disabled || !baseRequest) return;
    if (adaptFormal) {
      const targetName = TARGETS.find(([k]) => k === prefs.dialect)?.[1] ?? prefs.dialect;
      const msg = t(
        `将当前 ${board?.shots.length ?? 0} 镜分镜、参考资产与画风发送给已配置的文本模型，生成 ${targetName} 正式拍摄提示词并打包导出（可能产生文本模型费用）。确定继续吗？`,
        `Send ${board?.shots.length ?? 0} shots, references, and visual style to your text model to generate formal ${targetName} prompts and export (may incur LLM charges). Continue?`,
      );
      if (!(await confirmFilm(t, msg))) return;
    }
    setLocalErr("");
    const req = {
      ...baseRequest,
      adapt: adaptFormal,
      options: { ...baseRequest.options, expectedPlanHash: full ? preview.plan?.planHash : undefined },
    };
    void runProdJob(
      slug,
      () => api.export(req),
      adaptFormal ? t("正在调用文本模型生成正式拍摄提示词并打包…", "Adapting formal prompts and packaging…") : t("正在核对版本并本地打包…", "Verifying revisions and packaging locally…"),
    );
  };

  return (
    <div className="ui-scroll h-full p-6">
      <div className="max-w-4xl mx-auto space-y-5 text-sm">
        <div>
          <h1 className="serif-heading text-xl font-bold m-0">{t("短片交付与导出中心", "Short-Film Delivery & Export")}</h1>
          <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
            {t(
              "短片独立打包至 exports/short_film/，保留原小说与商业审批隔离；当前每次导出为独立新工程包，避免覆盖下游 AI-Canvas 已生图与剪辑。",
              "Exports standalone packages to exports/short_film/ without altering chapters, approvals, or downstream AI-Canvas edits.",
            )}
          </p>
        </div>

        {!script && (
          <div className="ui-card p-5 space-y-3">
            <p className="m-0">{t("尚未形成可交付的短片剧本，请先前往「剧本与分镜」生成或导入剧本。", "No active script yet. Generate or import a script first.")}</p>
            <button type="button" className="ui-btn ui-btn--primary text-xs" onClick={() => void requestNavigate({ stage: "script", filmScriptView: "script" }, t("前往剧本与分镜", "opening script"))}>
              {t("前往剧本与分镜", "Go to Script & Shots")}
            </button>
          </div>
        )}

        {script && comm && (
          <section className="ui-card p-5 space-y-4">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <h2 className="font-semibold text-base m-0">
                {script.title} · {t("剧本", "Script")} v{script.scriptRev}
                {full && board ? ` · ${t("分镜", "Shots")} v${board.storyboardRev} (${board.shots.length} 镜 · ${board.totalDurationSec}s)` : ""}
              </h2>
              {commercial && <span className="ui-badge">{t("内部工作稿 · 不影响商业审批", "Internal working copy")}</span>}
            </div>

            {state?.staleness.reasons.map((msg, i) => (
              <p key={i} className="m-0 text-xs text-[var(--studio-warn)]">{msg}</p>
            ))}

            <div className="flex flex-wrap gap-2">
              {(["script", "standard", "canvas"] as const).map((id) => (
                <button
                  key={id}
                  type="button"
                  className={`ui-btn ${format === id ? "ui-btn--primary" : ""}`}
                  disabled={id !== "script" && !ready}
                  onClick={() => updatePrefs(slug, { format: id })}
                >
                  {id === "script" ? t("只交剧本", "Script only") : id === "standard" ? t("通用交付包", "Standard pack") : "AI-Canvas (.aicanvas)"}
                </button>
              ))}
            </div>

            {full && (
              <>
                <div className="flex flex-wrap gap-3">
                  <label>
                    {t("画幅", "Aspect")}{" "}
                    <select className="ui-select w-auto" value={prefs.aspect} onChange={(e) => updatePrefs(slug, { aspect: e.target.value })}>
                      {["16:9", "9:16", "3:4", "4:3", "1:1"].map((a) => <option key={a}>{a}</option>)}
                    </select>
                  </label>
                  <label>
                    {t("目标视频模型", "Video model")}{" "}
                    <select className="ui-select w-auto" value={prefs.dialect} onChange={(e) => updatePrefs(slug, { dialect: e.target.value, resolution: "" })}>
                      {TARGETS.map(([k, n]) => <option key={k} value={k}>{n}</option>)}
                    </select>
                  </label>
                  <label>
                    {t("分辨率", "Resolution")}{" "}
                    <select className="ui-select w-auto" value={prefs.resolution} onChange={(e) => updatePrefs(slug, { resolution: e.target.value })}>
                      <option value="">{t("默认", "Default")} · {prefs.dialect === "minimax_h3" ? "768P" : "1080p"}</option>
                      {(prefs.dialect === "minimax_h3" ? ["480p", "512p", "768P", "1080p", "2K"] : ["480p", "720p", "1080p"]).map((r) => (
                        <option key={r} value={r}>{r}</option>
                      ))}
                    </select>
                  </label>
                </div>

                <label className="flex items-center gap-2">
                  <span className="shrink-0">{t("交付画风", "Visual style")}</span>
                  <input
                    className="ui-input flex-1 min-w-0"
                    value={prefs.visualStyle}
                    onChange={(e) => updatePrefs(slug, { visualStyle: e.target.value })}
                    placeholder={t("可选，留空沿用项目资产库或委托中的画风", "Optional, inherit from project assets or brief")}
                  />
                </label>

                <div className="flex flex-wrap gap-4">
                  <label><input type="checkbox" checked={prefs.assets} onChange={(e) => updatePrefs(slug, { assets: e.target.checked })} /> {t("本项目定妆与道具", "Project assets")}</label>
                  <label><input type="checkbox" checked={prefs.assets && prefs.voices} disabled={!prefs.assets} onChange={(e) => updatePrefs(slug, { voices: e.target.checked })} /> {t("已有角色音色", "Existing voices")}</label>
                  <label><input type="checkbox" checked={prefs.music} onChange={(e) => updatePrefs(slug, { music: e.target.checked })} /> {t("已有配乐", "Existing music")}</label>
                </div>

                {format === "canvas" && (
                  <label className="block">
                    <input type="checkbox" checked={prefs.localSound} onChange={(e) => updatePrefs(slug, { localSound: e.target.checked })} />{" "}
                    {t("按导演稿从本地库补配乐与拟音", "Match local music and effects to the director's cues")}
                  </label>
                )}

                {ready && !stale && <FilmPreflight {...preview} />}

                <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3.5 space-y-2.5">
                  <div className="text-xs text-[var(--studio-text-secondary)]">
                    {prefs.dialect === "minimax_h3"
                      ? t(
                          "MiniMax H3 拍摄建议：先免费导出本地草稿/定妆工程去 AI-Canvas 做图；正式开拍前点击右侧按钮生成英文六段 H3 正式提示词并导出。",
                          "MiniMax H3 tip: export a free draft package for asset prep, or generate formal 6-section English H3 prompts before shooting.",
                        )
                      : t("可免费导出本地草稿包，或显式调用文本模型做目标模型方言精修后导出。", "Export a free local draft, or adapt prompts with a text model before exporting.")}
                  </div>
                  <div className="flex flex-wrap gap-2.5">
                    <button type="button" className="ui-btn" disabled={disabled} onClick={() => void runExport(false)}>
                      {t("导出本地草稿 / 定妆工程（免费）", "Export Local Draft / Asset Pack (Free)")}
                    </button>
                    <button type="button" className="ui-btn ui-btn--primary" disabled={disabled} onClick={() => void runExport(true)}>
                      {prefs.dialect === "minimax_h3"
                        ? t("生成 H3 正式拍摄提示词并导出（文本模型）", "Generate Formal H3 Prompts & Export (LLM)")
                        : t("模型转写正式提示词并导出（文本模型）", "Adapt Formal Prompts & Export (LLM)")}
                    </button>
                  </div>
                </div>
              </>
            )}

            {!full && (
              <button type="button" className="ui-btn ui-btn--primary" disabled={disabled} onClick={() => void runExport(false)}>
                {t("导出短片剧本（免费）", "Export Script (Free)")}
              </button>
            )}

            {busy && <p role="status" className="text-xs m-0">{busy}</p>}
            {(error || localErr) && <p role="alert" className="text-xs text-[var(--studio-warn)] m-0">{error || localErr}</p>}

            {receipt && (
              <div className="space-y-2 text-xs break-all pt-2 border-t border-[var(--studio-border)]" role="status">
                <div className="flex items-center gap-2 flex-wrap">
                  <b>{t("上次交付", "Last delivery")}</b>
                  <span className={`ui-badge ${receipt.promptStage === "adapted_formal" ? "ui-badge--accent" : ""}`}>
                    {receipt.promptStage === "script_only"
                      ? t("纯剧本交付", "Script only")
                      : receipt.promptStage === "adapted_formal"
                        ? t("正式适配稿", "Formal adapted")
                        : t("本地草稿（未转写）", "Local draft")}
                  </span>
                </div>
                <div>{receipt.path}</div>
                {receipt.tasks > 0 && (
                  <p className="m-0">{receipt.tasks} {t("段", "clips")} · {t("剪辑目标", "Target")} {receipt.targetSec}s · {t("模型申请", "Requested")} {receipt.requestedSec}s</p>
                )}
                {receipt.post && <PostDelivery key={receipt.archiveSha256} receipt={receipt} film />}
                {!!receipt.references?.length && <ReferenceList refs={receipt.references} />}
                {receipt.warnings.map((w, i) => <p key={i} className="m-0 text-[var(--studio-warn)]">{w}</p>)}
                <button type="button" className="ui-btn" onClick={() => void revealOrOpenExport(receipt.path, false).catch((e) => setLocalErr(String(e)))}>
                  {t("在文件夹中显示", "Reveal in folder")}
                </button>
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}
