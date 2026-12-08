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

import type { SkillDetail, SkillScope, SkillSource, SkillSummary } from "../../types";

type SourceFilter = "all" | SkillSource;

const SOURCE_LABELS: Record<SkillSource, { zh: string; en: string }> = {
  builtin: { zh: "内置通用", en: "Built-in" },
  imported: { zh: "个人导入", en: "Imported" },
  distilled: { zh: "小说提炼", en: "Distilled" },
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
  const [filter, setFilter] = useState<SourceFilter>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<SkillDetail | null>(null);
  const [creatingNew, setCreatingNew] = useState(false);
  const [actionBar, setActionBar] = useState<"none" | "import" | "distill">("none");
  const [saving, setSaving] = useState(false);

  const [draftName, setDraftName] = useState("");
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
      setDraftDesc(d.summary.description);
      setDraftScopes(d.summary.scopes);
      setDraftBody(d.body);
    }).catch((e) => {
      if (!cancelled) pushToast("error", e instanceof Error ? e.message : String(e));
    });
    return () => { cancelled = true; };
  }, [open, selectedId, slug, creatingNew, pushToast]);

  const filtered = useMemo(
    () => (filter === "all" ? skills : skills.filter((s) => s.source === filter)),
    [skills, filter],
  );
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
    <div className="ui-modal-backdrop" onClick={() => setOpen(false)}>
      <div
        className="ui-modal w-[980px] max-w-[94vw] max-h-[88vh] flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between gap-2 px-5 py-3.5 border-b border-[var(--studio-border)]">
          <div className="flex items-center gap-2 min-w-0">
            <Wand2 className="w-4 h-4 text-[var(--studio-accent)] shrink-0" />
            <h2 className="serif-heading text-base font-bold truncate">
              {t("创作 Skills 技能库", "Creator Skills Library")}
            </h2>
            <span className="ui-badge ui-badge--accent text-[11px]">
              {slug
                ? t(`当前作品已启用 ${activeCount} 项（有则必遵 · 无则零注入）`, `${activeCount} active for this novel`)
                : t("按需启用 · 未启用时零开销", "Optional · 0 tokens when disabled")}
            </span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              className={`ui-btn text-xs py-1 px-2.5 ${actionBar === "distill" ? "ui-btn--primary" : ""}`}
              onClick={() => setActionBar((v) => (v === "distill" ? "none" : "distill"))}
            >
              <Sparkles className="w-3.5 h-3.5" />
              {t("从小说提炼", "Distill from Novel")}
            </button>
            <button
              type="button"
              className={`ui-btn text-xs py-1 px-2.5 ${actionBar === "import" ? "ui-btn--primary" : ""}`}
              onClick={() => setActionBar((v) => (v === "import" ? "none" : "import"))}
            >
              <Upload className="w-3.5 h-3.5" />
              {t("导入 Skill", "Import")}
            </button>
            <button type="button" className="ui-btn text-xs py-1 px-2.5" onClick={() => handleStartNew(null)}>
              <Plus className="w-3.5 h-3.5" />
              {t("新建", "New")}
            </button>
            <button type="button" className="ui-btn ui-btn--ghost p-1" onClick={() => setOpen(false)}>
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {actionBar !== "none" && (
          <div className="px-5 pt-3">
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

        <div className="flex-1 min-h-0 grid grid-cols-12 overflow-hidden">
          <div className="col-span-5 border-r border-[var(--studio-border)] flex flex-col min-h-0">
            <div className="flex items-center gap-1 px-4 py-2.5 border-b border-[var(--studio-border)]">
              {(["all", "builtin", "imported", "distilled"] as SourceFilter[]).map((k) => (
                <button
                  key={k}
                  type="button"
                  onClick={() => setFilter(k)}
                  className={`ui-btn text-[11px] py-1 px-2 ${filter === k ? "ui-btn--primary" : "ui-btn--ghost"}`}
                >
                  {k === "all" ? t("全部", "All") : t(SOURCE_LABELS[k].zh, SOURCE_LABELS[k].en)}
                </button>
              ))}
            </div>
            <div className="flex-1 overflow-y-auto p-3 space-y-2">
              {filtered.map((sk) => {
                const selected = !creatingNew && selectedId === sk.id;
                return (
                  <div
                    key={sk.id}
                    onClick={() => { setCreatingNew(false); setSelectedId(sk.id); }}
                    className={`p-2.5 rounded-lg border cursor-pointer transition-colors ${
                      selected
                        ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]"
                        : "border-[var(--studio-border)] hover:border-[var(--studio-accent)]"
                    }`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="text-xs font-semibold truncate">{sk.name}</div>
                        <div className="text-[11px] text-[var(--studio-ink-muted)] line-clamp-2 mt-0.5">{sk.description}</div>
                      </div>
                      <label
                        className="flex items-center gap-1 text-[11px] shrink-0 cursor-pointer"
                        onClick={(e) => e.stopPropagation()}
                        title={t("创作当前作品时自动注入并严格遵守该 Skill", "Apply to current project")}
                      >
                        <input
                          type="checkbox"
                          checked={sk.enabledForProject}
                          onChange={() => void handleToggleProject(sk.id)}
                        />
                        <span>{t("启用", "On")}</span>
                      </label>
                    </div>
                    <div className="flex flex-wrap items-center gap-1 mt-2">
                      <span className="ui-badge text-[10px]">
                        {t(SOURCE_LABELS[sk.source].zh, SOURCE_LABELS[sk.source].en)}
                      </span>
                      {sk.scopes.map((sc) => (
                        <span key={sc} className="ui-badge text-[10px]">{sc}</span>
                      ))}
                      {sk.referenceCount > 0 && (
                        <span className="ui-badge text-[10px]">+{sk.referenceCount} refs</span>
                      )}
                      <button
                        type="button"
                        onClick={(e) => { e.stopPropagation(); void handleToggleDefault(sk.id); }}
                        className={`ml-auto text-[10px] px-1.5 py-0.5 rounded border ${
                          sk.enabledByDefault
                            ? "border-[var(--studio-accent)] text-[var(--studio-accent)]"
                            : "border-transparent text-[var(--studio-ink-muted)] hover:border-[var(--studio-border)]"
                        }`}
                      >
                        {sk.enabledByDefault ? t("★ 新书默认", "★ Default") : t("设为默认", "Set Default")}
                      </button>
                    </div>
                  </div>
                );
              })}
              {filtered.length === 0 && (
                <div className="text-center text-xs text-[var(--studio-ink-muted)] py-10">
                  {t("该分类暂无 Skill，点击上方「导入」或「从小说提炼」快速创建。", "No skills in this filter yet.")}
                </div>
              )}
            </div>
          </div>

          <SkillEditorPane
            creatingNew={creatingNew}
            detail={detail}
            saving={saving}
            draftName={draftName}
            draftDesc={draftDesc}
            draftScopes={draftScopes}
            draftBody={draftBody}
            onChangeName={setDraftName}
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
