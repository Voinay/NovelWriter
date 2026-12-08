/**
 * SkillEditorPane.tsx —— Skills 弹窗右侧详情预览与个人 Skill 编辑器子面板。
 */

import React from "react";
import { BookOpen, Copy, FileText, Save, Trash2 } from "lucide-react";

import { useI18n } from "../../i18n";
import { SKILL_CATEGORY_OPTIONS, SKILL_SCOPE_OPTIONS } from "../../types";

import type { SkillCategory, SkillDetail, SkillScope } from "../../types";

interface Props {
  creatingNew: boolean;
  detail: SkillDetail | null;
  saving: boolean;
  draftName: string;
  draftCategory: SkillCategory;
  draftDesc: string;
  draftScopes: string[];
  draftBody: string;
  onChangeName: (v: string) => void;
  onChangeCategory: (v: SkillCategory) => void;
  onChangeDesc: (v: string) => void;
  onToggleScope: (sc: SkillScope) => void;
  onChangeBody: (v: string) => void;
  onDuplicate: (detail: SkillDetail) => void;
  onSave: () => void;
  onDelete: () => void;
}

export const SkillEditorPane: React.FC<Props> = ({
  creatingNew,
  detail,
  saving,
  draftName,
  draftCategory,
  draftDesc,
  draftScopes,
  draftBody,
  onChangeName,
  onChangeCategory,
  onChangeDesc,
  onToggleScope,
  onChangeBody,
  onDuplicate,
  onSave,
  onDelete,
}) => {
  const { t } = useI18n();

  if (!creatingNew && !detail) {
    return (
      <div className="flex-1 min-w-0 flex items-center justify-center p-4 text-xs text-[var(--studio-text-muted)] bg-[var(--studio-surface)]">
        {t("在左侧选择一个 Skill 查看或编辑详情", "Select a skill from the left panel")}
      </div>
    );
  }

  const isReadOnly = !creatingNew && Boolean(detail?.summary.builtin);

  return (
    <div className="flex-1 min-w-0 flex flex-col min-h-0 p-4 overflow-hidden space-y-3 bg-[var(--studio-surface)]">
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1.5 text-xs font-semibold min-w-0">
          <BookOpen className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
          <span className="truncate">
            {creatingNew
              ? t("新建个人 Skill", "New Custom Skill")
              : isReadOnly
                ? t("内置通用模板（只读 · 可复制改写）", "Built-in Template (Read-Only)")
                : t("编辑个人 Skill", "Edit Custom Skill")}
          </span>
          {detail?.summary.sourceProject && (
            <span className="ui-badge text-[10px] shrink-0">
              {t(`提炼自《${detail.summary.sourceProject}》`, `From ${detail.summary.sourceProject}`)}
            </span>
          )}
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          {isReadOnly && detail ? (
            <button type="button" className="ui-btn text-xs py-1 px-2.5" onClick={() => onDuplicate(detail)}>
              <Copy className="w-3.5 h-3.5" />
              {t("复制为个人版", "Duplicate & Edit")}
            </button>
          ) : (
            <>
              {!creatingNew && detail && (
                <button type="button" className="ui-btn ui-btn--ghost text-xs py-1 px-2 text-red-500" onClick={onDelete}>
                  <Trash2 className="w-3.5 h-3.5" />
                  {t("删除", "Delete")}
                </button>
              )}
              <button type="button" disabled={saving} className="ui-btn ui-btn--primary text-xs py-1 px-3" onClick={onSave}>
                <Save className="w-3.5 h-3.5" />
                {saving ? t("保存中...", "Saving...") : t("保存 Skill", "Save")}
              </button>
            </>
          )}
        </div>
      </div>

      <div className="grid grid-cols-1 gap-2 shrink-0">
        <input
          type="text"
          disabled={isReadOnly}
          className="ui-input text-xs py-1.5"
          value={draftName}
          onChange={(e) => onChangeName(e.target.value)}
          placeholder={t("Skill 名称", "Skill name")}
        />
        <input
          type="text"
          disabled={isReadOnly}
          className="ui-input text-xs py-1.5"
          value={draftDesc}
          onChange={(e) => onChangeDesc(e.target.value)}
          placeholder={t("一句话说明适用场景", "Short description")}
        />
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[11px] text-[var(--studio-text-muted)]">{t("归属分类：", "Category:")}</span>
          {SKILL_CATEGORY_OPTIONS.map((cat) => {
            const active = draftCategory === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                disabled={isReadOnly}
                onClick={() => onChangeCategory(cat.id)}
                className={`ui-btn ui-btn--sm text-[11px] ${active ? "ui-btn--primary" : "ui-btn--ghost"}`}
              >
                {t(cat.zh, cat.en)}
              </button>
            );
          })}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[11px] text-[var(--studio-text-muted)]">{t("生效环节：", "Scopes:")}</span>
          {SKILL_SCOPE_OPTIONS.map((sc) => {
            const active = draftScopes.includes(sc.id);
            return (
              <button
                key={sc.id}
                type="button"
                disabled={isReadOnly}
                onClick={() => onToggleScope(sc.id)}
                className={`ui-btn ui-btn--sm text-[11px] ${active ? "ui-btn--primary" : "ui-btn--ghost"}`}
              >
                {t(sc.zh, sc.en)}
              </button>
            );
          })}
        </div>
      </div>

      {detail && detail.references.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 text-[11px] shrink-0">
          <FileText className="w-3.5 h-3.5 text-[var(--studio-text-muted)]" />
          <span className="text-[var(--studio-text-muted)]">{t("附带参考文档（按关键词自动挂载）：", "Attached references:")}</span>
          {detail.references.map((r) => (
            <span key={r} className="ui-badge text-[10px]">{r}</span>
          ))}
        </div>
      )}

      <textarea
        disabled={isReadOnly}
        className="ui-textarea flex-1 min-h-0 ui-scroll text-xs font-mono leading-relaxed p-3 resize-none"
        value={draftBody}
        onChange={(e) => onChangeBody(e.target.value)}
        placeholder={t("输入 Markdown 格式的创作规则正文...", "Markdown skill instructions...")}
      />
    </div>
  );
};
