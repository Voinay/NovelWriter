/**
 * SetupPanel.tsx —— 工作区 ①「立项与总纲台」（支持中/英双语界面与多国语言出海建书）。
 */

import React, { useEffect, useState } from "react";

import { ChoiceCardList } from "../greenlight/ChoiceCardList";
import { ExistingProjectArchiveView } from "./ExistingProjectArchiveView";
import { GenreOrientationPicker } from "./GenreOrientationPicker";
import { ImportManuscriptTab } from "./ImportManuscriptTab";
import { LaunchActionsBar } from "./LaunchActionsBar";
import { PremiseCardDeck } from "./PremiseCardDeck";
import { PremiseStudioBar } from "./PremiseStudioBar";
import { SetupSkillsPicker } from "./SetupSkillsPicker";

import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import {
  confirmPremiseAndWrite,
  diagnosePremiseCards,
  importExternalNovel,
  runExpressCreate,
  runIdeaDiagnosis,
  submitGreenlightAnswer,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile } from "../../types";

const DEFAULT_PROFILE: CreationProfile = {
  genreId: "auto",
  genreLabel: "✨ 智能匹配（推荐）",
  orientation: "human_novel",
  perspective: "third",
  targetChapterWords: 3000,
  pacingDensity: "balanced",
  humorWeight: "witty",
  sceneConvergence: true,
  contentLanguage: "zh-CN",
};

export const SetupPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const genrePresets = useStudioStore((s) => s.genrePresets);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const setBusyLabel = useStudioStore((s) => s.setBusyLabel);
  const setProgressEvent = useStudioStore((s) => s.setProgressEvent);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const selectProject = useStudioStore((s) => s.selectProject);
  const startNewProjectDraft = useStudioStore((s) => s.startNewProjectDraft);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const [createMode, setCreateMode] = useState<"spark" | "import">("spark");
  const [slug, setSlug] = useState(`series_${new Date().toISOString().slice(5, 10).replace("-", "")}`);
  const [importTitle, setImportTitle] = useState("");
  const [rawIdea, setRawIdea] = useState("");
  const [flavorIds, setFlavorIds] = useState<string[]>([]);
  const [refTitle, setRefTitle] = useState("");
  const [expressCount, setExpressCount] = useState(3);
  const [profile, setProfile] = useState<CreationProfile>(DEFAULT_PROFILE);
  const [selectedSkillIds, setSelectedSkillIds] = useState<string[]>([]);

  const activeSlug = activeDetail?.overview.slug ?? "";
  const savedPremise = activeDetail?.premiseSession;
  useEffect(() => {
    if (!savedPremise) return;
    const restoredIdea = savedPremise.original_raw_idea ?? savedPremise.raw_input ?? "";
    if (restoredIdea) setRawIdea(restoredIdea);
    if (savedPremise.flavor_ids?.length) setFlavorIds(savedPremise.flavor_ids);
    if (savedPremise.reference_check?.ref_title) setRefTitle(savedPremise.reference_check.ref_title);
  }, [activeSlug, savedPremise]);

  if (activeDetail && activeDetail.chapterIndex.length > 0) {
    return (
      <ExistingProjectArchiveView
        detail={activeDetail}
        onOpenBibleDrawer={() => setBibleDrawerOpen(true)}
        onGoNovelStage={() => setActiveStage("novel")}
        onCloneNewDraft={(seed) => {
          startNewProjectDraft();
          setRawIdea(seed);
        }}
      />
    );
  }

  const targetSlug = activeDetail?.overview.slug ?? slug;
  const session = activeDetail?.greenlightSession;
  const premiseSession = activeDetail?.premiseSession;

  const handleToggleFlavor = (id: string, genreId?: string) => {
    setFlavorIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
    const matched = genreId ? genrePresets.find((g) => g.id === genreId) : undefined;
    if (matched) setProfile((p) => ({ ...p, genreId: matched.id, genreLabel: matched.label }));
  };

  const runStudioTask = async (
    label: string,
    fn: () => Promise<{ data: typeof activeDetail; timestamp: number }>,
    onDone?: (data: NonNullable<typeof activeDetail>) => void,
  ) => {
    if (busyLabel) return;
    setBusyLabel(label);
    try {
      const { data, timestamp } = await fn();
      if (data) {
        applyUpdatedDetail(data, timestamp);
        onDone?.(data);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusyLabel(null);
      setProgressEvent(null);
    }
  };

  const syncSelectedSkillsBeforeLaunch = async (cleanSlug: string) => {
    if (cleanSlug) await skillsService.setProjectEnabledSkills(cleanSlug, selectedSkillIds).catch(() => {});
  };

  const handlePremiseStudio = (refreshCards: boolean, refreshFeedback = "") =>
    runStudioTask(
      refreshCards
        ? t("正在保留原设定并按意见换一批全新故事方案...", "Refreshing 3 story plans with your feedback...")
        : t("正在分析你的点子并生成 3 套带试读的故事方案...", "Analyzing idea & generating 3 story plans..."),
      async () => {
        const cleanSlug = targetSlug.trim();
        await syncSelectedSkillsBeforeLaunch(cleanSlug);
        return diagnosePremiseCards({
          slug: cleanSlug,
          rawIdea,
          profile,
          flavorIds,
          refTitle,
          refreshCards,
          refreshFeedback,
        });
      },
      () => pushToast("success", t("3 套故事方案与开篇试读已生成！", "3 story plans ready!")),
    );

  const handleConfirmPremise = (selectedTier: string, mixNote: string, numChapters: number) =>
    runStudioTask(
      t("正在自动排查逻辑漏洞并开写正文...", "Auto-checking plot holes & writing pilot chapters..."),
      () => confirmPremiseAndWrite({ slug: targetSlug.trim(), selectedTier, mixNote, numChapters }),
      (data) => {
        setActiveStage("novel");
        pushToast("success", t(`《${data.overview.seriesTitle}》已完成逻辑排雷并出书！`, `Created ${data.overview.seriesTitle}!`));
      },
    );

  const handleExpress = () =>
    runStudioTask(
      t("正在按目标创作语种与导向一键开篇...", "Generating pilot chapters in target language..."),
      async () => {
        const cleanSlug = targetSlug.trim();
        await syncSelectedSkillsBeforeLaunch(cleanSlug);
        return runExpressCreate(cleanSlug, rawIdea, expressCount, profile);
      },
      (data) => {
        setActiveStage("novel");
        pushToast("success", t(`《${data.overview.seriesTitle}》开篇已生成！`, `Pilot chapters created for ${data.overview.seriesTitle}!`));
      },
    );

  const handleDiagnose = () =>
    runStudioTask(
      t("正在运行双轨立项体检...", "Running dual-track greenlight diagnosis..."),
      async () => {
        const cleanSlug = targetSlug.trim();
        await syncSelectedSkillsBeforeLaunch(cleanSlug);
        return runIdeaDiagnosis(cleanSlug, rawIdea, profile);
      },
      () => pushToast("success", t("双轨体检与首轮拍板卡已生成！", "Diagnosis & choice cards ready!")),
    );

  const handleConfirmImport = async () => {
    try {
      const cleanSlug = targetSlug.trim();
      await syncSelectedSkillsBeforeLaunch(cleanSlug);
      const { data } = await importExternalNovel({
        slug: cleanSlug,
        seriesTitle: importTitle.trim() || targetSlug.trim(),
        rawManuscript: rawIdea,
        profile,
      });
      await refreshProjects();
      await selectProject(data.slug, true);
      pushToast("success", t(`已导入《${data.seriesTitle}》（共 ${data.chapterCount} 章）！`, `Imported ${data.seriesTitle} (${data.chapterCount} chapters)!`));
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="ui-scroll h-full p-6">
      <div className="max-w-4xl mx-auto space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="serif-heading text-2xl font-bold m-0">
              {t("新建作品 · 出海多语种与叙事导向设定", "New Series · Multilingual & Orientation Setup")}
            </h1>
            <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
              {t(
                "支持中文及英/日/韩/西/德多国语言原生创作与出海改编；开书后所有设定仍可随时微调。",
                "Create native serial novels & short dramas in Chinese, English, Japanese, Korean, Spanish, or German.",
              )}
            </p>
          </div>

          <div className="ui-tabs" role="tablist">
            <button type="button" role="tab" aria-selected={createMode === "spark"} onClick={() => setCreateMode("spark")} className="ui-tab">
              <span>{t("✨ 灵感开新书", "✨ Start from Idea")}</span>
            </button>
            <button type="button" role="tab" aria-selected={createMode === "import"} onClick={() => setCreateMode("import")} className="ui-tab">
              <span>{t("📄 导入多语种原稿", "📄 Import Manuscript")}</span>
            </button>
          </div>
        </div>

        <div className="ui-card p-5 space-y-4">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="block text-xs font-semibold mb-1">
                {t("新项目英文标识 (Project Slug)", "Project Slug (ASCII ID)")}
              </label>
              <input
                value={targetSlug}
                onChange={(e) => setSlug(e.target.value)}
                disabled={Boolean(activeDetail)}
                className="ui-input font-mono text-xs"
              />
            </div>
            {createMode === "import" && (
              <div>
                <label className="block text-xs font-semibold mb-1">
                  {t("作品书名", "Series Title")}
                </label>
                <input
                  value={importTitle}
                  onChange={(e) => setImportTitle(e.target.value)}
                  placeholder={t("例如：The Silver Contract / 剑来苍穹", "e.g. The Silver Contract")}
                  className="ui-input text-xs"
                />
              </div>
            )}
          </div>

          <GenreOrientationPicker genres={genrePresets} profile={profile} onChange={setProfile} />

          <SetupSkillsPicker
            activeSlug={activeSlug || undefined}
            selectedIds={selectedSkillIds}
            onChange={setSelectedSkillIds}
            disabled={Boolean(busyLabel)}
          />

          {createMode === "spark" ? (
            <>
              <PremiseStudioBar
                selectedFlavorIds={flavorIds}
                onToggleFlavor={handleToggleFlavor}
                refTitle={refTitle}
                onRefTitleChange={setRefTitle}
                disabled={Boolean(busyLabel)}
              />

              <div>
                <label className="block text-xs font-semibold mb-1.5">
                  {t(
                    "故事脑洞 / 主角处境 / 核心设定（写一句话也行，或者只点上面 1～2 个口味标签直接出方案）",
                    "Story Spark / Premise / Core Rules (Even one sentence or picking 1-2 flavor tags above works)",
                  )}
                </label>
                <textarea
                  rows={4}
                  value={rawIdea}
                  onChange={(e) => setRawIdea(e.target.value)}
                  placeholder={t(
                    "例如：一个欠债的夜间旧家电维修工，修好老物件就能听见它上一任主人的秘密……（留空也可只选上方口味标签）",
                    "e.g. A broke night-shift appliance repairman hears secrets from old objects he fixes...",
                  )}
                  className="ui-textarea"
                />
              </div>

              <LaunchActionsBar
                disabled={Boolean(busyLabel)}
                expressCount={expressCount}
                onExpressCountChange={setExpressCount}
                onGeneratePlans={() => void handlePremiseStudio(false)}
                onDiagnoseQA={() => void handleDiagnose()}
                onExpressWrite={() => void handleExpress()}
              />
            </>
          ) : (
            <ImportManuscriptTab
              rawIdea={rawIdea}
              importTitle={importTitle}
              onRawIdeaChange={setRawIdea}
              onImportTitleSuggest={setImportTitle}
              onConfirmImport={() => void handleConfirmImport()}
            />
          )}
        </div>

        {premiseSession && (
          <PremiseCardDeck
            session={premiseSession}
            disabled={Boolean(busyLabel)}
            onRefreshCards={(fb) => void handlePremiseStudio(true, fb)}
            onConfirmAndWrite={(tier, note, count) => void handleConfirmPremise(tier, note, count)}
          />
        )}

        {session?.audit && session?.pending_question && (
          <ChoiceCardList
            question={session.pending_question}
            disabled={Boolean(busyLabel)}
            onSubmitAnswer={(choice, chCount) => {
              void (async () => {
                setBusyLabel(t("正在提交拍板决议...", "Submitting decision..."));
                try {
                  const { data, timestamp } = await submitGreenlightAnswer(targetSlug.trim(), choice, chCount);
                  applyUpdatedDetail(data, timestamp);
                  if (data.chapterIndex.length > 0) setActiveStage("novel");
                } catch (err) {
                  pushToast("error", err instanceof Error ? err.message : String(err));
                } finally {
                  setBusyLabel(null);
                  setProgressEvent(null);
                }
              })();
            }}
          />
        )}
      </div>
    </div>
  );
};
