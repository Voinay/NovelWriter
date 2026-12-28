/**
 * SelectionRefineDrawer.tsx —— 单章局部划词精修抽屉（四组语气旋钮 + 逐段勾选字级 Diff 采纳）。
 *
 * 严格遵循“只提案不覆盖”：必须校验精确字节摘要与 UTF-16 坐标，经作者勾选后才逆序原子落盘。
 */

import React, { useState } from "react";
import { Check, Sparkles, X } from "lucide-react";

import { applySelectionHunks, computeExactBytesSha256, proposeSelectionEdit } from "../../services/campaignService";
import { useStudioStore } from "../../store/useStudioStore";

import type { SelectionProposalResult, ToneKnobs } from "../../types";

interface Props {
  slug: string;
  chapterNum: number;
  fullText: string;
  startUtf16: number;
  endUtf16: number;
  selectedText: string;
  noDialogue?: boolean;
  isCommercial?: boolean;
  protectedTerms?: string[];
  onClose: () => void;
  onApplied: (nextText: string) => void;
}

const DEFAULT_KNOBS: ToneKnobs = {
  dialogueTone: "keep",
  paragraphRhythm: "keep",
  emotionExpression: "keep",
  endingHook: "keep",
};

export const SelectionRefineDrawer: React.FC<Props> = ({
  slug,
  chapterNum,
  fullText,
  startUtf16,
  endUtf16,
  selectedText,
  noDialogue = false,
  isCommercial = false,
  protectedTerms = [],
  onClose,
  onApplied,
}) => {
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [mode, setMode] = useState<"polish" | "rewrite" | "expand" | "shorten">("polish");
  const [instruction, setInstruction] = useState("");
  const [knobs, setKnobs] = useState<ToneKnobs>(DEFAULT_KNOBS);
  const [busy, setBusy] = useState(false);
  const [proposal, setProposal] = useState<SelectionProposalResult | null>(null);
  const [checkedIds, setCheckedIds] = useState<string[]>([]);

  const handlePropose = async () => {
    setBusy(true);
    try {
      const sha = await computeExactBytesSha256(fullText);
      const { data } = await proposeSelectionEdit({
        slug,
        chapterNum,
        expectedSha256: sha,
        startUtf16,
        endUtf16,
        selectedText,
        mode,
        instruction: instruction.trim(),
        knobs,
        noDialogue,
        protectedTerms,
      });
      setProposal(data);
      setCheckedIds(data.hunks.map((h) => h.hunkId));
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleApply = async () => {
    if (!proposal) return;
    const accepted = proposal.hunks
      .filter((h) => checkedIds.includes(h.hunkId))
      .map((h) => ({ startUtf16: h.startUtf16, endUtf16: h.endUtf16, before: h.before, after: h.after }));
    if (accepted.length === 0) {
      pushToast("info", "请至少勾选 1 处改动再采纳");
      return;
    }
    setBusy(true);
    try {
      const { data, timestamp } = await applySelectionHunks({
        slug,
        chapterNum,
        expectedSha256: proposal.baseSha256,
        hunks: accepted,
      });
      applyUpdatedDetail(data.detail, timestamp);
      const updatedCh = data.detail.chapters.find((c) => c.chapterNum === chapterNum);
      if (updatedCh) onApplied(updatedCh.text);
      pushToast("success", `已原子采纳 ${data.appliedCount} 处局部改动（已自动备份原稿）`);
      onClose();
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const toggleHunk = (id: string) => {
    setCheckedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  return (
    <div className="rounded-xl border border-[var(--studio-accent)] bg-[var(--studio-elevated)] p-3.5 space-y-3 text-xs">
      <div className="flex items-center justify-between gap-2">
        <div className="font-semibold flex items-center gap-1.5">
          <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
          <span>局部选区精修 · 已选中 {selectedText.length} 字（坐标 {startUtf16}–{endUtf16}）</span>
        </div>
        <button type="button" onClick={onClose} className="ui-btn ui-btn--ghost p-1" aria-label="关闭选区精修">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="flex flex-wrap gap-1.5">
        {(["polish", "rewrite", "expand", "shorten"] as const).map((m) => (
          <button
            key={m}
            type="button"
            disabled={busy}
            onClick={() => setMode(m)}
            className={`px-2.5 py-1 rounded border ${mode === m ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] font-semibold" : "border-[var(--studio-border)]"}`}
          >
            {{ polish: "润色", rewrite: "改写", expand: "扩写", shorten: "压缩" }[m]}
          </button>
        ))}
      </div>

      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
        {!noDialogue && (
          <label className="space-y-1">
            <span className="text-[11px] text-[var(--studio-text-muted)]">对白口语度</span>
            <select value={knobs.dialogueTone} onChange={(e) => setKnobs({ ...knobs, dialogueTone: e.target.value as ToneKnobs["dialogueTone"] })} className="ui-select text-xs w-full">
              <option value="keep">保持原样</option>
              <option value="literary">书面克制</option>
              <option value="colloquial">自然口语</option>
            </select>
          </label>
        )}
        <label className="space-y-1">
          <span className="text-[11px] text-[var(--studio-text-muted)]">段落呼吸</span>
          <select value={knobs.paragraphRhythm} onChange={(e) => setKnobs({ ...knobs, paragraphRhythm: e.target.value as ToneKnobs["paragraphRhythm"] })} className="ui-select text-xs w-full">
            <option value="keep">保持原样</option>
            <option value="tight">紧凑短句</option>
            <option value="relaxed">舒展从容</option>
          </select>
        </label>
        <label className="space-y-1">
          <span className="text-[11px] text-[var(--studio-text-muted)]">情绪外显度</span>
          <select value={knobs.emotionExpression} onChange={(e) => setKnobs({ ...knobs, emotionExpression: e.target.value as ToneKnobs["emotionExpression"] })} className="ui-select text-xs w-full">
            <option value="keep">保持原样</option>
            <option value="restrained">克制留白</option>
            <option value="vivid">外放浓烈</option>
          </select>
        </label>
        <label className="space-y-1">
          <span className="text-[11px] text-[var(--studio-text-muted)]">{isCommercial ? "收尾落点" : "章末悬念"}</span>
          <select value={knobs.endingHook} onChange={(e) => setKnobs({ ...knobs, endingHook: e.target.value as ToneKnobs["endingHook"] })} className="ui-select text-xs w-full">
            <option value="keep">保持原样</option>
            <option value="gentle">平缓收束</option>
            <option value="sharp">强钩子</option>
            {isCommercial && <option value="cta">自然 CTA</option>}
            {isCommercial && <option value="aftertaste">画面余味</option>}
          </select>
        </label>
      </div>

      <div className="flex gap-2">
        <input
          type="text"
          value={instruction}
          disabled={busy}
          onChange={(e) => setInstruction(e.target.value)}
          placeholder="可选局部要求：如「删掉解释性心理，改成可见动作」"
          className="ui-input flex-1 text-xs"
        />
        <button type="button" disabled={busy} onClick={() => void handlePropose()} className="ui-btn ui-btn--primary shrink-0">
          <Sparkles className="w-3.5 h-3.5" />
          <span>{busy ? "生成候选中..." : "生成对照候选"}</span>
        </button>
      </div>

      {proposal && (
        <div className="space-y-2.5 pt-2 border-t border-[var(--studio-border)]">
          {proposal.protectedWarnings.length > 0 && (
            <div className="p-2 rounded border border-[var(--studio-warn)] text-[11px] text-[var(--studio-warn)]">
              {proposal.protectedWarnings.join("；")}
            </div>
          )}
          {proposal.hunks.length === 0 ? (
            <div className="text-[var(--studio-text-muted)]">候选与原选区完全一致，未产生差异。</div>
          ) : (
            <div className="space-y-2 max-h-64 overflow-auto">
              {proposal.hunks.map((h) => (
                <label key={h.hunkId} className="block rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-1.5 cursor-pointer">
                  <div className="flex items-center gap-2 font-semibold text-[11px]">
                    <input type="checkbox" checked={checkedIds.includes(h.hunkId)} onChange={() => toggleHunk(h.hunkId)} />
                    <span>采纳此段改动（{h.hunkId}）</span>
                  </div>
                  <div className="leading-relaxed whitespace-pre-wrap text-[var(--studio-text-muted)]">
                    {h.delPieces.map((p, idx) => (
                      <span key={idx} className={p.kind === "del" ? "line-through bg-rose-500/15 text-rose-600 dark:text-rose-300 px-0.5 rounded" : ""}>{p.text}</span>
                    ))}
                  </div>
                  <div className="leading-relaxed whitespace-pre-wrap">
                    {h.insPieces.map((p, idx) => (
                      <span key={idx} className={p.kind === "ins" ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 px-0.5 rounded" : ""}>{p.text}</span>
                    ))}
                  </div>
                </label>
              ))}
            </div>
          )}
          <div className="flex justify-end gap-2">
            <button type="button" disabled={busy} onClick={() => setProposal(null)} className="ui-btn text-xs">放弃候选</button>
            <button type="button" disabled={busy || checkedIds.length === 0} onClick={() => void handleApply()} className="ui-btn ui-btn--primary text-xs">
              <Check className="w-3.5 h-3.5" />
              <span>采纳已选（{checkedIds.length}/{proposal.hunks.length}）</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
