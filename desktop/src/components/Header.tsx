/**
 * Header.tsx —— 独立五工作区顶部导航栏、中/英双语界面一键切换与全局设定抽屉入口。
 */

import React, { useEffect, useState } from "react";

import {
  BookMarked,
  BookOpen,
  Check,
  Clapperboard,
  FolderOutput,
  Globe,
  Headphones,
  KeyRound,
  Layers,
  Moon,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Sparkles,
  Star,
  Sun,
  Terminal,
  Wand2,
  X,
} from "lucide-react";

import { useI18n } from "../i18n";
import {
  getSourceLabel,
  getStageMeta,
  resolveAvailableSources,
  resolveVisibleStages,
  type ProductionSource,
} from "../store/stageRegistry";
import { useStudioStore } from "../store/useStudioStore";

import type { StudioStage } from "../types";

const STAGE_ICONS: Record<StudioStage, typeof Sparkles> = {
  setup: Sparkles,
  novel: BookOpen,
  script: Clapperboard,
  assets: Palette,
  audiobook: Headphones,
  board: Layers,
  export: FolderOutput,
};

const headerLabelClass = "hidden @[1360px]/studio-header:inline";

export const Header: React.FC = () => {
  const activeStage = useStudioStore((s) => s.activeStage);
  const activeSource = useStudioStore((s) => s.activeSource);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const setActiveSource = useStudioStore((s) => s.setActiveSource);
  const campaignFilmContext = useStudioStore((s) => s.campaignFilmContext);
  const filmWorkspace = useStudioStore((s) => s.filmWorkspace);
  const returnToCampaign = useStudioStore((s) => s.returnToCampaign);
  const theme = useStudioStore((s) => s.theme);
  const toggleTheme = useStudioStore((s) => s.toggleTheme);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const progressEvent = useStudioStore((s) => s.progressEvent);
  const bibleUpdatedHint = useStudioStore((s) => s.bibleUpdatedHint);
  const setBibleDrawerOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const setSkillsModalOpen = useStudioStore((s) => s.setSkillsModalOpen);
  const setIpVaultModalOpen = useStudioStore((s) => s.setIpVaultModalOpen);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const logDrawerOpen = useStudioStore((s) => s.logDrawerOpen);
  const setLogDrawerOpen = useStudioStore((s) => s.setLogDrawerOpen);
  const unreadLogErrors = useStudioStore((s) => s.unreadLogErrors);
  const showBookshelf = useStudioStore((s) => s.showBookshelf);
  const toggleBookshelf = useStudioStore((s) => s.toggleBookshelf);
  const renameProject = useStudioStore((s) => s.renameProject);
  const { uiLang, toggleUiLang, t, contentLangBadge } = useI18n();

  const overview = activeDetail?.overview;
  const [renaming, setRenaming] = useState(false);
  const [draftTitle, setDraftTitle] = useState("");
  const [savingTitle, setSavingTitle] = useState(false);

  useEffect(() => {
    setRenaming(false);
    setDraftTitle(overview?.seriesTitle ?? "");
  }, [overview?.slug, overview?.seriesTitle]);

  const handleCommitTitle = async () => {
    if (!overview || savingTitle) return;
    const clean = draftTitle.trim();
    if (!clean || clean === overview.seriesTitle) {
      setRenaming(false);
      return;
    }
    setSavingTitle(true);
    const ok = await renameProject(overview.slug, clean);
    setSavingTitle(false);
    if (ok) setRenaming(false);
  };

  return (
    <header className="@container/studio-header shrink-0">
      <div className="studio-header gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <button
            type="button"
            onClick={toggleBookshelf}
            className="ui-btn ui-btn--ghost shrink-0 p-1.5"
            title={showBookshelf ? t("收起作品书架", "Collapse bookshelf") : t("展开作品书架", "Expand bookshelf")}
            aria-label={showBookshelf ? t("收起作品书架", "Collapse bookshelf") : t("展开作品书架", "Expand bookshelf")}
          >
            {showBookshelf ? (
              <PanelLeftClose className="w-4 h-4" />
            ) : (
              <PanelLeftOpen className="w-4 h-4 text-[var(--studio-accent)]" />
            )}
          </button>
          <span className={`serif-heading whitespace-nowrap text-sm font-bold tracking-tight ${renaming ? "truncate" : "shrink-0"}`}>
            NovelWriter Studio
          </span>
          {overview &&
            (renaming ? (
              <form
                onSubmit={(ev) => {
                  ev.preventDefault();
                  void handleCommitTitle();
                }}
                className="flex min-w-0 items-center gap-1"
              >
                <input
                  type="text"
                  autoFocus
                  maxLength={80}
                  value={draftTitle}
                  disabled={savingTitle}
                  onChange={(e) => setDraftTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") setRenaming(false);
                  }}
                  aria-label={t("修改当前作品书名", "Rename current book title")}
                  className="ui-input min-w-0 py-0.5 px-2 text-xs w-40"
                />
                <button
                  type="submit"
                  disabled={savingTitle}
                  className="ui-btn ui-btn--primary shrink-0 p-1"
                  title={t("保存书名", "Save title")}
                >
                  <Check className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  disabled={savingTitle}
                  onClick={() => setRenaming(false)}
                  className="ui-btn ui-btn--ghost shrink-0 p-1"
                  title={t("取消", "Cancel")}
                >
                  <X className="w-3 h-3" />
                </button>
              </form>
            ) : (
              <button
                type="button"
                onClick={() => {
                  setDraftTitle(overview.seriesTitle);
                  setRenaming(true);
                }}
                className="ui-badge ui-badge--accent min-w-0 max-w-44 border-0 cursor-pointer hover:opacity-90"
                title={t("点击直接修改作品书名", "Click to rename book title")}
              >
                <span className="truncate">
                  {t(`《${overview.seriesTitle}》`, overview.seriesTitle)}
                </span>
                <Pencil className="w-3 h-3 shrink-0 opacity-75" />
              </button>
            ))}
          {overview?.contentLanguage && overview.contentLanguage !== "zh-CN" && (
            <span className="ui-badge shrink-0 whitespace-nowrap">{contentLangBadge(overview.contentLanguage)}</span>
          )}
          {activeDetail?.workspace?.routing?.canSwitchSource && resolveAvailableSources(activeDetail).length > 1 && (
            <select
              aria-label={t("切换当前制作来源", "Switch production source")}
              className="ui-select py-0.5 px-2 text-xs w-auto shrink-0"
              value={activeSource}
              onChange={(e) => void setActiveSource(e.target.value as ProductionSource)}
            >
              {resolveAvailableSources(activeDetail).map((src) => (
                <option key={src} value={src}>
                  {getSourceLabel(src, uiLang === "zh")}
                </option>
              ))}
            </select>
          )}
        </div>

        <div className="ui-tabs shrink-0" role="tablist" aria-label={t("创作工作台", "Studio Workspaces")}>
          {resolveVisibleStages(activeDetail, activeSource).map((id) => {
            const meta = getStageMeta(id, activeSource, activeDetail?.workspace?.projectMode);
            const Icon = STAGE_ICONS[id];
            const tip = `${t(meta.zhFull, meta.enFull)} (${meta.shortcut})`;
            return (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={activeStage === id}
                onClick={() => setActiveStage(id)}
                className="ui-tab ui-tip justify-center whitespace-nowrap"
                aria-label={t(meta.zhFull, meta.enFull)}
                data-tip={tip}
                title={tip}
              >
                <Icon className="w-3.5 h-3.5 shrink-0" />
                <span className={headerLabelClass}>{t(meta.zh, meta.en)}</span>
              </button>
            );
          })}
        </div>

        <div className="flex shrink-0 items-center gap-1.5 whitespace-nowrap">
          <button
            type="button"
            onClick={() => setIpVaultModalOpen(true)}
            className="ui-btn ui-tip px-2.5 py-1.5 text-xs"
            aria-label={t("全局 IP 资产库", "Global IP Vault")}
            data-tip={t("作品 IP、演员履历与客串", "Global IP Vault (1 IP → N Stories)")}
            title={t("管理常驻 IP、家庭/伴生伙伴与主角商品图", "Manage resident IPs, members & hero products")}
          >
            <Star className="w-3.5 h-3.5 text-amber-500 shrink-0" />
            <span>{t("IP 资产库", "IP Vault")}</span>
          </button>

          <button
            type="button"
            onClick={() => setSkillsModalOpen(true)}
            className="ui-btn ui-tip px-2.5 py-1.5 text-xs"
            aria-label={t("创作 Skills 技能库", "Creator Skills Library")}
            data-tip={t("创作 Skills（内置 / 导入 / 从小说提炼）", "Creator Skills (Built-in / Import / Distill)")}
            title={t("管理内置、个人导入或从小说明细提炼的创作 Skills", "Manage built-in, imported, or distilled writing skills")}
          >
            <Wand2 className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
            <span className={headerLabelClass}>{t("Skills 技能", "Skills")}</span>
          </button>

          {activeDetail && (
            <button
              type="button"
              onClick={() => setBibleDrawerOpen(true)}
              className={`ui-btn ui-tip px-2.5 py-1.5 text-xs ${bibleUpdatedHint ? "ui-btn--primary" : ""}`}
              aria-label={t("设定与规则", "Story Bible")}
              data-tip={t("设定与防吃书规则 (⌘B)", "Story Bible & Rules (⌘B)")}
              title={t("随时修改创作语种、人物、道具与防吃书规则 (⌘B)", "Edit language, cast, props & rules anytime (⌘B)")}
            >
              <BookMarked className="w-3.5 h-3.5 shrink-0" />
              <span className={headerLabelClass}>{t("设定规则", "Bible")}</span>
            </button>
          )}

          <button
            type="button"
            onClick={toggleUiLang}
            className="ui-btn ui-tip text-xs px-2 py-1.5"
            aria-label={t("切换软件界面语言", "Switch UI language")}
            data-tip={t("切换界面语言 (中/EN)", "Switch UI Language")}
            title={t("切换软件界面语言（不影响小说创作语种）", "Switch UI language (independent of novel output language)")}
          >
            <Globe className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
            <span className={headerLabelClass}>{uiLang === "zh" ? "EN" : "中文"}</span>
          </button>

          <button
            type="button"
            onClick={toggleTheme}
            className="ui-btn ui-btn--ghost ui-tip p-1.5"
            aria-label={t("切换浅色与深色主题", "Toggle light/dark theme")}
            data-tip={theme === "light" ? t("切换深色模式", "Dark Mode") : t("切换浅色模式", "Light Mode")}
            title={theme === "light" ? t("切换深色模式", "Dark Mode") : t("切换浅色模式", "Light Mode")}
          >
            {theme === "light" ? <Moon className="w-4 h-4" /> : <Sun className="w-4 h-4" />}
          </button>

          <button type="button" onClick={() => setLogDrawerOpen(!logDrawerOpen)} className={`ui-btn ui-tip px-2 py-1.5 text-xs ${logDrawerOpen ? "ui-btn--primary" : ""}`} aria-label={t("实时运行日志", "Runtime Logs")} data-tip={t("打开/收起模型调用与重试实时日志", "Toggle Live Model & Retry Logs")} title={t("打开/收起实时运行日志", "Toggle live runtime log drawer")}>
            <Terminal className="w-3.5 h-3.5 shrink-0" />
            <span className={headerLabelClass}>{t("日志", "Logs")}</span>
            {unreadLogErrors > 0 && <span className="px-1 rounded-full bg-rose-500 text-white text-[10px] leading-tight">{unreadLogErrors > 9 ? "9+" : unreadLogErrors}</span>}
          </button>

          <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn ui-tip ui-tip--end px-2.5 py-1.5 text-xs" aria-label={t("模型密钥", "API Keys")} data-tip={t("模型、语音与代理设置", "Model, Audio & Proxy Settings")} title={t("模型密钥", "API Keys")}>
            <KeyRound className="w-3.5 h-3.5 shrink-0" />
            <span className={headerLabelClass}>{t("模型密钥", "API Keys")}</span>
          </button>
        </div>
      </div>

      {activeDetail?.workspace?.projectMode === "commercial_campaign" && activeSource === "short_film" && (() => {
        const sync = filmWorkspace?.slug === activeDetail.overview.slug ? filmWorkspace.briefSync : null;
        const bound = sync?.linkedBriefRev;
        const latest = activeDetail.workspace.currentBriefRev ?? campaignFilmContext?.briefRev ?? sync?.latestBriefRev;
        const outdated = Boolean(sync?.outdated || (bound != null && latest != null && bound !== latest));
        const bannerText = bound != null
          ? (outdated && latest != null
            ? t(`内部工作稿 · 绑定 Brief v${bound}（活动已更新至 v${latest}，不自动批准商业方案）`, `Internal draft · Bound Brief v${bound} (campaign at v${latest}, separate from approval)`)
            : t(`内部工作稿 · 绑定 Brief v${bound}（不自动批准商业方案）`, `Internal draft · Bound Brief v${bound} (separate from campaign approval)`))
          : t(`内部工作稿 · 尚未建立短片委托（将关联 Brief v${latest ?? "-"}）`, `Internal draft · Not yet linked (will bind Brief v${latest ?? "-"})`);
        return (
          <div className="px-4 py-1.5 border-t border-[var(--studio-border)] bg-[var(--studio-elevated)] flex items-center justify-between gap-3 text-xs">
            <span className="font-medium text-[var(--studio-warn)]">{bannerText}</span>
            <button type="button" onClick={() => void returnToCampaign()} className="ui-btn py-0.5 px-2 text-xs">{t("返回活动", "Back to campaign")}</button>
          </div>
        );
      })()}

      {activeDetail?.workspace?.routing?.legacyFilmNotice && (() => {
        const code = activeDetail.workspace.routing.legacyFilmNotice;
        const msg = code === "corrupt_manifest"
          ? t("短片清单 state/short_film/manifest.json 已损坏，已切入只读保护模式，请核对或修复后再继续。", "Corrupted state/short_film/manifest.json detected; workspace locked to read-only protection.")
          : code === "legacy_film_compat"
            ? t("检测到短片清单但项目元数据缺少 short_film_enabled 标记，已保留兼容入口，建议核对项目信息。", "Short-film manifest found without short_film_enabled metadata; compatibility entry active.")
            : code;
        return <div className="px-4 py-1 border-t border-[var(--studio-border)] bg-[var(--studio-elevated)] text-xs text-[var(--studio-warn)]">{msg}</div>;
      })()}

      {progressEvent && (
        <div className="progress-track" role="progressbar" aria-valuenow={progressEvent.percent}>
          <div
            className="progress-fill"
            style={{ width: `${Math.min(100, Math.max(5, progressEvent.percent))}%` }}
          />
        </div>
      )}
    </header>
  );
};
