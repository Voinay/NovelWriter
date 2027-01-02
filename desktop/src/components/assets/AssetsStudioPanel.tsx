/**
 * AssetsStudioPanel.tsx —— 工作区 ④「角色·道具·声乐设定中心」主容器。
 *
 * 独立于特定下游导出工具，集中管理与编辑作品的人物造型、场景道具、三通道角色音色与配乐词曲。
 */

import React from "react";
import { refreshAfterCasting } from "../fitting/refreshAfterCasting";
import { PendingCast } from "../fitting/PendingCast";
import { FittingRoom } from "../fitting/FittingRoom";

import { BookMarked, Clapperboard, Compass, Mic, Music, Sparkles, Users } from "lucide-react";

import { BgmStudioEditor } from "./BgmStudioEditor";
import { CharacterSheetEditor } from "./CharacterSheetEditor";
import { ScenePropEditor } from "./ScenePropEditor";
import { VoiceStudioEditor } from "./VoiceStudioEditor";
import { FilmAssetsNeededView } from "../shortFilm/FilmAssetsNeededView";

import { useI18n } from "../../i18n";
import { useStudioStore } from "../../store/useStudioStore";

export const AssetsStudioPanel: React.FC = () => {
  const [room, setRoom] = React.useState(false);
  const [filmScope, setFilmScope] = React.useState<"needed" | "library">("needed");
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const activeSource = useStudioStore((s) => s.activeSource);
  const tab = useStudioStore((s) => s.assetsTab);
  const setTab = useStudioStore((s) => s.setAssetsTab);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const triggerSyncArchivist = useStudioStore((s) => s.triggerSyncArchivist);
  const triggerCompileDrama = useStudioStore((s) => s.triggerCompileDrama);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const { t } = useI18n();

  if (!activeDetail) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-[var(--studio-text-muted)]">
        请先在左侧书架选择一部作品。
      </div>
    );
  }

  const charCount = activeDetail.styledAssets.character_sheets.length;
  const spCount =
    activeDetail.styledAssets.scene_sheets.length +
    activeDetail.styledAssets.prop_sheets.length;
  const voiceCount = activeDetail.voiceCast.characters.length;
  const bgmCount = activeDetail.musicPack?.directions.length ?? 0;
  const staleChapters = activeDetail.syncStatus?.staleArchivistChapters ?? [];
  const roleNotice = activeDetail.syncStatus?.roleChangeNotice;

  return (
    <div className="ui-scroll h-full p-6">
      {room && <FittingRoom invitedIds={activeDetail.pendingCast?.actors.map(m => m.actorId)} title={activeDetail.overview.seriesTitle} slug={activeDetail.overview.slug} onClose={(changed) => {
        setRoom(false);
        if (changed) void refreshAfterCasting(activeDetail.overview.slug);
      }} />}
      <div className="max-w-6xl mx-auto space-y-5">
        {!!activeDetail.pendingCast?.actors.length && <PendingCast slug={activeDetail.overview.slug} invite={activeDetail.pendingCast}/>}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="serif-heading text-xl font-bold m-0">
              {t(
                `《${activeDetail.overview.seriesTitle}》 · 角色、场景道具与声乐设定中心`,
                `${activeDetail.overview.seriesTitle} · Cast, Props, Voices & BGM`,
              )}
            </h1>
            <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
              {t(
                "全部视觉提示词、场景绑定陈设、道具尺寸、多语种自建音色库、参考声纹与主题曲歌词均可在此微调保存。",
                "Edit character sheets, scene anchors, atomic props, multilingual custom voices, and BGM packs.",
              )}
            </p>
          </div>

          <div className="flex items-center gap-2">
            <button className="ui-btn ui-btn--primary px-3 py-2 text-xs" disabled={!!busyLabel || !(charCount + spCount)} onClick={() => setRoom(true)}>选角与定妆</button>
            <button type="button" onClick={() => setBibleDrawerOpen(true)} className="ui-btn text-xs">
              <BookMarked className="w-3.5 h-3.5" />
              <span>{t("改原著设定与规则", "Edit Bible")}</span>
            </button>

            {activeSource !== "short_film" && (
              <>
                <button
                  type="button"
                  disabled={Boolean(busyLabel) || activeDetail.chapterIndex.length === 0}
                  onClick={() => void triggerSyncArchivist(false)}
                  className={`ui-btn text-xs ${staleChapters.length > 0 ? "border-[var(--studio-warn)]" : ""}`}
                >
                  <Compass className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
                  <span>
                    {staleChapters.length > 0
                      ? t(`🧭 同步变更章节 (待同步第 ${staleChapters.join(",")} 章)`, `🧭 Sync Changed Ch.${staleChapters.join(",")}`)
                      : t("🧭 专职场记逐章补全角色/道具", "🧭 Sync Chapter Archivist")}
                  </span>
                </button>

                <button
                  type="button"
                  disabled={Boolean(busyLabel) || activeDetail.chapterIndex.length === 0}
                  onClick={() => void triggerCompileDrama()}
                  className="ui-btn ui-btn--primary text-xs"
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  <span>{t("✨ AI 生成/刷新全剧声画设定", "✨ Compile Full Drama Pack")}</span>
                </button>
              </>
            )}
          </div>
        </div>

        {activeSource === "short_film" && (
          <div className="flex items-center gap-2">
            <button
              type="button"
              className={`ui-btn text-xs ${filmScope === "needed" ? "ui-btn--primary" : ""}`}
              onClick={() => setFilmScope("needed")}
            >
              {t("本片所需（只读投影）", "Needed for This Film")}
            </button>
            <button
              type="button"
              className={`ui-btn text-xs ${filmScope === "library" ? "ui-btn--primary" : ""}`}
              onClick={() => setFilmScope("library")}
            >
              {t("项目资产库（人物·场景·道具·音色·配乐）", "Project Asset Library")}
            </button>
          </div>
        )}

        {roleNotice && (
          <div className="rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] px-3.5 py-2.5 text-xs flex flex-wrap items-center justify-between gap-2">
            <span>⚠️ {roleNotice}</span>
            <button
              type="button"
              disabled={Boolean(busyLabel)}
              onClick={() => void triggerSyncArchivist(false)}
              className="ui-btn ui-btn--primary text-[11px] py-1 shrink-0"
            >
              立即同步变更章节
            </button>
          </div>
        )}

        {activeSource === "short_film" && filmScope === "needed" ? (
          <FilmAssetsNeededView slug={activeDetail.overview.slug} onOpenLibrary={() => setFilmScope("library")} />
        ) : (
          <>
            <div className="ui-tabs" role="tablist">
              <button type="button" role="tab" aria-selected={tab === "characters"} onClick={() => setTab("characters")} className="ui-tab">
                <Users className="w-3.5 h-3.5" />
                <span>{t(`角色造型与换装 (${charCount})`, `Characters (${charCount})`)}</span>
              </button>
              <button type="button" role="tab" aria-selected={tab === "scenes_props"} onClick={() => setTab("scenes_props")} className="ui-tab">
                <Clapperboard className="w-3.5 h-3.5" />
                <span>{t(`场景与道具 (${spCount})`, `Scenes & Props (${spCount})`)}</span>
              </button>
              <button type="button" role="tab" aria-selected={tab === "voices"} onClick={() => setTab("voices")} className="ui-tab">
                <Mic className="w-3.5 h-3.5" />
                <span>{t(`多语种音色与自建库 (${voiceCount})`, `Voices & Custom Lib (${voiceCount})`)}</span>
              </button>
              <button type="button" role="tab" aria-selected={tab === "bgm"} onClick={() => setTab("bgm")} className="ui-tab">
                <Music className="w-3.5 h-3.5" />
                <span>{t(`音乐与配乐 (${bgmCount})`, `BGM & Songs (${bgmCount})`)}</span>
              </button>
            </div>

            {tab === "characters" && <CharacterSheetEditor />}
            {tab === "scenes_props" && <ScenePropEditor />}
            {tab === "voices" && <VoiceStudioEditor />}
            {tab === "bgm" && <BgmStudioEditor key={activeDetail.overview.slug} />}
          </>
        )}
      </div>
    </div>
  );
};
