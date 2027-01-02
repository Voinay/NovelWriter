/**
 * CampaignWorkspacePanel.tsx —— IP 单元故事、节日宣传与商业合作项目的双轨工作区面板。
 *
 * 完整串联「版本化 Brief → 三案比稿与独立冻结批准 → 内部样稿/正式交付导出（exported）→ 独立对外发布确认（published）」。
 */

import React, { useCallback, useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, Eye, PackageCheck, Send, ShieldAlert } from "lucide-react";

import { CampaignBriefForm } from "./CampaignBriefForm";
import { CampaignPitchBoard, type ActionOutcome, type VisiblePitchGuard } from "./CampaignPitchBoard";

import {
  approveCampaignPitch,
  buildCampaignDelivery,
  computeExactBytesSha256,
  confirmCampaignPublish,
  fetchCampaignWorkspace,
  generateCampaignPitches,
  importWorkingDraftPitch,
  listIpCampaignEvents,
  revokeCampaignApproval,
  saveCampaignBrief,
  updateCampaignPitch,
} from "../../services/campaignService";
import { useStudioStore } from "../../store/useStudioStore";
import { useI18n } from "../../i18n";
import { registerUnsavedGuard, unregisterUnsavedGuard } from "../../store/unsavedGuard";

import type { CampaignBrief, CampaignWorkspaceState, IpEventEntry } from "../../types";

export const CampaignWorkspacePanel: React.FC = () => {
  const { t } = useI18n();
  const [briefDirty, setBriefDirty] = useState(false);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const selectProject = useStudioStore((s) => s.selectProject);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const enterCampaignShortFilm = useStudioStore((s) => s.enterCampaignShortFilm);
  const pushToast = useStudioStore((s) => s.pushToast);

  useEffect(() => {
    if (!briefDirty) {
      unregisterUnsavedGuard("campaign-brief");
      return;
    }
    registerUnsavedGuard("campaign-brief", t("活动 Brief 有未保存修改", "Campaign brief has unsaved edits"), false);
    return () => unregisterUnsavedGuard("campaign-brief");
  }, [briefDirty, t]);

  const [state, setState] = useState<CampaignWorkspaceState | null>(null);
  const [independent, setIndependent] = useState(false);
  const [ipEvents, setIpEvents] = useState<IpEventEntry[]>([]);
  const [channelNote, setChannelNote] = useState("");
  const [busy, setBusy] = useState(false);

  const slug = activeDetail?.overview.slug ?? "";
  const ws = activeDetail?.workspace;

  const reload = useCallback(async () => {
    if (!slug) return;
    try {
      const { data } = await fetchCampaignWorkspace(slug);
      setState(data);
      if (ws?.ipId) {
        const evRes = await listIpCampaignEvents(ws.ipId);
        setIpEvents(evRes.data);
      } else {
        setIpEvents([]);
      }
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  }, [slug, ws?.ipId, pushToast]);

  useEffect(() => {
    void reload();
  }, [reload]);

  if (!activeDetail || !ws) return null;

  const bibleObj = activeDetail.storyBible as Record<string, unknown>;
  const existingIntent =
    (typeof bibleObj.creative_intent === "string" && bibleObj.creative_intent.trim()) ||
    (activeDetail.storyBible.logline ?? "").trim();
  const targetSec =
    (typeof bibleObj.target_duration_sec === "number" && bibleObj.target_duration_sec) || 0;
  const storySec =
    (typeof bibleObj.story_budget_sec === "number" && bibleObj.story_budget_sec) || 0;

  const seedBrief: CampaignBrief = state?.latestBrief?.brief ?? {
    identity: {
      title: activeDetail.overview.seriesTitle,
      projectMode: ws.projectMode === "serial_novel" ? "ip_story" : ws.projectMode,
      storyType: ws.storyType ?? "unit_story",
      primaryIpId: ws.ipId ?? null,
      primaryIpName: ws.ipName ?? null,
      coIpIds: ws.coIpIds ?? [],
      audience: "",
      channels: [],
      contentLanguage: activeDetail.overview.contentLanguage ?? "zh-CN",
      ownerReviewer: "",
    },
    summaryPrompt: existingIntent,
    lockedStoryFacts: [],
    lastingRequirements: [],
    castAndRights: [],
    sound: { noDialogue: false, noCharacterVoice: false, noNarration: false, noSfx: false, requireSpokenPitch: false },
    commercial: null,
    durationBudget: {
      durationMode: activeDetail.creationProfile?.episodeLength?.mode ?? (targetSec ? "reference" : "ceiling"),
      deliveryTargetSec: targetSec,
      storyBudgetSec: storySec,
      targetStoryChars: 600,
      deliveryKind: ws.deliveryKind === "copy_only" ? "copy_only" : "short_story_and_copy",
      aspectRatios: ["9:16"],
    },
    acceptanceCriteria: [],
    campaignAssets: [],
  };

  const isReadOnly = ws.metadataConflict || ws.projectMode === "unknown_readonly";
  const canOpenFilm = !isReadOnly && ws.deliveryKind !== "copy_only" && ws.allowedActions.includes("short_film_open");
  const canDeliverAction = ws.allowedActions.includes("deliver");

  const run = async (fn: () => Promise<void>, okMsg: string): Promise<ActionOutcome> => {
    setBusy(true);
    try {
      await fn();
      if (useStudioStore.getState().activeSlug !== slug) return { ok: true };
      await reload();
      await refreshProjects();
      if (useStudioStore.getState().activeSlug === slug) await selectProject(slug, false);
      pushToast("success", okMsg);
      return { ok: true };
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      pushToast("error", message);
      return { ok: false, error: message };
    } finally {
      setBusy(false);
    }
  };

  const handleApproveWithGuard = async (rev: number, pid: string, note: string, guard: VisiblePitchGuard): Promise<ActionOutcome> => {
    let confirmSha: string | null = null;
    const ch1 = activeDetail.chapters.find((c) => c.chapterNum === 1);
    if (ch1 && state?.latestBrief?.brief.durationBudget.deliveryKind !== "copy_only") {
      const ok = window.confirm("检测到本项目已有第 1 章正文，批准新提案将自动备份旧章节后替换 chapters/ch_001.md，确定继续？");
      if (!ok) return { ok: false, error: "已取消批准" };
      confirmSha = await computeExactBytesSha256(ch1.text);
    }
    return run(async () => {
      await approveCampaignPitch({
        slug, briefRev: rev, pitchId: pid, approverNote: note, confirmReplaceSha256: confirmSha, ...guard,
      });
    }, "提案已批准并冻结精确字节快照！");
  };

  return (
    <div className="ui-scroll h-full p-5">
      <div className="max-w-4xl mx-auto space-y-4">
        {isReadOnly && (
          <div className="p-3 rounded-lg border border-rose-500 text-xs text-rose-600 dark:text-rose-300 flex items-center gap-2">
            <ShieldAlert className="w-4 h-4 shrink-0" />
            <span>{ws.blockedReasons.write ?? "检测到元数据冲突或未知模式，当前仅允许只读查看。"}</span>
          </div>
        )}

        {ws.isLegacyCompat && (
          <div className="p-3 rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] text-xs space-y-1">
            <div className="font-semibold flex items-center gap-1.5">
              <AlertTriangle className="w-3.5 h-3.5 text-[var(--studio-warn)]" />
              <span>旧版 IP 项目兼容审读模式（原有正文与故事圣经均完整保留）</span>
            </div>
            <div className="text-[var(--studio-text-secondary)]">
              缺失项：{ws.missingFields.join("；")}。核对下方信息并保存后即可建立第 1 版结构化 Brief。
            </div>
          </div>
        )}

        {canOpenFilm && <div className="ui-card px-4 py-3 flex items-center justify-between flex-wrap gap-2 text-xs">
          <span>{t("先看短片方向，保留活动三案和原批准记录。", "Develop a film idea separately from campaign pitches and approvals.")}</span>
          <button type="button" disabled={busy || !state} className="ui-btn text-xs" onClick={() => {
            void enterCampaignShortFilm({ initialText: seedBrief.summaryPrompt, briefRev: state?.latestBrief?.revision });
          }}>{t("进入短片工作稿（内部）", "Open Short-Film Working Copy")}</button>
        </div>}
        <div
          onChangeCapture={() => setBriefDirty(true)}
          onClickCapture={(e) => {
            if ((e.target as HTMLElement | null)?.closest('button[type="button"]')) setBriefDirty(true);
          }}
        >
        <CampaignBriefForm
          key={`${slug}-${state?.latestBrief?.revision ?? 0}`}
          slug={slug}
          initialBrief={seedBrief}
          currentRev={state?.latestBrief?.revision}
          busy={busy || isReadOnly}
          onSave={async (b) => {
            const result = await run(async () => { await saveCampaignBrief(slug, b, state?.latestBrief?.revision ?? null); }, "新版本 Brief 已不可变落盘！");
            if (result.ok) setBriefDirty(false);
          }}
        />
        </div>

        {(ws.workflowStatus === "source_edited_unapproved" || ws.workflowStatus === "approval_missing") && (
          <div className="p-3 rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] text-xs flex items-center gap-2">
            <AlertTriangle className="w-4 h-4 shrink-0 text-[var(--studio-warn)]" />
            <span>{ws.blockedReasons.compile_drama ?? "当前工作稿尚未重新确认批准，可继续编辑但禁止送入分镜、有声书或对外导出。"}</span>
          </div>
        )}

        <label className="flex items-center gap-2 text-xs">
          <input type="checkbox" checked={independent} disabled={busy || isReadOnly} onChange={e => setIndependent(e.target.checked)} />
          生成三案时另请模型匿名试读（增加一次文本评选，结论不明确最多再补问一次，可全部不推荐，不自动批准）
        </label>
        <CampaignPitchBoard
          slug={slug}
          latestBriefRev={state?.latestBrief?.revision}
          pack={state?.latestPitches}
          approval={state?.currentApproval}
          busy={busy || isReadOnly}
          onGenerate={() => run(async () => { await generateCampaignPitches(slug, state?.latestBrief?.revision ?? null, independent); }, "已生成 3 份候选提案！")}
          onImportDraft={(payload) => run(async () => { await importWorkingDraftPitch({ slug, briefRev: state?.latestBrief?.revision ?? null, ...payload }); }, "已有选稿已导入为可编辑工作稿（未自动批准）！")}
          onUpdatePitch={(rev, pid, story, copy, guard) => run(async () => { await updateCampaignPitch({ slug, briefRev: rev, pitchId: pid, storyDraft: story, promoCopy: copy, ...guard }); }, "候选修订已保存（不会污染旧批准快照）！")}
          onApprove={handleApproveWithGuard}
          onRevoke={(reason) => run(async () => { await revokeCampaignApproval(slug, reason); }, "已撤销批准并阻断后续导出、发布与下游编译")}
        />

        {state && (
          <div className="ui-card p-4 space-y-3 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-bold text-sm flex items-center gap-1.5">
                <PackageCheck className="w-4 h-4 text-[var(--studio-accent)]" />
                <span>③ 四层核查、可追溯导出（exported）与正式发布确认（published）</span>
              </span>
              <div className="flex flex-wrap items-center gap-2">
                <input value={channelNote} onChange={(e) => setChannelNote(e.target.value)} className="ui-input text-xs w-40" placeholder="投放渠道备注（可选）" />
                <button
                  type="button"
                  disabled={busy || isReadOnly || !state.checks.canInternalExport}
                  onClick={() => void run(async () => { await buildCampaignDelivery(slug, channelNote, "internal_review"); }, "已导出内部审阅样稿（不会标记为已发布）！")}
                  className="ui-btn text-xs"
                >
                  <Eye className="w-3.5 h-3.5" />
                  <span>导出内部审阅样稿</span>
                </button>
                <button
                  type="button"
                  disabled={busy || isReadOnly || !canDeliverAction || !state.checks.canReleaseExport}
                  onClick={() => void run(async () => { await buildCampaignDelivery(slug, channelNote, "release_export"); }, "正式交付包已导出（状态：exported），请核验后再确认发布！")}
                  className="ui-btn ui-btn--primary text-xs"
                >
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  <span>导出正式交付包</span>
                </button>
              </div>
            </div>

            {state.checks.hardBlockers.length > 0 && (
              <div className="p-2 rounded border border-rose-500/40 text-rose-600 dark:text-rose-300">
                阻断项：{state.checks.hardBlockers.join("；")}
              </div>
            )}
            {state.checks.reviewWarnings.length > 0 && (
              <div className="p-2 rounded border border-[var(--studio-warn)] text-[var(--studio-warn)]">
                复核提醒：{state.checks.reviewWarnings.join("；")}
              </div>
            )}
            <div className="text-[11px] text-[var(--studio-text-muted)]">
              广告可识别性：{state.checks.adDisclosureRequired ? "须标注" : "非商单"} · AI 生成标识：{state.checks.aiLabelRequired ? "须保留" : "人工核实"} · {state.checks.complianceNote}
            </div>
            {state.deliveries.length > 0 && (
              <div className="space-y-1.5">
                {state.deliveries.map((d) => (
                  <div key={d.deliveryId} className="p-2 rounded bg-[var(--studio-elevated)] flex flex-wrap items-center justify-between gap-2 text-[11px]">
                    <span className="font-mono">
                      {d.deliveryId} · [{d.releaseStatus ?? d.exportMode ?? "exported"}] · rev {d.briefRev} · {d.deliveryKind} · {d.files.length} 个文件
                    </span>
                    {d.releaseStatus === "exported" && (
                      <button
                        type="button"
                        disabled={busy || isReadOnly || !state.checks.canPublish}
                        onClick={() => void run(async () => { await confirmCampaignPublish(slug, d.deliveryId, channelNote || null); }, "已确认正式对外发布并幂等登记 IP 事记！")}
                        className="ui-btn ui-btn--primary py-0.5 px-2 text-[11px]"
                      >
                        <Send className="w-3 h-3" />
                        <span>确认对外发布</span>
                      </button>
                    )}
                    {d.releaseStatus === "published" && <span className="ui-badge ui-badge--success">已发布</span>}
                    {d.releaseStatus === "internal_review" && <span className="ui-badge">仅内部审阅</span>}
                  </div>
                ))}
              </div>
            )}
            {ipEvents.length > 0 && (
              <div className="pt-2 border-t border-[var(--studio-border)] space-y-1">
                <div className="font-semibold text-[11px]">同 IP 已正式发布事记（{ipEvents.length}）</div>
                {ipEvents.slice(0, 5).map((ev) => (
                  <div key={ev.eventId} className="text-[11px] text-[var(--studio-text-secondary)]">
                    • 《{ev.title}》（{ev.slug} · {ev.storyType} · rev {ev.briefRev}）
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
