/**
 * FilmBoardOverview.tsx —— 短片「资产与分镜总览画布」（挂接于顶层 board 路由）。
 *
 * 复用 `get_film_projection_cmd` 与共享交付偏好，按真实镜数、视频任务数、成片/申请双时长、
 * 资产就绪度与逐段提示词核验全片，绝不静默降级至小说章节或归零。
 */

import { useEffect, useState } from "react";
import { Clapperboard, Copy, FolderOutput, Layers, Mic, Package, Palette, RefreshCw, Users, Video } from "lucide-react";
import { useI18n } from "../../i18n";
import { filmProduction as api, type FilmProjectionView } from "../../services/filmProductionService";
import { DEFAULT_FILM_DELIVERY_PREFS } from "../../store/store.workspace";
import { useStudioStore } from "../../store/useStudioStore";

export function FilmBoardOverview({ slug, title }: { slug: string; title: string }) {
  const { t } = useI18n();
  const prefs = useStudioStore((s) => s.filmDeliveryPrefsBySlug[slug] ?? DEFAULT_FILM_DELIVERY_PREFS);
  const updatePrefs = useStudioStore((s) => s.updateFilmDeliveryPrefs);
  const sessionStamp = useStudioStore((s) => s.filmSessionStamp);
  const requestNavigate = useStudioStore((s) => s.requestNavigate);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [view, setView] = useState<FilmProjectionView | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError("");
    setView(null);
    void api
      .projection({
        slug,
        dialect: prefs.dialect,
        aspect: prefs.aspect,
        resolution: prefs.resolution || undefined,
        assets: prefs.assets,
        voices: prefs.voices,
        music: prefs.music,
        visualStyle: prefs.visualStyle || undefined,
        includePrompts: true,
      })
      .then((res) => { if (active) setView(res.data); })
      .catch((err) => { if (active) setError(err instanceof Error ? err.message : String(err)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [slug, prefs.dialect, prefs.aspect, prefs.resolution, prefs.assets, prefs.voices, prefs.music, prefs.visualStyle, sessionStamp, nonce]);

  const copyPrompt = (label: string, text: string) => {
    void navigator.clipboard.writeText(text);
    pushToast("success", t(`已复制「${label}」提示词`, `Copied prompt for ${label}`));
  };

  return (
    <div className="studio-page-scroll h-full p-6">
      <div className="max-w-6xl mx-auto space-y-5 text-xs">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="serif-heading text-xl font-bold m-0 flex items-center gap-2">
              <Layers className="w-5 h-5 text-[var(--studio-accent)]" />
              <span>{t(`《${title}》 · 短片全片核验总览`, `${title} · Short-Film Overview`)}</span>
            </h1>
            <p className="m-0 mt-1 text-[var(--studio-text-secondary)]">
              {t(
                "基于当前短片导演分镜实时只读投影：统一核验镜数、分组任务、双时长、参考资产就绪度与逐段提示词。",
                "Live read-only projection from the active short-film storyboard: shots, grouped tasks, durations, assets, and prompts.",
              )}
            </p>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <select
              aria-label={t("核验目标模型", "Target model")}
              className="ui-select w-auto text-xs"
              value={prefs.dialect}
              onChange={(e) => updatePrefs(slug, { dialect: e.target.value, resolution: "" })}
            >
              <option value="minimax_h3">MiniMax H3</option>
              <option value="happywan">HappyWan</option>
              <option value="seedance_2_0">Seedance 2.0</option>
              <option value="seedance_2_5">Seedance 2.5</option>
            </select>
            <button type="button" className="ui-btn text-xs" onClick={() => void requestNavigate({ stage: "assets" }, t("前往资产与配乐", "opening assets"))}>
              <Palette className="w-3.5 h-3.5" />
              <span>{t("去资产台定妆", "Assets")}</span>
            </button>
            <button type="button" className="ui-btn ui-btn--primary text-xs" onClick={() => void requestNavigate({ stage: "export" }, t("前往导出中心", "opening export"))}>
              <FolderOutput className="w-3.5 h-3.5" />
              <span>{t("去导出交付", "Export")}</span>
            </button>
            <button type="button" className="ui-btn text-xs" disabled={loading} onClick={() => setNonce((n) => n + 1)}>
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
            </button>
          </div>
        </div>

        {error && <div className="ui-card p-4 text-[var(--studio-warn)]" role="alert">{error}</div>}
        {loading && !view && <div className="ui-card p-6 text-[var(--studio-muted)]">{t("正在计算短片投影…", "Computing film projection…")}</div>}

        {view && (
          <>
            <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5">
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)] flex items-center gap-1"><Clapperboard className="w-3.5 h-3.5" />{t("摄影镜头", "Shots")}</div><div className="text-base font-bold mt-1">{view.counts.shotCount}</div></div>
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)] flex items-center gap-1"><Video className="w-3.5 h-3.5" />{t("视频任务", "Tasks")}</div><div className="text-base font-bold mt-1">{view.status === "ready" ? view.counts.taskCount : t("待计算", "Pending")}</div></div>
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("成片目标 / 申请", "Target / Req")}</div><div className="text-base font-bold mt-1">{view.counts.targetSec.toFixed(1)}s / {view.counts.requestedSec}s</div></div>
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)] flex items-center gap-1"><Users className="w-3.5 h-3.5" />{t("角色 / 场景 / 道具", "Cast / Scene / Prop")}</div><div className="text-base font-bold mt-1">{view.counts.characterCount} / {view.counts.sceneCount} / {view.counts.propCount}</div></div>
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)] flex items-center gap-1"><Package className="w-3.5 h-3.5" />{t("已定妆 / 待补", "Bound / Pending")}</div><div className="text-base font-bold mt-1">{view.counts.boundImageCount} / {view.counts.pendingImageCount}</div></div>
              <div className="ui-card p-3"><div className="text-[var(--studio-muted)] flex items-center gap-1"><Mic className="w-3.5 h-3.5" />{t("角色音色", "Voices")}</div><div className="text-base font-bold mt-1">{view.counts.lockedVoiceCount} / {view.counts.voiceCount}</div></div>
            </div>

            <div className="ui-card px-4 py-3 flex flex-wrap items-center gap-3">
              <span>{t("来源版本", "Version")}: {t("委托", "Brief")} v{view.sourceStamp.commissionRev ?? "-"} · {t("剧本", "Script")} v{view.sourceStamp.scriptRev ?? "-"} · {t("分镜", "Shots")} v{view.sourceStamp.storyboardRev ?? "-"}</span>
              <span>{t("画幅与分辨率", "Spec")}: {view.aspect} · {view.resolution}</span>
              <span>{t("画风", "Style")}: {view.style.anchor || t("未指定（由参考图与提示词决定）", "Not locked")}</span>
              {(view.counts.cardCount > 0 || view.counts.captionCount > 0) && (
                <span>{t("字卡 / 字幕", "Cards / Captions")}: {view.counts.cardCount} / {view.counts.captionCount}</span>
              )}
            </div>

            {view.diagnostics.length > 0 && (
              <div className="ui-card p-4 border-[var(--studio-warn)] space-y-1.5">
                <div className="font-semibold text-[var(--studio-warn)]">
                  {view.status === "needs_fix" ? t("当前有分镜但尚不能交付，请先修复：", "Diagnostics blocking delivery:") : t("核验提示：", "Notes:")}
                </div>
                {view.diagnostics.map((d, i) => <p key={i} className="m-0 whitespace-pre-wrap">{d}</p>)}
              </div>
            )}

            {view.status === "ready" && (
              <div className="space-y-3">
                {view.tasks.map((task) => (
                  <section key={task.blockIndex} className="ui-card p-4 space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-semibold text-sm">
                        {t(`第 ${task.blockIndex} 段`, `Task ${task.blockIndex}`)} · {task.shots.join(", ")}
                      </span>
                      <span className="ui-badge">{task.timeRange}</span>
                      <span className="ui-badge">
                        {t("目标", "Target")} {task.targetSec.toFixed(1)}s → {t("申请", "Req")} {task.requestedSec}s
                      </span>
                      <span className="ui-badge">
                        {task.promptStage === "adapted_formal" ? t("已适配正式稿", "Adapted formal") : t("本地草稿（未转写）", "Local draft")}
                      </span>
                      {task.prompt && (
                        <button
                          type="button"
                          className="ui-btn text-xs ml-auto py-1"
                          onClick={() => copyPrompt(`第 ${task.blockIndex} 段`, task.prompt!)}
                        >
                          <Copy className="w-3 h-3" />
                          <span>{t("复制提示词", "Copy prompt")}</span>
                        </button>
                      )}
                    </div>
                    <div className="flex flex-wrap gap-3 text-[11px] text-[var(--studio-text-secondary)]">
                      <span>{t("参考图", "Images")}: {task.images.join("、") || t("无", "None")}</span>
                      {task.pendingImages.length > 0 && (
                        <span className="text-[var(--studio-warn)]">{t("待补图", "Pending")}: {task.pendingImages.join("、")}</span>
                      )}
                      {task.audio.length > 0 && <span>{t("声纹", "Audio")}: {task.audio.join("、")} ({Math.round(task.audioMs / 1000)}s)</span>}
                      {task.textOnly.length > 0 && <span>{t("纯文本描述项", "Text-only")}: {task.textOnly.join("、")}</span>}
                    </div>
                    {task.prompt && (
                      <pre className="m-0 p-3 rounded bg-[var(--studio-elevated)] text-[11px] leading-5 whitespace-pre-wrap break-words font-mono">
                        {task.prompt}
                      </pre>
                    )}
                  </section>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
