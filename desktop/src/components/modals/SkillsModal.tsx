/**
 * SkillsModal.tsx —— 创作者 Skills 技能库弹窗（内置通用 / 个人导入 / LLM 小说提炼 / 按作品启用与编辑）。
 */

import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Plus, Sparkles, Upload, Wand2, X } from "lucide-react";

import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import { useStudioStore } from "../../store/useStudioStore";

import { SkillDistillBar } from "./SkillDistillBar";
import { SkillEditorPane } from "./SkillEditorPane";
import { SkillListPane } from "./SkillListPane";

import type { CategoryFilter, SourceFilter } from "./SkillListPane";
import type { SkillCategory, SkillDetail, SkillScope, SkillSummary } from "../../types";

const toCategory = (raw?: string): SkillCategory => {
  if (
    raw === "structure" || raw === "plot" || raw === "craft"
    || raw === "polish" || raw === "cinema" || raw === "commercial"
  ) {
    return raw;
  }
  return "craft";
};

export const SkillsModal: React.FC = () => {
  const open = useStudioStore((s) => s.skillsModalOpen);
  const setOpen = useStudioStore((s) => s.setSkillsModalOpen);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const slug = activeDetail?.overview?.slug ?? null;
  const seriesTitle = activeDetail?.overview?.seriesTitle ?? "";
  const chapterNums = useMemo(
    () => (activeDetail?.chapters ?? []).map((c) => c.chapterNum).sort((a, b) => a - b),
    [activeDetail?.chapters],
  );

  const [skills, setSkills] = useState<SkillSummary[]>([]);
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("all");
  const [categoryFilter, setCategoryFilter] = useState<CategoryFilter>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<SkillDetail | null>(null);
  const [creatingNew, setCreatingNew] = useState(false);
  const [actionBar, setActionBar] = useState<"none" | "import" | "distill">("none");
  const [saving, setSaving] = useState(false);

  const [draftName, setDraftName] = useState("");
  const [draftCategory, setDraftCategory] = useState<SkillCategory>("craft");
  const [draftDesc, setDraftDesc] = useState("");
  const [draftScopes, setDraftScopes] = useState<string[]>(["writing", "rewrite"]);
  const [draftBody, setDraftBody] = useState("");

  const loadList = useCallback(async (keepId?: string | null) => {
    try {
      const list = await skillsService.listSkills(slug);
      setSkills(list);
      const nextId = keepId ?? selectedId ?? list[0]?.id ?? null;
      if (nextId && list.some((s) => s.id === nextId)) {
        setSelectedId(nextId);
      } else if (list[0]) {
        setSelectedId(list[0].id);
      } else {
        setSelectedId(null);
        setDetail(null);
      }
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  }, [slug, selectedId, pushToast]);

  useEffect(() => {
    if (open) void loadList();
  }, [open, slug]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!open || !selectedId || creatingNew) return;
    let cancelled = false;
    void skillsService.readSkillDetail(selectedId, slug).then((d) => {
      if (cancelled) return;
      setDetail(d);
      setDraftName(d.summary.name);
      setDraftCategory(toCategory(d.summary.category));
      setDraftDesc(d.summary.description);
      setDraftScopes(d.summary.scopes);
      setDraftBody(d.body);
    }).catch((e) => {
      if (!cancelled) pushToast("error", e instanceof Error ? e.message : String(e));
    });
    return () => { cancelled = true; };
  }, [open, selectedId, slug, creatingNew, pushToast]);

  const activeCount = useMemo(() => skills.filter((s) => s.enabledForProject).length, [skills]);

  if (!open) return null;

  const handleToggleProject = async (skillId: string) => {
    if (!slug) {
      pushToast("info", t("请先打开一部作品，或使用「设为默认」设置全局默认 Skill", "Open a novel first, or toggle Default."));
      return;
    }
    const current = skills.filter((s) => s.enabledForProject).map((s) => s.id);
    const next = current.includes(skillId) ? current.filter((x) => x !== skillId) : [...current, skillId];
    try {
      setSkills(await skillsService.setProjectEnabledSkills(slug, next));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  };

  const handleToggleDefault = async (skillId: string) => {
    const current = skills.filter((s) => s.enabledByDefault).map((s) => s.id);
    const next = current.includes(skillId) ? current.filter((x) => x !== skillId) : [...current, skillId];
    try {
      setSkills(await skillsService.setDefaultEnabledSkills(next, slug));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  };

  const toggleDraftScope = (sc: SkillScope) => {
    if (sc === "all") {
      setDraftScopes(["all"]);
      return;
    }
    const cleaned = draftScopes.filter((x) => x !== "all");
    const next = cleaned.includes(sc) ? cleaned.filter((x) => x !== sc) : [...cleaned, sc];
    setDraftScopes(next.length ? next : ["all"]);
  };

  const handleStartNew = (copyFrom?: SkillDetail | null) => {
    setCreatingNew(true);
    setDetail(null);
    setDraftName(copyFrom ? `${copyFrom.summary.name}（自定义版）` : "");
    setDraftCategory(copyFrom ? toCategory(copyFrom.summary.category) : "craft");
    setDraftDesc(copyFrom ? copyFrom.summary.description : "");
    setDraftScopes(copyFrom ? copyFrom.summary.scopes : ["writing", "rewrite"]);
    setDraftBody(copyFrom ? copyFrom.body : "# 创作规则\n\n1. ");
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const saved = await skillsService.saveUserSkill(
        {
          id: creatingNew ? null : detail?.summary.id ?? null,
          name: draftName.trim(),
          category: draftCategory,
          description: draftDesc.trim(),
          scopes: draftScopes,
          body: draftBody,
          source: creatingNew ? "imported" : detail?.summary.source ?? "imported",
          sourceProject: creatingNew ? "" : detail?.summary.sourceProject ?? "",
        },
        slug,
      );
      setCreatingNew(false);
      setDetail(saved);
      setSelectedId(saved.summary.id);
      await loadList(saved.summary.id);
      pushToast("success", t(`已保存 Skill「${saved.summary.name}」`, `Saved "${saved.summary.name}"`));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!detail || detail.summary.builtin) return;
    try {
      await skillsService.deleteUserSkill(detail.summary.id);
      pushToast("success", t("已删除该个人 Skill", "Deleted skill"));
      setSelectedId(null);
      setDetail(null);
      await loadList(null);
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t("创作 Skills 技能库", "Creator Skills Library")}
      onClick={() => setOpen(false)}
    >
      <div
        className="ui-card w-full max-w-5xl h-[84vh] max-h-[88vh] flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between gap-2 px-5 py-3 border-b border-[var(--studio-border)] shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <Wand2 className="w-4 h-4 text-[var(--studio-accent)] shrink-0" />
            <h2 className="serif-heading text-base font-bold m-0 truncate">
              {t("创作 Skills 技能库", "Creator Skills Library")}
            </h2>
            <span className="ui-badge ui-badge--accent text-[11px] shrink-0">
              {slug
                ? t(`已启用 ${activeCount} 项 · 未启零开销`, `${activeCount} active · 0-token when off`)
                : t("按需启用 · 未启零开销", "Optional · 0-token when off")}
            </span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              className={`ui-btn ui-btn--sm ${actionBar === "distill" ? "ui-btn--primary" : ""}`}
              onClick={() => setActionBar((v) => (v === "distill" ? "none" : "distill"))}
            >
              <Sparkles className="w-3.5 h-3.5" />
              {t("从小说提炼", "Distill")}
            </button>
            <button
              type="button"
              className={`ui-btn ui-btn--sm ${actionBar === "import" ? "ui-btn--primary" : ""}`}
              onClick={() => setActionBar((v) => (v === "import" ? "none" : "import"))}
            >
              <Upload className="w-3.5 h-3.5" />
              {t("导入", "Import")}
            </button>
            <button type="button" className="ui-btn ui-btn--sm" onClick={() => handleStartNew(null)}>
              <Plus className="w-3.5 h-3.5" />
              {t("新建", "New")}
            </button>
            <button type="button" className="ui-btn ui-btn--ghost p-1" onClick={() => setOpen(false)}>
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {actionBar !== "none" && (
          <div className="px-5 py-3 border-b border-[var(--studio-border)] shrink-0">
            <SkillDistillBar
              mode={actionBar}
              slug={slug}
              seriesTitle={seriesTitle}
              chapterNums={chapterNums}
              onClose={() => setActionBar("none")}
              onCompleted={(saved) => {
                setActionBar("none");
                setCreatingNew(false);
                setDetail(saved);
                setSelectedId(saved.summary.id);
                void loadList(saved.summary.id);
              }}
            />
          </div>
        )}

        <div className="flex-1 min-h-0 flex overflow-hidden">
          <SkillListPane
            skills={skills}
            sourceFilter={sourceFilter}
            categoryFilter={categoryFilter}
            selectedId={selectedId}
            creatingNew={creatingNew}
            onChangeSource={setSourceFilter}
            onChangeCategory={setCategoryFilter}
            onSelect={(id) => { setCreatingNew(false); setSelectedId(id); }}
            onToggleProject={(id) => void handleToggleProject(id)}
            onToggleDefault={(id) => void handleToggleDefault(id)}
          />

          <SkillEditorPane
            creatingNew={creatingNew}
            detail={detail}
            saving={saving}
            draftName={draftName}
            draftCategory={draftCategory}
            draftDesc={draftDesc}
            draftScopes={draftScopes}
            draftBody={draftBody}
            onChangeName={setDraftName}
            onChangeCategory={setDraftCategory}
            onChangeDesc={setDraftDesc}
            onToggleScope={toggleDraftScope}
            onChangeBody={setDraftBody}
            onDuplicate={(d) => handleStartNew(d)}
            onSave={() => void handleSave()}
            onDelete={() => void handleDelete()}
          />
        </div>
      </div>
    </div>
  );
};
