/**
 * ScriptStudioPanel.tsx —— 工作区 ③「剧本与分镜工作台」。
 *
 * 布局优化：
 * 1. 全页面配备显式整体下拉滚动条（`.studio-page-scroll`），彻底消除挤成一团的无滚动条高度死锁；
 * 2. 顶部「制作模式与编译参数」默认收起为摘要胶囊，点击随时展开；
 * 3. 首屏置顶双栏直出「多切视频分镜块（左）」与「后期 BGM 卡点建议单 + 本集音色速览（右）」，点开即见；
 * 4. 下方顺接可折叠「分集脱水拍摄剧本与原著对照」，兼顾顶层概览与深度改稿。
 */

import React, { useEffect, useRef, useState } from "react";

import { ChevronLeft, ChevronRight, Clapperboard, FileText, Layers, RefreshCw, Save } from "lucide-react";

import { EpisodeBgmCueCard } from "./EpisodeBgmCueCard";
import { EpisodeScriptCard } from "./EpisodeScriptCard";
import { EpisodeShotlistColumn } from "./EpisodeShotlistColumn";
import { ScriptConfigBar } from "./ScriptConfigBar";

import { adaptEpisodePromptDialects, fetchChapterFull, recompileSingleEpisode, saveDramaPack } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { ChapterFull, DramaPack, ScriptCompileConfig } from "../../types";

export const ScriptStudioPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const triggerCompileDrama = useStudioStore((s) => s.triggerCompileDrama);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const pushToast = useStudioStore((s) => s.pushToast);

  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const [cfg, setCfg] = useState<ScriptCompileConfig>({
    chapterNums: [],
    targetEpisodeSec: 0,
    blockDurationSec: 15,
    aspectRatio: "9:16",
    maxLineChars: 18,
    noSubNoBgmLock: true,
    silenceLock: true,
    dialogueMode: "audio_video_sync",
    targetVideoModel: "minimax_h3",
  });
  const [draftPack, setDraftPack] = useState<DramaPack | null>(null);
  const [selectedEpNum, setSelectedEpNum] = useState<number>(1);
  const [lazyChapter, setLazyChapter] = useState<ChapterFull | null>(null);

  useEffect(() => {
    if (activeDetail?.dramaPack) {
      const cloned = structuredClone(activeDetail.dramaPack);
      setDraftPack(cloned);
      if (cloned.compile_config) {
        setCfg((prev) => ({ ...prev, ...cloned.compile_config }));
      }
      if (!cloned.episodes.some((e) => e.episode_num === selectedEpNum)) {
        setSelectedEpNum(cloned.episodes[0]?.episode_num ?? 1);
      }
    } else {
      setDraftPack(null);
    }
  }, [activeDetail?.dramaPack, activeDetail?.overview.slug, selectedEpNum]);

  const episodes = draftPack?.episodes ?? [];
  const currentIdx = episodes.findIndex((e) => e.episode_num === selectedEpNum);
  const currentEp = currentIdx >= 0 ? episodes[currentIdx] : episodes[0] ?? null;
  const targetChNum = currentEp?.source_chapter_num ?? currentEp?.episode_num ?? 1;
  const preloadedChapter = activeDetail?.chapters.find((c) => c.chapterNum === targetChNum);

  useEffect(() => {
    if (!activeDetail || preloadedChapter) {
      setLazyChapter(null);
      return;
    }
    if (!activeDetail.chapterIndex.some((it) => it.chapterNum === targetChNum)) return;
    let cancelled = false;
    void fetchChapterFull(activeDetail.overview.slug, targetChNum)
      .then(({ data }) => {
        if (!cancelled) setLazyChapter(data);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [activeDetail, preloadedChapter, targetChNum]);

  if (!activeDetail) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-[var(--studio-text-muted)]">
        请先在左侧书架选择一部作品。
      </div>
    );
  }

  const matchedChapter = preloadedChapter ?? lazyChapter ?? undefined;

  const updateCurrentEp = (patch: Partial<NonNullable<typeof currentEp>>) => {
    if (!draftPack || !currentEp) return;
    setDraftPack({
      ...draftPack,
      episodes: draftPack.episodes.map((ep) =>
        ep.episode_num === currentEp.episode_num ? { ...ep, ...patch } : ep,
      ),
    });
  };

  const handleSaveEdits = async () => {
    if (!draftPack || busyLabel) return;
    setBusyLabel("正在保存剧本与分镜并重算指纹...");
    try {
      const { data, timestamp } = await saveDramaPack(activeDetail.overview.slug, draftPack);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "剧本、分镜与 BGM 卡点已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
    }
  };

  const handleRecompileEpisode = async () => {
    if (!currentEp || busyLabel) return;
    setBusyLabel(`正在按最新设定重编 EP${String(currentEp.episode_num).padStart(3, "0")}...`);
    try {
      const { data, timestamp } = await recompileSingleEpisode(
        activeDetail.overview.slug,
        currentEp.episode_num,
        cfg,
      );
      applyUpdatedDetail(data, timestamp);
      pushToast("success", `第 ${currentEp.episode_num} 集已按最新设定重编完成！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const handleAdaptAllDialects = async () => {
    if (!currentEp || busyLabel) return;
    setBusyLabel(`正在为 EP${String(currentEp.episode_num).padStart(3, "0")} 生成 4 套视频模型专属提示词...`);
    try {
      const { data, timestamp } = await adaptEpisodePromptDialects(activeDetail.overview.slug, currentEp.episode_num);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", `EP${String(currentEp.episode_num).padStart(3, "0")} 已生成 HappyWan / H3 / Seedance 2.0 / 2.5 四套模型专属提示词！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const jumpToSection = (id: string) => {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  return (
    <div className="h-full flex flex-col min-h-0">
      <ScriptConfigBar
        cfg={cfg}
        hasEpisodes={episodes.length > 0}
        disabled={Boolean(busyLabel) || activeDetail.chapterIndex.length === 0}
        onChange={setCfg}
        onOpenBible={() => setBibleDrawerOpen(true)}
        onCompileAll={() => void triggerCompileDrama(cfg)}
      />

      {!currentEp ? (
        <div className="flex-1 flex flex-col items-center justify-center p-8 text-center space-y-2">
          <div className="serif-heading text-lg font-semibold">当前尚未生成分集剧本与分镜</div>
          <p className="m-0 text-xs text-[var(--studio-text-secondary)]">
            确认上方制作模式与横竖屏规格后，点击右上角「✨ 编译剧本与分镜」即可一键生成。
          </p>
        </div>
      ) : (
        <div ref={scrollContainerRef} className="studio-page-scroll flex-1 min-h-0">
          {/* 吸顶单行集数切换与快捷定位条 */}
          <div className="sticky top-0 z-10 bg-[var(--studio-surface)] border-b border-[var(--studio-border)] px-5 py-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 min-w-0">
              <button
                type="button"
                disabled={currentIdx <= 0}
                onClick={() => currentIdx > 0 && setSelectedEpNum(episodes[currentIdx - 1].episode_num)}
                className="ui-btn p-1.5"
                title="上一集"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>

              <select
                value={currentEp.episode_num}
                onChange={(e) => {
                  setSelectedEpNum(Number(e.target.value));
                  scrollContainerRef.current?.scrollTo({ top: 0, behavior: "smooth" });
                }}
                className="ui-select py-1.5 text-xs font-semibold w-64 sm:w-80"
              >
                {episodes.map((ep) => (
                  <option key={ep.episode_num} value={ep.episode_num}>
                    EP{String(ep.episode_num).padStart(3, "0")} · {ep.title}
                  </option>
                ))}
              </select>

              <button
                type="button"
                disabled={currentIdx < 0 || currentIdx >= episodes.length - 1}
                onClick={() =>
                  currentIdx >= 0 &&
                  currentIdx < episodes.length - 1 &&
                  setSelectedEpNum(episodes[currentIdx + 1].episode_num)
                }
                className="ui-btn p-1.5"
                title="下一集"
              >
                <ChevronRight className="w-4 h-4" />
              </button>

              <div className="hidden 2xl:flex items-center gap-1 ml-2">
                {episodes.slice(0, 12).map((ep) => (
                  <button
                    key={ep.episode_num}
                    type="button"
                    onClick={() => setSelectedEpNum(ep.episode_num)}
                    className={`ui-btn py-1 px-2 text-xs ${
                      currentEp.episode_num === ep.episode_num ? "ui-btn--primary" : ""
                    }`}
                  >
                    EP{String(ep.episode_num).padStart(2, "0")}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button type="button" onClick={() => jumpToSection("shots-bgm-top")} className="ui-btn py-1 px-2.5 text-xs">
                <Clapperboard className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
                <span>分镜与BGM</span>
              </button>
              <button type="button" onClick={() => jumpToSection("script-editor-section")} className="ui-btn py-1 px-2.5 text-xs">
                <FileText className="w-3.5 h-3.5" />
                <span>本集剧本</span>
              </button>
              <button type="button" disabled={Boolean(busyLabel)} onClick={() => void handleRecompileEpisode()} className="ui-btn py-1 px-2.5 text-xs">
                <RefreshCw className="w-3.5 h-3.5" />
                <span>仅重编本集</span>
              </button>
              <button
                type="button"
                disabled={Boolean(busyLabel)}
                onClick={() => void handleAdaptAllDialects()}
                className="ui-btn py-1 px-2.5 text-xs"
                title="保留当前剧情与 @drama 资产不变，一次性生成 HappyWan / MiniMax H3 / Seedance 2.0 / 2.5 四套视频模型专属提示词"
              >
                <Layers className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
                <span>补齐4模型提示词</span>
              </button>
              <button type="button" disabled={Boolean(busyLabel)} onClick={() => void handleSaveEdits()} className="ui-btn ui-btn--primary py-1 px-3 text-xs">
                <Save className="w-3.5 h-3.5" />
                <span>保存修改</span>
              </button>
            </div>
          </div>

          <div className="max-w-7xl mx-auto p-5 space-y-6 pb-12">
            {/* 第一屏核心黄金区：左「多切视频分镜块」 + 右「后期 BGM 卡点与音色栏」点开即见 */}
            <div id="shots-bgm-top" className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
              <div className="xl:col-span-7">
                <EpisodeShotlistColumn
                  episode={currentEp}
                  cfg={cfg}
                  onUpdateBlocks={(nextBlocks) => updateCurrentEp({ video_15s_blocks: nextBlocks })}
                  onCopySuccess={(msg) => pushToast("success", msg)}
                />
              </div>

              <div className="xl:col-span-5">
                <EpisodeBgmCueCard
                  episodeNum={currentEp.episode_num}
                  episodeScript={currentEp.episode_script}
                  cueSheet={currentEp.bgm_cue_sheet}
                  musicPack={activeDetail.musicPack}
                  voiceChars={activeDetail.voiceCast.characters}
                  onChangeCueSheet={(next) => updateCurrentEp({ bgm_cue_sheet: next })}
                  onJumpToVoices={() => setActiveStage("assets")}
                  onCopySuccess={(msg) => pushToast("success", msg)}
                />
              </div>
            </div>

            <EpisodeScriptCard
              episode={currentEp}
              matchedChapter={matchedChapter}
              onChangeEpisode={updateCurrentEp}
              onCopySuccess={(msg) => pushToast("success", msg)}
            />
          </div>
        </div>
      )}
    </div>
  );
};
