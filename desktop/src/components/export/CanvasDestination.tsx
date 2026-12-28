/** 明确区分本地独立工程与归档关联。只定位入口，首次授权由 AI Canvas 处理。 */
import { FolderOpen, PackageCheck } from "lucide-react";
import { useI18n } from "../../i18n";

interface Props {
  busy: boolean;
  nativePath?: string | null;
  onCreate: () => void;
  onReveal: (path: string) => void;
}

export function CanvasDestination({ busy, nativePath, onCreate, onReveal }: Props) {
  const { t } = useI18n();
  return (
    <div className="ui-card p-3 space-y-2 text-xs">
      <div className="flex flex-wrap gap-2 items-center">
        <strong>{t("本机独立工程", "Local standalone project")}</strong>
        <button type="button" className="ui-btn" disabled={busy} onClick={onCreate}>
          <PackageCheck className="w-4 h-4" aria-hidden="true" />
          {nativePath ? t("另建一份独立工程", "Create another copy") : t("创建本地工程", "Create local project")}
        </button>
        {nativePath && <button type="button" className="ui-btn ui-btn--primary" title={nativePath} onClick={() => onReveal(nativePath)}>
          <FolderOpen className="w-4 h-4" aria-hidden="true" />
          {t("定位 project.aicproj", "Show project.aicproj")}
        </button>}
      </div>
      <p className="m-0 leading-relaxed text-[var(--studio-text-secondary)]">
        {t("每次新建独立副本，并更新配套归档。把 project.aicproj 拖入 AI Canvas 或在「打开或导入」中选择它。移动时请保留整个工程目录，含隐藏文件。",
           "Creates a new independent copy and refreshes the archives. Drag project.aicproj into AI Canvas or select it in Open or Import. Move the entire folder including hidden files.")}
      </p>
      {nativePath && <div className="truncate font-mono" title={nativePath}>{nativePath}</div>}
      <p className="m-0 leading-relaxed text-[var(--studio-text-secondary)]">
        {t("持续协作请使用下方归档导入或更新关联。直开工程不会切换已有的同步目标。",
           "For linked updates, import or update with the archive below. Opening a local project leaves the current sync target unchanged.")}
      </p>
    </div>
  );
}
