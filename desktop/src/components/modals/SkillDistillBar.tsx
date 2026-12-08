/**
 * SkillDistillBar.tsx —— 导入外部 Skill（单文件/完整目录）与交由 LLM 从当前小说提炼 Skill 的操作面板。
 */

import React, { useRef, useState } from "react";
import { FolderInput, Loader2, Sparkles, Upload } from "lucide-react";

import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import { useStudioStore } from "../../store/useStudioStore";

import type { SkillDetail, SkillFocusMode } from "../../types";

interface Props {
  mode: "import" | "distill";
  slug: string | null;
  seriesTitle: string;
  chapterNums: number[];
  onCompleted: (detail: SkillDetail) => void;
  onClose: () => void;
}

const FOCUS_OPTIONS: Array<{ id: SkillFocusMode; zh: string; en: string }> = [
  { id: "comprehensive", zh: "全维度文风+节奏", en: "Comprehensive" },
  { id: "style_dialogue", zh: "文风与活人对白", en: "Style & Dialogue" },
  { id: "pacing_hooks", zh: "开篇与章末钩子", en: "Pacing & Hooks" },
  { id: "cinematic", zh: "镜头调度与画面感", en: "Cinematic Visuals" },
];

export const SkillDistillBar: React.FC<Props> = ({
  mode,
  slug,
  seriesTitle,
  chapterNums,
  onCompleted,
  onClose,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();
  const fileRef = useRef<HTMLInputElement>(null);

  const [pathInput, setPathInput] = useState("");
  const [busy, setBusy] = useState(false);

  const [skillName, setSkillName] = useState("");
  const [focusMode, setFocusMode] = useState<SkillFocusMode>("comprehensive");
  const [rangeMode, setRangeMode] = useState<"first3" | "all">("first3");
  const [customNote, setCustomNote] = useState("");
  const [autoEnable, setAutoEnable] = useState(true);

  const handleFileUpload = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    ev.target.value = "";
    if (!file) return;
    setBusy(true);
    try {
      const content = await file.text();
      const detail = await skillsService.importSkillMarkdown(file.name, content, slug);
      pushToast("success", t(`已导入 Skill「${detail.summary.name}」`, `Imported "${detail.summary.name}"`));
      onCompleted(detail);
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImportPath = async () => {
    if (!pathInput.trim()) return;
    setBusy(true);
    try {
      const detail = await skillsService.importSkillPath(pathInput.trim(), slug);
      pushToast("success", t(`已导入目录 Skill「${detail.summary.name}」`, `Imported "${detail.summary.name}"`));
      setPathInput("");
      onCompleted(detail);
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDistill = async () => {
    if (!slug || chapterNums.length === 0) {
      pushToast("info", t("请先打开一部至少有 1 章正文的作品再提炼 Skill", "Open a novel with chapters first"));
      return;
    }
    setBusy(true);
    try {
      const picked = rangeMode === "first3" ? chapterNums.slice(0, 3) : chapterNums;
      const detail = await skillsService.distillSkillFromNovel({
        slug,
        chapterNums: picked,
        skillName: skillName.trim(),
        scopes: [],
        focusMode,
        customNote: customNote.trim(),
        autoEnable,
      });
      pushToast("success", t(`已从《${seriesTitle}》提炼出 Skill「${detail.summary.name}」`, `Distilled "${detail.summary.name}"`));
      onCompleted(detail);
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (mode === "import") {
    return (
      <div className="p-3 rounded-lg border border-[var(--studio-border)] bg-[var(--studio-bg)] space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold">
            {t("📥 导入外部 Skill（支持单份 .md 或含 references/ 的完整 Skill 目录）", "📥 Import External Skill (.md or Skill folder)")}
          </span>
          <button type="button" className="ui-btn ui-btn--ghost text-[11px] py-0.5 px-2" onClick={onClose}>
            {t("收起", "Hide")}
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input ref={fileRef} type="file" accept=".md,.txt" className="hidden" onChange={handleFileUpload} />
          <button
            type="button"
            disabled={busy}
            className="ui-btn ui-btn--primary text-xs py-1.5 px-3"
            onClick={() => fileRef.current?.click()}
          >
            {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Upload className="w-3.5 h-3.5" />}
            {t("选择本地 .md / SKILL.md 文件", "Upload .md / SKILL.md")}
          </button>

          <div className="flex-1 min-w-[240px] flex items-center gap-1.5">
            <input
              type="text"
              className="ui-input text-xs py-1 flex-1"
              value={pathInput}
              onChange={(e) => setPathInput(e.target.value)}
              placeholder={t("或粘贴本地 Skill 文件夹路径（如 skills/script-writing-studio-v2）", "Or paste local skill folder path...")}
            />
            <button
              type="button"
              disabled={busy || !pathInput.trim()}
              className="ui-btn text-xs py-1 px-2.5 shrink-0"
              onClick={handleImportPath}
            >
              <FolderInput className="w-3.5 h-3.5" />
              {t("导入路径", "Import Path")}
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="p-3 rounded-lg border border-[var(--studio-border)] bg-[var(--studio-bg)] space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-semibold">
          {t(`✨ 从当前作品《${seriesTitle || "未选作品"}》提炼可跨书复用的创作 Skill`, `✨ Distill Reusable Skill from "${seriesTitle || "None"}"`)}
        </span>
        <button type="button" className="ui-btn ui-btn--ghost text-[11px] py-0.5 px-2" onClick={onClose}>
          {t("收起", "Hide")}
        </button>
      </div>

      {!slug || chapterNums.length === 0 ? (
        <div className="text-xs text-[var(--studio-text-muted)]">
          {t("当前作品尚无章节正文，请先在左侧书架选择一部已有正文的小说。", "Select a project with chapters first.")}
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
          <input
            type="text"
            className="ui-input text-xs py-1.5"
            value={skillName}
            onChange={(e) => setSkillName(e.target.value)}
            placeholder={t("Skill 名称（留空则由 LLM 自动命名）", "Skill name (optional)")}
          />
          <div className="flex items-center gap-1.5">
            <select
              className="ui-input text-xs py-1.5 flex-1"
              value={focusMode}
              onChange={(e) => setFocusMode(e.target.value as SkillFocusMode)}
            >
              {FOCUS_OPTIONS.map((o) => (
                <option key={o.id} value={o.id}>{t(o.zh, o.en)}</option>
              ))}
            </select>
            <select
              className="ui-input text-xs py-1.5 w-32"
              value={rangeMode}
              onChange={(e) => setRangeMode(e.target.value as "first3" | "all")}
            >
              <option value="first3">{t(`前 ${Math.min(3, chapterNums.length)} 章`, `First ${Math.min(3, chapterNums.length)} ch`)}</option>
              <option value="all">{t(`全书 ${chapterNums.length} 章采样`, `All ${chapterNums.length} ch`)}</option>
            </select>
          </div>
          <input
            type="text"
            className="ui-input text-xs py-1.5 md:col-span-2"
            value={customNote}
            onChange={(e) => setCustomNote(e.target.value)}
            placeholder={t("可选侧重要求（如：重点学本书的吐槽节奏、悬疑留白方式，绝不带原书人名）", "Optional focus note...")}
          />
          <div className="md:col-span-2 flex items-center justify-between gap-2 pt-0.5">
            <label className="flex items-center gap-1.5 text-xs cursor-pointer">
              <input type="checkbox" checked={autoEnable} onChange={(e) => setAutoEnable(e.target.checked)} />
              <span>{t("提炼完成后自动对当前作品启用", "Auto-enable for current novel")}</span>
            </label>
            <button
              type="button"
              disabled={busy}
              className="ui-btn ui-btn--primary text-xs py-1.5 px-3"
              onClick={handleDistill}
            >
              {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
              {busy ? t("LLM 正在深度提炼...", "Distilling...") : t("开始提炼 Skill", "Distill Skill")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
