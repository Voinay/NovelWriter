/**
 * ImportManuscriptTab.tsx —— 本地多语种原稿导入面板（自动按中/英/日/韩/西/德章标分章）。
 */

import React from "react";

import { FileUp } from "lucide-react";

import { useI18n } from "../../i18n";

interface ImportManuscriptTabProps {
  rawIdea: string;
  storyIdea: string;
  importTitle: string;
  onRawIdeaChange: (val: string) => void;
  onImportTitleSuggest: (title: string) => void;
  onConfirmImport: () => void;
}

export const ImportManuscriptTab: React.FC<ImportManuscriptTabProps> = ({
  rawIdea,
  storyIdea,
  importTitle,
  onRawIdeaChange,
  onImportTitleSuggest,
  onConfirmImport,
}) => {
  const { t } = useI18n();
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-semibold">
          {t(
            "粘贴全文或上传 `.txt/.md`（自动识别 第X章 / Chapter X / 第X話 / 제X화 / Capítulo X / Kapitel X）",
            "Paste or upload `.txt/.md` (Auto-splits Chapter X / 第X章 / 第X話 / 제X화 / Capítulo X / Kapitel X)",
          )}
        </span>
        <label className="ui-btn text-xs cursor-pointer shrink-0">
          <FileUp className="w-3.5 h-3.5" />
          <span>{t("选择本地文件", "Choose File")}</span>
          <input
            type="file"
            accept=".txt,.md"
            className="hidden"
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (!f) return;
              void f.text().then((txt) => {
                onRawIdeaChange(txt);
                if (!importTitle) onImportTitleSuggest(f.name.replace(/\.(txt|md)$/i, ""));
              });
            }}
          />
        </label>
      </div>
      {!rawIdea && storyIdea.trim() && <button type="button" className="ui-btn ui-btn--sm" onClick={() => onRawIdeaChange(storyIdea)}>
        {t("复制故事灵感到原稿", "Copy story idea to manuscript")}
      </button>}
      <textarea
        rows={7}
        value={rawIdea}
        onChange={(e) => onRawIdeaChange(e.target.value)}
        placeholder={t("粘贴带章节标题的多语种小说文本...", "Paste manuscript text with chapter headings...")}
        className="ui-textarea text-xs"
      />
      <div className="flex justify-end">
        <button type="button" onClick={onConfirmImport} className="ui-btn ui-btn--primary">
          <span>{t("导入并创建项目", "Import & Create Series")}</span>
        </button>
      </div>
    </div>
  );
};
