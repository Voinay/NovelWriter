/**
 * SkillListPane.tsx —— Skills 弹窗左侧按来源 + 五大创作分类筛选与分组展示的技能目录栏。
 */

import React, { useMemo } from "react";

import { useI18n } from "../../i18n";
import { SKILL_CATEGORY_OPTIONS } from "../../types";

import type { SkillCategory, SkillSource, SkillSummary } from "../../types";

export type SourceFilter = "all" | SkillSource;
export type CategoryFilter = "all" | SkillCategory;

const SOURCE_LABELS: Record<SkillSource, { zh: string; en: string }> = {
  builtin: { zh: "内置", en: "Built-in" },
  imported: { zh: "导入", en: "Imported" },
  distilled: { zh: "提炼", en: "Distilled" },
};

interface Props {
  skills: SkillSummary[];
  sourceFilter: SourceFilter;
  categoryFilter: CategoryFilter;
  selectedId: string | null;
  creatingNew: boolean;
  onChangeSource: (f: SourceFilter) => void;
  onChangeCategory: (c: CategoryFilter) => void;
  onSelect: (id: string) => void;
  onToggleProject: (id: string) => void;
  onToggleDefault: (id: string) => void;
}

export const SkillListPane: React.FC<Props> = ({
  skills,
  sourceFilter,
  categoryFilter,
  selectedId,
  creatingNew,
  onChangeSource,
  onChangeCategory,
  onSelect,
  onToggleProject,
  onToggleDefault,
}) => {
  const { t } = useI18n();

  const sourceScoped = useMemo(
    () => (sourceFilter === "all" ? skills : skills.filter((s) => s.source === sourceFilter)),
    [skills, sourceFilter],
  );

  const categoryCounts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const sk of sourceScoped) {
      map[sk.category] = (map[sk.category] ?? 0) + 1;
    }
    return map;
  }, [sourceScoped]);

  const grouped = useMemo(() => {
    const visible =
      categoryFilter === "all"
        ? sourceScoped
        : sourceScoped.filter((s) => s.category === categoryFilter);
    const groups: Array<{ id: string; zh: string; en: string; items: SkillSummary[] }> = [];
    for (const cat of SKILL_CATEGORY_OPTIONS) {
      const items = visible.filter((s) => s.category === cat.id);
      if (items.length > 0) {
        groups.push({ id: cat.id, zh: cat.zh, en: cat.en, items });
      }
    }
    const known = new Set<string>(SKILL_CATEGORY_OPTIONS.map((c) => c.id));
    const extra = visible.filter((s) => !known.has(s.category));
    if (extra.length > 0) {
      groups.push({ id: "other", zh: "其他分类", en: "Other", items: extra });
    }
    return groups;
  }, [sourceScoped, categoryFilter]);

  return (
    <div className="w-[370px] shrink-0 border-r border-[var(--studio-border)] bg-[var(--studio-sidebar)] flex flex-col min-h-0">
      <div className="px-3.5 py-2.5 border-b border-[var(--studio-border)] space-y-2 shrink-0 bg-[var(--studio-surface)]">
        <div className="flex items-center gap-1 flex-wrap">
          {(["all", "builtin", "imported", "distilled"] as SourceFilter[]).map((k) => (
            <button
              key={k}
              type="button"
              onClick={() => onChangeSource(k)}
              className={`ui-btn ui-btn--sm text-[11px] ${sourceFilter === k ? "ui-btn--primary" : "ui-btn--ghost"}`}
            >
              {k === "all" ? t(`全部 (${skills.length})`, `All (${skills.length})`) : t(SOURCE_LABELS[k].zh, SOURCE_LABELS[k].en)}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-1.5 flex-wrap">
          <button
            type="button"
            onClick={() => onChangeCategory("all")}
            className={`text-[11px] px-2.5 py-0.5 rounded-full border cursor-pointer transition-colors ${
              categoryFilter === "all"
                ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] font-semibold"
                : "border-[var(--studio-border)] bg-[var(--studio-surface)] text-[var(--studio-text-muted)] hover:border-[var(--studio-accent)]"
            }`}
          >
            {t("全部分类", "All")}
          </button>
          {SKILL_CATEGORY_OPTIONS.map((cat) => {
            const cnt = categoryCounts[cat.id] ?? 0;
            const active = categoryFilter === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                onClick={() => onChangeCategory(cat.id)}
                className={`text-[11px] px-2.5 py-0.5 rounded-full border cursor-pointer transition-colors ${
                  active
                    ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] font-semibold"
                    : "border-[var(--studio-border)] bg-[var(--studio-surface)] text-[var(--studio-text-muted)] hover:border-[var(--studio-accent)]"
                }`}
              >
                {t(cat.zh, cat.en)} {cnt > 0 ? `· ${cnt}` : ""}
              </button>
            );
          })}
        </div>
      </div>

      <div className="flex-1 min-h-0 ui-scroll p-3 space-y-3.5">
        {grouped.map((grp) => (
          <div key={grp.id} className="space-y-1.5">
            <div className="flex items-center justify-between px-1">
              <span className="text-[11px] font-semibold text-[var(--studio-accent)]">
                {t(grp.zh, grp.en)}
              </span>
              <span className="text-[10.5px] text-[var(--studio-text-muted)]">
                {grp.items.length} {t("项", "items")}
              </span>
            </div>
            {grp.items.map((sk) => {
              const selected = !creatingNew && selectedId === sk.id;
              return (
                <div
                  key={sk.id}
                  onClick={() => onSelect(sk.id)}
                  className={`p-2.5 rounded-lg border cursor-pointer transition-colors ${
                    selected
                      ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]"
                      : "border-[var(--studio-border)] bg-[var(--studio-surface)] hover:border-[var(--studio-accent)]"
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="text-xs font-semibold truncate text-[var(--studio-text)]">{sk.name}</div>
                      <div className="text-[11px] text-[var(--studio-text-muted)] line-clamp-2 mt-0.5">{sk.description}</div>
                    </div>
                    <label
                      className="flex items-center gap-1 text-[11px] shrink-0 cursor-pointer text-[var(--studio-text)]"
                      onClick={(e) => e.stopPropagation()}
                      title={t("创作当前作品时自动注入并严格遵守该 Skill", "Apply to current project")}
                    >
                      <input
                        type="checkbox"
                        checked={sk.enabledForProject}
                        onChange={() => onToggleProject(sk.id)}
                      />
                      <span>{t("启用", "On")}</span>
                    </label>
                  </div>
                  <div className="flex flex-wrap items-center gap-1 mt-1.5">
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
                      onClick={(e) => { e.stopPropagation(); onToggleDefault(sk.id); }}
                      className={`ml-auto text-[10px] px-1.5 py-0.5 rounded border cursor-pointer bg-transparent ${
                        sk.enabledByDefault
                          ? "border-[var(--studio-accent)] text-[var(--studio-accent)]"
                          : "border-transparent text-[var(--studio-text-muted)] hover:border-[var(--studio-border)]"
                      }`}
                    >
                      {sk.enabledByDefault ? t("★ 新书默认", "★ Default") : t("设为默认", "Set Default")}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        ))}

        {grouped.length === 0 && (
          <div className="text-center text-xs text-[var(--studio-text-muted)] py-10">
            {t("该分类暂无 Skill，点击上方「导入」或「从小说提炼」快速创建。", "No skills in this filter yet.")}
          </div>
        )}
      </div>
    </div>
  );
};
