/** 立项与总纲台。成片要求随项目保存，原稿篇幅由文字创作设置独立决定。 */
import { createFilmDraft } from "../shortFilm/filmLaunch";
import { FilmDraftHome } from "../shortFilm/FilmDraftHome";
import { DurationField } from "../script/DurationField";
import React, { useEffect, useState } from "react";
import { ChoiceCardList } from "../greenlight/ChoiceCardList";
import { ExistingProjectArchiveView } from "./ExistingProjectArchiveView";
import { GenreOrientationPicker } from "./GenreOrientationPicker";
import { ImportManuscriptTab } from "./ImportManuscriptTab";
import { createZeroChapterCampaignDraft } from "./campaignDraftSeed";
import { IpStoryLaunchTab } from "./IpStoryLaunchTab";
import { LaunchInvitation } from "./LaunchInvitation";
import { availableSlug } from "./invitation";
import { sameInvite } from "../../services/castPlan";
import { LaunchActionsBar } from "./LaunchActionsBar";
import { PremiseCardDeck } from "./PremiseCardDeck";
import { PremiseStudioBar } from "./PremiseStudioBar";
import { SetupSkillsPicker } from "./SetupSkillsPicker";
import { InspirationButton } from "../inspiration/InspirationButton";
import { useI18n } from "../../i18n";
import { ipVaultService } from "../../services/ipVaultService";
import { skillsService } from "../../services/skillsService";
import {
  confirmPremiseAndWrite, diagnosePremiseCards, importExternalNovel, runExpressCreate, runIdeaDiagnosis, submitGreenlightAnswer,
} from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";
import type { CreationProfile } from "../../types";
import { DEFAULT_PROFILE } from "./profile";
import { GoalPicker } from "../inspiration/GoalPicker";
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
  const [createMode, setCreateMode] = useState<"spark" | "ip_story" | "import">("spark");
  const [slug, setSlug] = useState(availableSlug);
  const launchCast = useStudioStore(s => s.invitation);
  const [editingCast, editCast] = useState(false);
  const actorIds = launchCast?.actors.map(a => a.actorId).join("|");
  useEffect(() => {
    editCast(false);
    if (actorIds) {
      setCreateMode("spark");
      setSlug(old => useStudioStore.getState().projects.some(p => p.slug === old) ? availableSlug() : old);
    }
  }, [actorIds, activeDetail?.overview.slug]);
  const [importTitle, setImportTitle] = useState("");
  const [importGoal, changeImportGoal] = useState<CreationProfile["adaptationGoal"]>();
  const [manuscript, setManuscript] = useState("");
  const [rawIdea, setRawIdea] = useState("");
  const [flavorIds, setFlavorIds] = useState<string[]>([]);
  const [refTitle, setRefTitle] = useState("");
  const [expressCount, setExpressCount] = useState(3);
  const [profile, setProfile] = useState<CreationProfile>(DEFAULT_PROFILE);
  const [selectedSkillIds, setSelectedSkillIds] = useState<string[]>([]);
  const activeSlug = activeDetail?.overview.slug ?? "";
  const savedPremise = activeDetail?.draftSession === "greenlight_session.json" ? null : activeDetail?.premiseSession;
  const savedQuestion = activeDetail?.greenlightSession?.raw_input;
  useEffect(() => {
    if (activeDetail?.chapterIndex.length) return;
    setProfile(p => ({ ...p, adaptationGoal: activeDetail?.creationProfile?.adaptationGoal, episodeLength: activeDetail?.creationProfile?.episodeLength }));
    if (!savedPremise) { if (savedQuestion) setRawIdea(savedQuestion); return; }
    const restoredIdea = savedPremise.original_raw_idea ?? savedPremise.raw_input ?? "";
    if (restoredIdea) setRawIdea(restoredIdea);
    if (savedPremise.flavor_ids?.length) setFlavorIds(savedPremise.flavor_ids);
    if (savedPremise.reference_check?.ref_title) setRefTitle(savedPremise.reference_check.ref_title);
  }, [activeSlug]); // eslint-disable-line react-hooks/exhaustive-deps -- 只在打开草案时还原，改演员不得覆盖正在编辑的点子。
  if (activeDetail?.workspace?.shortFilmEnabled && !activeDetail.chapterIndex.length && !activeDetail.workspace.currentBriefRev)
    return <FilmDraftHome title={activeDetail.overview.seriesTitle} />;
  if (activeDetail && (activeDetail.storyBible?.music_first || activeDetail.chapterIndex.length > 0)) {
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
  const session = activeDetail?.draftSession === "premise_session.json" ? null : activeDetail?.greenlightSession;
  const premiseSession = savedPremise;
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
  const handlePremiseStudio = (refreshCards: boolean, refreshFeedback?: string, batchNote?: string) =>
    runStudioTask(
      refreshCards
        ? t("正在保留原设定并按意见换一批全新故事方案...", "Refreshing 3 story plans with your feedback...")
        : t("正在分析你的点子并生成 3 套带试读的故事方案...", "Analyzing idea & generating 3 story plans..."),
      async () => {
        const cleanSlug = targetSlug.trim();
        await syncSelectedSkillsBeforeLaunch(cleanSlug);
        return diagnosePremiseCards({
          slug: cleanSlug, launchCast,
          rawIdea, profile, flavorIds, refTitle,
          refreshCards,
          refreshFeedback, batchNote,
        });
      },
      () => pushToast("success", t("3 套故事方案与开篇试读已生成！", "3 story plans ready!")),
    );
  const handleConfirmPremise = (selectedTier: string, mixNote: string, numChapters: number, creativeBrief: string) =>
    runStudioTask(
      t("正在自动排查逻辑漏洞并开写正文...", "Auto-checking plot holes & writing pilot chapters..."),
      () => confirmPremiseAndWrite({ slug: targetSlug.trim(), selectedTier, mixNote, numChapters, creativeBrief }),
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
        return runExpressCreate(cleanSlug, rawIdea, expressCount, profile, launchCast);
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
        return runIdeaDiagnosis(cleanSlug, rawIdea, profile, launchCast);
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
        rawManuscript: manuscript,
        profile: { ...profile, adaptationGoal: importGoal },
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
          <div className="flex items-center gap-3">
            <h1 className="serif-heading text-2xl font-bold m-0">
              {activeSlug ? t("继续立项", "Continue draft") : t("新建作品", "New project")}
            </h1>
            {createMode !== "ip_story" && <InspirationButton key={createMode} target={createMode} disabled={!!busyLabel || editingCast}
              goal={createMode === "import" ? importGoal : profile.adaptationGoal}
              otherInput={createMode === "import" ? rawIdea : manuscript}
              profile={!activeDetail && !launchCast?.actors.length ? profile : undefined}
              value={createMode === "import" ? manuscript : rawIdea} onUse={(text, goal) => {
                if (createMode === "import") { setManuscript(text); changeImportGoal(goal); }
                else { setRawIdea(text); setProfile(p => ({...p, adaptationGoal: goal})); }
              }} />}
          </div>
          <div className="ui-tabs" role="tablist">
            <button type="button" role="tab" disabled={editingCast} aria-selected={createMode === "spark"} onClick={() => setCreateMode("spark")} className="ui-tab">
              <span>{t("灵感开新书", "✨ Start from Idea")}</span>
            </button>
            <button type="button" role="tab" disabled={editingCast} aria-selected={createMode === "ip_story"} onClick={() => setCreateMode("ip_story")} className="ui-tab">
              <span>{t("短篇与推广 · 可选 IP", "Short works · Optional IP")}</span>
            </button>
            <button type="button" role="tab" disabled={editingCast} aria-selected={createMode === "import"} onClick={() => setCreateMode("import")} className="ui-tab">
              <span>{t("导入原稿", "📄 Import Manuscript")}</span>
            </button>
          </div>
        </div>
        <div className="ui-card p-5 space-y-4">
          {createMode === "spark" && <>
              <div>
                <label className="block text-xs font-semibold mb-1.5">
                  {t(
                    "想写一个怎样的故事？",
                    "Story Spark / Premise / Core Rules (Even one sentence or picking 1-2 flavor tags above works)",
                  )}
                </label>
                <textarea
                  rows={4} aria-label="故事灵感"
                  value={rawIdea}
                  onChange={(e) => setRawIdea(e.target.value)}
                  placeholder={t(
                    "例如：一个欠债的夜间旧家电维修工，修好老物件就能听见它上一任主人的秘密……",
                    "e.g. A broke night-shift appliance repairman hears secrets from old objects he fixes...",
                  )}
                  className="ui-textarea"
                />
              </div>
              <LaunchInvitation editing={editingCast} edit={editCast} />
          </>}
          {createMode !== "ip_story" && <GoalPicker disabled={!!busyLabel} value={createMode === "import" ? importGoal : profile.adaptationGoal}
            change={g => createMode === "import" ? changeImportGoal(g) : setProfile(p => ({...p, adaptationGoal: g}))} />}
          {createMode !== "ip_story" && <DurationField disabled={!!busyLabel} value={profile.episodeLength} change={episodeLength => setProfile(p => ({ ...p, episodeLength }))} />}
          <details className="group space-y-3" open={createMode === "import"}>
            <summary className="text-xs font-semibold cursor-pointer">
              {t("创作设置", "Settings")} · {profile.genreLabel} · {profile.contentLanguage} · {targetSlug}
            </summary>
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
            activeSlug={activeSlug || undefined} selectedIds={selectedSkillIds} onChange={setSelectedSkillIds}
            disabled={Boolean(busyLabel)} rawIdea={createMode === "import" ? manuscript : rawIdea} profile={profile} flavorIds={flavorIds} onApplyProfile={setProfile}
          />
            {createMode === "spark" &&
              <PremiseStudioBar
                selectedFlavorIds={flavorIds}
                onToggleFlavor={handleToggleFlavor}
                refTitle={refTitle}
                onRefTitleChange={setRefTitle}
                disabled={Boolean(busyLabel)}
              />
            }
          </details>
          {createMode === "ip_story" ? (
            <IpStoryLaunchTab
              slug={targetSlug.trim()} contentLanguage={profile.contentLanguage ?? "zh-CN"}
              selectedSkillIds={selectedSkillIds} busy={Boolean(busyLabel)}
              onShortFilm={activeDetail ? undefined : input => void createFilmDraft(input, t("正在保存短片想法…", "Saving your idea…"))}
              onCreateDraftBrief={(b) => void createZeroChapterCampaignDraft(targetSlug.trim(), b, refreshProjects, selectProject, setActiveStage, pushToast)}
              onLaunch={(inp) => void runStudioTask(t("正在创作短篇...", "Writing a short work..."), () => ipVaultService.launchIpStory(inp), () => { void refreshProjects(); setActiveStage("novel"); })}
            />
          ) : createMode === "spark" ? (
            <LaunchActionsBar
              disabled={Boolean(busyLabel) || editingCast}
              expressCount={expressCount}
              onExpressCountChange={setExpressCount}
              onGeneratePlans={() => void handlePremiseStudio(false)}
              onDiagnoseQA={() => void handleDiagnose()}
              onExpressWrite={() => void handleExpress()}
            />
          ) : (
            <ImportManuscriptTab
              rawIdea={manuscript}
              importTitle={importTitle}
              onRawIdeaChange={setManuscript}
              onImportTitleSuggest={setImportTitle} storyIdea={rawIdea}
              onConfirmImport={() => void handleConfirmImport()}
            />
          )}
        </div>
        {createMode === "spark" && !editingCast && premiseSession && sameInvite(launchCast, premiseSession.launchCast) && (
          <PremiseCardDeck
            key={JSON.stringify([targetSlug, premiseSession.batch_no, premiseSession.cards_pack?.cards?.map(c => c.working_title)])}
            session={premiseSession}
            disabled={Boolean(busyLabel)}
            onRefreshCards={(fb, batch) => void handlePremiseStudio(true, fb, batch)}
            onConfirmAndWrite={(tier, note, count, brief) => void handleConfirmPremise(tier, note, count, brief)}
          />
        )}
        {createMode === "spark" && !editingCast && session?.audit && session?.pending_question && sameInvite(launchCast, session.launchCast) && (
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
