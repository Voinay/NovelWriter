/**
 * FilmAssetsNeededView.tsx —— 资产台内嵌「本片所需（只读投影）」视图。
 *
 * 消费 `get_film_projection_cmd`，清晰展示短片导演分镜声明的全部角色/场景/道具卡、
 * 状态变体、已绑定/待定妆状态与引用镜号，不自动写入项目资产库以防污染混合项目。
 */

import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { useI18n } from "../../i18n";
import { filmProduction as api, type FilmProjectionView } from "../../services/filmProductionService";
import { DEFAULT_FILM_DELIVERY_PREFS } from "../../store/store.workspace";
import { useStudioStore } from "../../store/useStudioStore";

export function FilmAssetsNeededView({ slug, onOpenLibrary }: { slug: string; onOpenLibrary: () => void }) {
  const { t } = useI18n();
  const prefs = useStudioStore((s) => s.filmDeliveryPrefsBySlug[slug] ?? DEFAULT_FILM_DELIVERY_PREFS);
  const sessionStamp = useStudioStore((s) => s.filmSessionStamp);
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
        includePrompts: false,
      })
      .then((res) => {
        if (active) setView(res.data);
      })
      .catch((err) => {
        if (active) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => { active = false; };
  }, [slug, prefs.dialect, prefs.aspect, prefs.resolution, prefs.assets, prefs.voices, prefs.music, prefs.visualStyle, sessionStamp, nonce]);

  const originLabel = (origin: string) => {
    if (origin === "project_bound") return t("已定妆", "Bound");
    if (origin === "derived_variant") return t("派生状态变体", "Derived variant");
    if (origin === "pending_card") return t("待定妆（短片派生）", "Pending (film card)");
    return t("待定妆（项目库）", "Pending (library)");
  };

  const kindLabel = (kind: string) => {
    if (kind === "character") return t("角色", "Character");
    if (kind === "scene") return t("场景", "Scene");
    return t("道具", "Prop");
  };

  return (
    <div className="space-y-4 text-xs">
      <div className="flex items-center justify-between gap-3 flex-wrap">
        <p className="m-0 text-[var(--studio-text-secondary)]">
          {t(
            "以下清单由当前导演分镜实时只读投影生成（含项目已定妆卡与导出时自动生成的待定妆/状态变体卡），不会自动改写项目资产库。",
            "Read-only projection from the active director storyboard. Includes bound project cards and film-derived pending/variant cards.",
          )}
        </p>
        <div className="flex items-center gap-2">
          <button type="button" className="ui-btn text-xs" onClick={onOpenLibrary}>
            {t("切换到项目资产库编辑", "Edit in Project Library")}
          </button>
          <button type="button" className="ui-btn text-xs" disabled={loading} onClick={() => setNonce((n) => n + 1)}>
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
            <span>{t("刷新投影", "Refresh")}</span>
          </button>
        </div>
      </div>

      {error && <div className="ui-card p-3 text-[var(--studio-warn)]" role="alert">{error}</div>}
      {loading && !view && <div className="ui-card p-4 text-[var(--studio-muted)]">{t("正在读取本片资产投影…", "Loading projected assets…")}</div>}

      {view && view.status !== "ready" && (
        <div className="ui-card p-4 space-y-2">
          <div className="font-semibold">
            {view.status === "needs_fix"
              ? t(`已有 ${view.counts.shotCount} 镜分镜，但当前存在待修复项`, `${view.counts.shotCount} shots found, fix diagnostics before delivery`)
              : t("尚未生成导演分镜，可先在「项目资产库」提前准备定妆图与配乐。", "No director storyboard yet. You can prepare assets & music in Project Library first.")}
          </div>
          {view.diagnostics.map((d, i) => <p key={i} className="m-0 text-[var(--studio-warn)]">{d}</p>)}
        </div>
      )}

      {view && view.status === "ready" && (
        <>
          <div className="grid grid-cols-2 sm:grid-cols-5 gap-2">
            <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("角色", "Characters")}</div><div className="text-base font-bold mt-0.5">{view.counts.characterCount}</div></div>
            <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("场景", "Scenes")}</div><div className="text-base font-bold mt-0.5">{view.counts.sceneCount}</div></div>
            <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("道具", "Props")}</div><div className="text-base font-bold mt-0.5">{view.counts.propCount}</div></div>
            <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("已绑定图", "Bound")}</div><div className="text-base font-bold mt-0.5">{view.counts.boundImageCount}</div></div>
            <div className="ui-card p-3"><div className="text-[var(--studio-muted)]">{t("待定妆", "Pending")}</div><div className="text-base font-bold mt-0.5">{view.counts.pendingImageCount}</div></div>
          </div>

          {view.style.anchor && (
            <div className="ui-card px-3.5 py-2.5 flex items-center gap-2 flex-wrap">
              <span className="font-semibold">{t("生效画风", "Active style")}:</span>
              <span>{view.style.anchor}</span>
              <span className="ui-badge">{view.style.source}</span>
            </div>
          )}

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {view.assetCards.map((card) => (
              <div key={`${card.kind}:${card.id}`} className="ui-card p-3.5 space-y-1.5">
                <div className="flex items-center gap-2 flex-wrap">
                  <span className="ui-badge">{kindLabel(card.kind)}</span>
                  <span className="font-semibold text-sm">{card.name}</span>
                  <span className={`ui-badge ml-auto ${card.hasImage ? "ui-badge--accent" : ""}`}>{originLabel(card.origin)}</span>
                </div>
                {card.parentAssetId && (
                  <div className="text-[11px] text-[var(--studio-muted)]">
                    {t("母图依赖", "Parent card")}: <code>{card.parentAssetId}</code>
                  </div>
                )}
                {card.usedInShots.length > 0 && (
                  <div className="text-[11px] text-[var(--studio-text-secondary)]">
                    {t("出现镜头", "Used in shots")}: {card.usedInShots.join("、")}
                  </div>
                )}
                {card.prompt && (
                  <p className="m-0 text-[11px] text-[var(--studio-muted)] line-clamp-3">{card.prompt}</p>
                )}
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
