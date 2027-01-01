/**
 * CampaignPitchBoard.tsx —— 一份 Brief 下的三案对照、已有选稿导入与“所见即所批”显式批准台。
 *
 * 关键保护：编辑中禁用批准、跨工作台/切换作品/关闭窗口保护并按项目+批次+候选暂存可恢复草稿，
 * 恢复后继续校验版本与摘要，保存或导入冲突时保留输入并展示报错。
 */

import React, { useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, EyeOff, FileInput, RotateCcw, Sparkles } from "lucide-react";

import {
  clearPitchDraftCache,
  clearPitchDraftCacheIfMatching,
  findPitchDraftCache,
  getEditorSessionId,
  savePitchDraftCache,
} from "./pitchDraftCache";
import { setUnsavedEditGuard } from "../../store/unsavedGuard";

import type { PitchApproval, PitchCandidate, PitchPack } from "../../types";

export interface VisiblePitchGuard {
  expectedBatchId?: string | null;
  expectedCandidateRev?: number | null;
  expectedContentSha256?: string | null;
}

export interface ActionOutcome {
  ok: boolean;
  error?: string;
}

interface Props {
  slug: string;
  latestBriefRev?: number | null;
  pack?: PitchPack | null;
  approval?: PitchApproval | null;
  busy: boolean;
  onGenerate: () => Promise<ActionOutcome>;
  onImportDraft: (payload: { workingTitle: string; storyDraft: string; promoCopy: string; sourceNote: string }) => Promise<ActionOutcome>;
  onUpdatePitch: (briefRev: number, pitchId: string, storyDraft: string, promoCopy: string, guard: VisiblePitchGuard) => Promise<ActionOutcome>;
  onApprove: (briefRev: number, pitchId: string, note: string, guard: VisiblePitchGuard) => Promise<ActionOutcome>;
  onRevoke: (reason: string) => Promise<ActionOutcome>;
}

const guardFor = (pack: PitchPack, cand: PitchCandidate): VisiblePitchGuard => ({
  expectedBatchId: pack.batchId ?? null,
  expectedCandidateRev: cand.candidateRev ?? null,
  expectedContentSha256: cand.contentSha256 ?? null,
});

export const CampaignPitchBoard: React.FC<Props> = ({
  slug, latestBriefRev, pack, approval, busy, onGenerate, onImportDraft, onUpdatePitch, onApprove, onRevoke,
}) => {
  const [blindMode, setBlindMode] = useState(false);
  const [showImport, setShowImport] = useState(false);
  const [importTitle, setImportTitle] = useState("");
  const [importSource, setImportSource] = useState("沿用已有选稿（历史试读卡）");
  const [importStory, setImportStory] = useState("");
  const [importCopy, setImportCopy] = useState("");
  const [importError, setImportError] = useState<string | null>(null);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editSessionId, setEditSessionId] = useState<string>(() => getEditorSessionId());
  const [editBaseBatchId, setEditBaseBatchId] = useState<string | null>(null);
  const [editBaseRev, setEditBaseRev] = useState<number | null>(null);
  const [editBaseSha, setEditBaseSha] = useState<string | null>(null);
  const [editOrigStory, setEditOrigStory] = useState("");
  const [editOrigCopy, setEditOrigCopy] = useState("");
  const [editStory, setEditStory] = useState("");
  const [editCopy, setEditCopy] = useState("");
  const [editError, setEditError] = useState<string | null>(null);
  const [cacheFailed, setCacheFailed] = useState(false);
  const [recoveredHint, setRecoveredHint] = useState(false);
  const [note, setNote] = useState("");

  const isEditingAny = editingId !== null;
  const isEditDirty = isEditingAny && (editStory !== editOrigStory || editCopy !== editOrigCopy);
  const editingCand = isEditingAny ? pack?.candidates.find((c) => c.pitchId === editingId) ?? null : null;
  const externalChanged = Boolean(
    isEditingAny &&
      ((pack?.batchId ?? null) !== editBaseBatchId ||
        (editingCand?.candidateRev ?? null) !== editBaseRev ||
        (editingCand?.contentSha256 ?? null) !== editBaseSha),
  );
  const isApprovedStale = Boolean(approval && latestBriefRev && approval.briefRev !== latestBriefRev);

  // 切回工作台或重开项目时自动恢复该批次下未保存草稿（优先匹配本窗口会话，重开时继承原会话 ID）
  useEffect(() => {
    if (!pack || !slug || isEditingAny) return;
    const batchKey = pack.batchId ?? `rev-${pack.briefRev}`;
    const cached = findPitchDraftCache(slug, pack.briefRev, batchKey, pack.candidates.map((c) => c.pitchId), editSessionId);
    if (!cached) return;
    const cand = pack.candidates.find((c) => c.pitchId === cached.pitchId);
    if (!cand) return;
    setEditingId(cand.pitchId);
    setEditSessionId(cached.sessionId);
    setEditBaseBatchId(pack.batchId ?? null);
    setEditBaseRev(cached.baseRev);
    setEditBaseSha(cached.baseSha);
    setEditOrigStory(cand.storyDraft);
    setEditOrigCopy(cand.promoCopy);
    setEditStory(cached.storyDraft);
    setEditCopy(cached.promoCopy);
    setRecoveredHint(true);
    setEditError(null);
  }, [slug, pack?.briefRev, pack?.batchId]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (isEditDirty && pack && editingId) {
      const batchKey = editBaseBatchId ?? pack.batchId ?? `rev-${pack.briefRev}`;
      const ok = savePitchDraftCache({
        sessionId: editSessionId, slug, briefRev: pack.briefRev, batchId: batchKey, pitchId: editingId,
        baseRev: editBaseRev, baseSha: editBaseSha, storyDraft: editStory, promoCopy: editCopy, savedAt: Date.now(),
      });
      setCacheFailed(!ok);
      setUnsavedEditGuard("候选提案有未保存的修订内容", ok);
      const onBeforeUnload = (e: BeforeUnloadEvent) => { e.preventDefault(); e.returnValue = ""; };
      window.addEventListener("beforeunload", onBeforeUnload);
      return () => { window.removeEventListener("beforeunload", onBeforeUnload); setUnsavedEditGuard(null, false); };
    }
    if (isEditingAny && !isEditDirty && !externalChanged && pack && editingId) {
      clearPitchDraftCacheIfMatching(slug, pack.briefRev, editBaseBatchId ?? pack.batchId ?? `rev-${pack.briefRev}`, editingId, editSessionId, editBaseRev, editBaseSha);
      setRecoveredHint(false);
    }
    setCacheFailed(false);
    setUnsavedEditGuard(null, false);
    return undefined;
  }, [isEditingAny, isEditDirty, externalChanged, slug, pack, editingId, editSessionId, editBaseBatchId, editBaseRev, editBaseSha, editStory, editCopy]);

  const confirmDiscardUnsaved = (actionLabel: string) =>
    !isEditDirty || window.confirm(`当前候选有未保存的编辑内容，${actionLabel}将丢失未保存修改，确定继续？`);

  const clearCurrentDraft = () => {
    if (pack && editingId) {
      clearPitchDraftCache(slug, pack.briefRev, editBaseBatchId ?? pack.batchId ?? `rev-${pack.briefRev}`, editingId, editSessionId);
    }
    setUnsavedEditGuard(null);
    setRecoveredHint(false);
  };

  const startEditing = (currentPack: PitchPack, cand: PitchCandidate) => {
    if (editingId && editingId !== cand.pitchId && !confirmDiscardUnsaved("切换候选")) return;
    if (editingId && editingId !== cand.pitchId) clearCurrentDraft();
    setEditSessionId(getEditorSessionId());
    setEditingId(cand.pitchId);
    setEditBaseBatchId(currentPack.batchId ?? null);
    setEditBaseRev(cand.candidateRev ?? null);
    setEditBaseSha(cand.contentSha256 ?? null);
    setEditOrigStory(cand.storyDraft);
    setEditOrigCopy(cand.promoCopy);
    setEditStory(cand.storyDraft);
    setEditCopy(cand.promoCopy);
    setRecoveredHint(false);
    setEditError(null);
  };

  const cancelEditing = () => {
    if (!confirmDiscardUnsaved("取消编辑")) return;
    clearCurrentDraft();
    setEditingId(null);
    setEditError(null);
  };

  return (
    <div className="ui-card p-4 space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span className="font-bold text-sm">② 三案比稿 / 已有选稿导入与独立批准</span>
          {pack && (
            <button type="button" onClick={() => setBlindMode((v) => !v)} className="ui-btn ui-btn--ghost text-[11px] py-0.5 px-2">
              <EyeOff className="w-3 h-3" />
              <span>{blindMode ? "退出盲读" : "隐藏模型盲读"}</span>
            </button>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <button type="button" disabled={busy || !latestBriefRev} onClick={() => { if (!showImport && !confirmDiscardUnsaved("打开选稿导入")) return; setImportError(null); setShowImport((v) => !v); }} className="ui-btn text-xs">
            <FileInput className="w-3.5 h-3.5" />
            <span>{showImport ? "收起选稿导入" : "导入已有选稿（0 费用）"}</span>
          </button>
          <button type="button" disabled={busy || !latestBriefRev} onClick={() => { if (!confirmDiscardUnsaved("重新生成三案")) return; void onGenerate().then((r) => { if (r.ok) { clearCurrentDraft(); setEditingId(null); setEditError(null); } }); }} className="ui-btn ui-btn--primary text-xs">
            <Sparkles className="w-3.5 h-3.5" />
            <span>{pack ? `按 rev ${latestBriefRev} 重出三案` : "一次生成三份提案"}</span>
          </button>
        </div>
      </div>

      {isEditingAny && (
        <div className="p-2.5 rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] text-[11.5px] flex items-center gap-2">
          <AlertTriangle className="w-4 h-4 shrink-0 text-[var(--studio-warn)]" />
          <span>
            {externalChanged
              ? "检测到磁盘批次或候选版本已变更，已保留你的未保存编辑内容；请先核对差异或复制后再刷新。"
              : cacheFailed
                ? "⚠️ 本地草稿暂存失败：离开或关闭将丢失当前修改，请先点击「保存候选修订」落盘。"
                : recoveredHint
                  ? "已自动恢复你此前未保存的候选修订草稿：编辑期间已禁用「批准此版」，请先保存修订或取消后再批准。"
                  : "正在编辑候选稿件：编辑期间已禁用「批准此版」，请先点击「保存候选修订」或「取消」后再批准。"}
          </span>
        </div>
      )}

      {!blindMode && pack?.independentRead && <p className="text-xs leading-relaxed">独立试读 · {pack.independentRead}</p>}
      {showImport && (
        <div className="p-3 rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] space-y-2">
          <div className="font-semibold">沿用已有选稿为可编辑工作稿（无需重抽三案，不会自动批准或授予演员权限）</div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <input value={importTitle} onChange={(e) => setImportTitle(e.target.value)} className="ui-input text-xs" placeholder="作品标题（如：风车节拍）" />
            <input value={importSource} onChange={(e) => setImportSource(e.target.value)} className="ui-input text-xs" placeholder="选稿来源说明（仅作溯源，不写入剧情摘要）" />
          </div>
          <textarea rows={4} value={importStory} onChange={(e) => setImportStory(e.target.value)} className="ui-textarea text-xs w-full" placeholder="粘贴已有选稿正文（保留原始场景与动作）" />
          <textarea rows={2} value={importCopy} onChange={(e) => setImportCopy(e.target.value)} className="ui-textarea text-xs w-full" placeholder="可选配套宣发文案" />
          {importError && <div className="p-2 rounded border border-rose-500/50 text-rose-600 dark:text-rose-300 text-[11px]">导入未完成（已保留输入）：{importError}</div>}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setShowImport(false)} className="ui-btn text-xs">取消</button>
            <button
              type="button"
              disabled={busy || !importTitle.trim() || (!importStory.trim() && !importCopy.trim())}
              onClick={async () => {
                setImportError(null);
                const res = await onImportDraft({ workingTitle: importTitle.trim(), storyDraft: importStory, promoCopy: importCopy, sourceNote: importSource.trim() });
                if (res.ok) setShowImport(false);
                else setImportError(res.error ?? "导入失败，请检查输入");
              }}
              className="ui-btn ui-btn--primary text-xs"
            >
              导入为工作稿（待人工确认批准）
            </button>
          </div>
        </div>
      )}

      {approval && (
        <div className={`p-2.5 rounded-lg border flex flex-wrap items-center justify-between gap-2 ${approval.revoked || isApprovedStale ? "border-[var(--studio-warn)] bg-[var(--studio-elevated)]" : "border-[var(--studio-success)] bg-[var(--studio-elevated)]"}`}>
          <div>
            <strong>{approval.revoked ? "已撤销批准" : isApprovedStale ? "旧批准已过期（Brief 已更新）" : "当前已批准"}</strong>
            {" · "}Brief rev {approval.briefRev} · 提案 {approval.pitchId} · 批次 `{approval.batchId || "legacy"}` · 来源 `{approval.sourceRelPath}`
          </div>
          {!approval.revoked && (
            <button type="button" disabled={busy} onClick={() => void onRevoke("人工撤回重新复核")} className="ui-btn text-[11px] py-1">
              <RotateCcw className="w-3 h-3" />
              <span>撤销批准</span>
            </button>
          )}
        </div>
      )}

      {!pack ? (
        <p className="text-[var(--studio-text-muted)] m-0">先保存结构化 Brief，再点击「导入已有选稿（0 费用）」或「一次生成三份提案」。未批准稿件绝不写入正式章节。</p>
      ) : (
        <div className="grid grid-cols-1 gap-3">
          {pack.candidates.map((cand) => {
            const isEditing = editingId === cand.pitchId;
            const isApproved = Boolean(
              approval && !approval.revoked && !isApprovedStale && approval.pitchId === cand.pitchId && (!approval.batchId || !pack.batchId || approval.batchId === pack.batchId),
            );
            const hasBlocker = cand.checkFindings.some((f) => f.startsWith("[阻断]"));
            return (
              <div key={`${pack.batchId ?? "b"}-${cand.pitchId}`} className={`rounded-lg border p-3.5 space-y-2 ${isApproved ? "border-[var(--studio-success)] bg-[var(--studio-elevated)]" : "border-[var(--studio-border)]"}`}>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="ui-badge ui-badge--accent">{blindMode ? (pack.blindLabels[cand.pitchId] ?? cand.pitchId) : cand.angle}</span>
                    <strong className="text-sm">《{cand.workingTitle}》</strong>
                    <span className="text-[11px] text-[var(--studio-text-muted)]">{cand.estimatedSec ? "预计 " + cand.estimatedSec + "s" : "待分镜估时"} · rev {cand.candidateRev ?? 1}</span>
                    {!blindMode && cand.sourceNote && <span className="text-[11px] text-[var(--studio-text-muted)]">来源：{cand.sourceNote}</span>}
                    {!blindMode && cand.recommended && <span className="ui-badge">模型建议（非批准）</span>}
                    {isApproved && <span className="ui-badge ui-badge--success">已批准</span>}
                  </div>
                  <div className="flex items-center gap-1.5">
                    {!isEditing && (
                      <button type="button" disabled={busy} onClick={() => startEditing(pack, cand)} className="ui-btn text-[11px] py-1">
                        修订候选
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busy || isEditingAny || hasBlocker || latestBriefRev !== pack.briefRev}
                      title={isEditingAny ? "请先保存候选修订或取消编辑后再批准" : undefined}
                      onClick={() => void onApprove(pack.briefRev, cand.pitchId, note, guardFor(pack, cand))}
                      className="ui-btn ui-btn--primary text-[11px] py-1"
                    >
                      <CheckCircle2 className="w-3 h-3" />
                      <span>批准此版</span>
                    </button>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 text-[11px] text-[var(--studio-text-secondary)]">
                  <div><strong>保留：</strong>{cand.preservedFacts.join("、") || "—"}</div>
                  <div><strong>改动：</strong>{cand.creativeChanges.join("、") || "—"}</div>
                  <div><strong>参考图：</strong>{cand.requiredRefs.join("、") || "—"}</div>
                </div>

                {cand.checkFindings.length > 0 && (
                  <div className="p-2 rounded border border-[var(--studio-warn)] text-[11px] text-[var(--studio-warn)] flex items-start gap-1.5">
                    <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                    <span>{cand.checkFindings.join(" ｜ ")}</span>
                  </div>
                )}

                {isEditing ? (
                  <div className="space-y-2">
                    <textarea rows={4} value={editStory} onChange={(e) => setEditStory(e.target.value)} className="ui-textarea text-xs w-full" placeholder="短故事正文" />
                    <textarea rows={2} value={editCopy} onChange={(e) => setEditCopy(e.target.value)} className="ui-textarea text-xs w-full" placeholder="配套宣发文案" />
                    {editError && (
                      <div className="p-2 rounded border border-rose-500/50 text-rose-600 dark:text-rose-300 text-[11px]">
                        保存失败或发生版本冲突（已保留你的编辑内容，未关闭编辑框）：{editError}
                      </div>
                    )}
                    <div className="flex justify-end gap-2">
                      <button type="button" onClick={cancelEditing} className="ui-btn text-xs">取消</button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={async () => {
                          setEditError(null);
                          const res = await onUpdatePitch(pack.briefRev, cand.pitchId, editStory, editCopy, {
                            expectedBatchId: editBaseBatchId,
                            expectedCandidateRev: editBaseRev,
                            expectedContentSha256: editBaseSha,
                          });
                          if (res.ok) {
                            clearCurrentDraft();
                            setEditingId(null);
                          } else {
                            setEditError(res.error ?? "保存失败，请先刷新核对差异");
                          }
                        }}
                        className="ui-btn ui-btn--primary text-xs"
                      >
                        保存候选修订
                      </button>
                    </div>
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {cand.storyDraft && <p className="m-0 whitespace-pre-wrap leading-relaxed">{cand.storyDraft}</p>}
                    {cand.promoCopy && <div className="p-2 rounded bg-[var(--studio-surface)] text-[11.5px]"><strong>宣发文案：</strong>{cand.promoCopy}</div>}
                  </div>
                )}
              </div>
            );
          })}
          <input value={note} onChange={(e) => setNote(e.target.value)} className="ui-input text-xs" placeholder="可选拍板备注（写入独立审批记录，不覆写 Brief）" />
        </div>
      )}
    </div>
  );
};
