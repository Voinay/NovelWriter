/**
 * ForkBranchModal.tsx —— 平行宇宙章节分叉弹窗。
 *
 * 允许创作者在任意已写章节节点一键克隆独立新分支尝试大胆改向，绝不破坏主线原书。
 */

import React, { useEffect, useState } from "react";

import { GitBranch, X } from "lucide-react";

import { forkProjectBranch } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

export const ForkBranchModal: React.FC = () => {
  const open = useStudioStore((s) => s.forkModalOpen);
  const setOpen = useStudioStore((s) => s.setForkModalOpen);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const activeChapterNum = useStudioStore((s) => s.activeChapterNum);
  const refreshProjects = useStudioStore((s) => s.refreshProjects);
  const selectProject = useStudioStore((s) => s.selectProject);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [upToChapter, setUpToChapter] = useState(1);
  const [newSlug, setNewSlug] = useState("");
  const [branchNote, setBranchNote] = useState("");

  useEffect(() => {
    if (open && activeDetail) {
      setUpToChapter(activeChapterNum);
      setNewSlug(`${activeDetail.overview.slug}_branch_ch${activeChapterNum}`);
      setBranchNote("");
    }
  }, [open, activeDetail, activeChapterNum]);

  if (!open || !activeDetail) return null;

  const handleFork = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const { data } = await forkProjectBranch({
        sourceSlug: activeDetail.overview.slug,
        upToChapter,
        newSlug: newSlug.trim(),
        branchNote: branchNote.trim(),
      });
      setOpen(false);
      await refreshProjects();
      await selectProject(data.slug, true);
      pushToast("success", `已创建平行宇宙分支《${data.seriesTitle}》！`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="创建平行宇宙分支">
      <form onSubmit={(e) => void handleFork(e)} className="ui-card w-full max-w-md p-5 space-y-4">
        <div className="flex items-center justify-between border-b border-[var(--studio-border)] pb-3">
          <div className="flex items-center gap-2 font-bold text-sm">
            <GitBranch className="w-4 h-4 text-[var(--studio-accent)]" />
            <span>分叉平行宇宙新支线</span>
          </div>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn ui-btn--ghost p-1">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="space-y-3 text-xs">
          <div>
            <label className="block font-semibold mb-1">保留原书前几章作为共同起点</label>
            <select
              value={upToChapter}
              onChange={(e) => setUpToChapter(Number(e.target.value))}
              className="ui-select text-xs"
            >
              {activeDetail.chapters.map((ch) => (
                <option key={ch.chapterNum} value={ch.chapterNum}>
                  保留第 1～{ch.chapterNum} 章（截至于《{ch.title}》）
                </option>
              ))}
            </select>
          </div>

          <div>
            <label className="block font-semibold mb-1">新分支英文标识 (Slug)</label>
            <input
              value={newSlug}
              onChange={(e) => setNewSlug(e.target.value)}
              className="ui-input font-mono text-xs"
            />
          </div>

          <div>
            <label className="block font-semibold mb-1">支线走向备注（显示在书名副标题）</label>
            <input
              value={branchNote}
              onChange={(e) => setBranchNote(e.target.value)}
              placeholder="如：反派联手线 / 全员喜剧线"
              className="ui-input text-xs"
            />
          </div>
        </div>

        <div className="flex justify-end gap-2 pt-2">
          <button type="button" onClick={() => setOpen(false)} className="ui-btn">
            <span>取消</span>
          </button>
          <button type="submit" className="ui-btn ui-btn--primary">
            <GitBranch className="w-3.5 h-3.5" />
            <span>立即分叉</span>
          </button>
        </div>
      </form>
    </div>
  );
};
