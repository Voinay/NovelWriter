/** 导出中心。独立交付与 AI Canvas 原生包共用工作区，自动后期仅限新项目。 */
import React, { useState } from "react";

import {
  ExternalLink,
  FolderOpen,
  FolderOutput,
  PackageCheck,
  RefreshCw,
  Settings,
} from "lucide-react";

import { useI18n } from "../../i18n";
import { launchAiCanvas, revealOrOpenExport } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";
import { CanvasDestination } from "./CanvasDestination";
import { PostDelivery, PostOptions } from "./PostDelivery";
import { useAiCanvasSync } from "./useAiCanvasSync";

import type { AiCanvasExportOptions, GeneralExportOptions } from "../../types";

export const ExportHubPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const settings = useStudioStore((s) => s.settings);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const busyLabel = useStudioStore((s) => s.busyLabel);
  const lastGeneralReceipt = useStudioStore((s) => s.lastGeneralReceipt);
  const lastExportReceipt = useStudioStore((s) => s.lastExportReceipt);
  const triggerGeneralExport = useStudioStore((s) => s.triggerGeneralExport);
  const triggerExportBundle = useStudioStore((s) => s.triggerExportBundle);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();
  const sync = useAiCanvasSync(activeDetail?.overview.slug);

  const [genOpts, setGenOpts] = useState<GeneralExportOptions>({
    includeNovel: true,
    includeScripts: true,
    includeSettingsAndAudio: true,
  });

  const [aiOpts, setAiOpts] = useState<AiCanvasExportOptions>({
    bgmDirectionChoice: "AB",
    videoAspectRatio: "9:16",
    includeLocalVoiceClips: true,
    includeIllustratedAudiobook: true,
  });

  if (!activeDetail) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-[var(--studio-text-muted)]">
        请先在左侧书架选择一部作品。
      </div>
    );
  }

  const stdDir = lastGeneralReceipt?.outputDir ?? activeDetail.standardExportDir ?? null;
  const aicanvasPath =
    lastExportReceipt?.aicanvasPath ?? activeDetail.aicanvasArchivePath ?? null;

  const handleOpenPath = async (path: string, openApp: boolean) => {
    try {
      await revealOrOpenExport(path, openApp);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handleLaunchAiCanvas = async () => {
    try {
      await launchAiCanvas();
      pushToast("success", t("已拉起 AI Canvas", "AI Canvas launched"));
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const post = !!aiOpts.postMode && aiOpts.postMode !== "off";
  const receipt = sync.delivery?.receipt;
  const syncStatus = {
    needsReview: t("请在 AI Canvas 确认改动", "Review changes in AI Canvas"),
    applied: t("已同步到 AI Canvas", "Synced to AI Canvas"),
    noChanges: t("画布已是最新版本", "Canvas is up to date"),
    rejected: t("AI Canvas 未能应用更新", "AI Canvas could not apply the update"),
    cancelled: t("已取消同步", "Sync cancelled"),
  };

  return (
    <div className="ui-scroll h-full p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <div>
          <h1 className="serif-heading text-2xl font-bold m-0">
            {t(
              `《${activeDetail.overview.seriesTitle}》 · 作品交付与跨平台导出中心`,
              `${activeDetail.overview.seriesTitle} · Standalone & AI-Canvas Export Hub`,
            )}
          </h1>
          <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
            {t(
              "可导出通用创作材料，也可创建 AI Canvas 工程或交付归档。",
              "Export decoupled standalone folders for any editor/platform, or build a native AI-Canvas bundle below.",
            )}
          </p>
        </div>

        {/* 上半区：独立通用标准创作交付包 */}
        <section className="ui-card p-5 space-y-4">
          <div className="flex items-center justify-between gap-2">
            <div>
              <span className="ui-badge">{t("通用独立交付", "Standalone Pack")}</span>
              <h2 className="serif-heading text-lg font-bold m-0 mt-1">
                {t(
                  "📦 标准通用创作材料包（不绑定特定下游软件）",
                  "📦 Standard Decoupled Production Pack (Platform-Agnostic)",
                )}
              </h2>
            </div>
          </div>

          <p className="m-0 text-xs text-[var(--studio-text-secondary)] leading-relaxed">
            导出四大松耦合明文文件夹（`01_小说原稿与章节简要`、`02_分集音画同步剧本与分镜`、`03_设定与角色参考声纹库`、`04_后期BGM与剪映卡点时间建议单`），既适合网页版即梦/可灵音画直出，也方便在剪映/Premiere 自由替换自有音乐与声纹。
          </p>

          <div className="flex flex-wrap gap-4 text-xs">
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={genOpts.includeNovel}
                onChange={(e) => setGenOpts({ ...genOpts, includeNovel: e.target.checked })}
              />
              <span>包含小说全本与单章 (.txt / .md)</span>
            </label>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={genOpts.includeScripts}
                onChange={(e) => setGenOpts({ ...genOpts, includeScripts: e.target.checked })}
              />
              <span>包含分集剧本与分镜总表 (.txt / .csv / .json)</span>
            </label>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={genOpts.includeSettingsAndAudio}
                onChange={(e) =>
                  setGenOpts({ ...genOpts, includeSettingsAndAudio: e.target.checked })
                }
              />
              <span>包含人物道具设定、捏音色表、BGM 与参考音频文件</span>
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <button
              type="button"
              disabled={Boolean(busyLabel)}
              onClick={() => void triggerGeneralExport(genOpts)}
              className="ui-btn ui-btn--primary"
            >
              <FolderOutput className="w-4 h-4" />
              <span>导出标准通用材料包</span>
            </button>

            {stdDir && (
              <button
                type="button"
                onClick={() => void handleOpenPath(stdDir, true)}
                className="ui-btn"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>在 Finder 打开通用导出文件夹</span>
              </button>
            )}
          </div>
        </section>

        {/* 下半区：AI-Canvas 深度融合专区 */}
        <section className="ui-card p-5 space-y-4 border-[var(--studio-accent)]">
          <div>
            <span className="ui-badge ui-badge--accent">{t("深度融合专区", "AI-Canvas Bridge")}</span>
            <h2 className="serif-heading text-lg font-bold m-0 mt-1">
              {t("AI Canvas 工程与归档", "AI Canvas projects & archives")}
            </h2>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 text-xs">
            <div>
              <label className="block font-semibold mb-1">预置进画布的配乐方案</label>
              <select
                value={aiOpts.bgmDirectionChoice}
                onChange={(e) =>
                  setAiOpts({
                    ...aiOpts,
                    bgmDirectionChoice: e.target.value as "A" | "B" | "AB",
                  })
                }
                className="ui-select text-xs"
              >
                <option value="AB">方向 A + B 双轨并存（画布内二选一）</option>
                <option value="A">仅挂载方向 A 配乐节点</option>
                <option value="B">仅挂载方向 B 配乐节点</option>
              </select>
            </div>

            <div>
              <label className="block font-semibold mb-1">默认视频生成节点画幅</label>
              <select
                value={aiOpts.videoAspectRatio}
                onChange={(e) =>
                  setAiOpts({
                    ...aiOpts,
                    videoAspectRatio: e.target.value as "9:16" | "16:9",
                  })
                }
                className="ui-select text-xs"
              >
                <option value="9:16">9:16 竖屏短剧</option>
                <option value="16:9">16:9 横屏漫剧/番剧</option>
              </select>
            </div>

            <div>
              <label className="block font-semibold mb-1">视频节点提示词版本</label>
              <select
                value={aiOpts.targetVideoPromptDialect ?? ""}
                onChange={(e) => setAiOpts({ ...aiOpts, targetVideoPromptDialect: e.target.value })}
                className="ui-select text-xs"
                title="若已在分镜台点过「补齐4模型提示词」，可按 AI Canvas 准备使用的视频模型切换对应专属语法；未补齐时自动回退默认主稿"
              >
                <option value="">跟随分镜默认主稿</option>
                <option value="happywan">Alibaba HappyWan（中文四层）</option>
                <option value="minimax_h3">MiniMax H3（英文六段式）</option>
                <option value="seedance_2_0">Seedance 2.0（中文精简流）</option>
                <option value="seedance_2_5">Seedance 2.5（中文时间轴）</option>
              </select>
            </div>

            <div className="flex flex-col justify-end gap-1.5 pb-1">
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={aiOpts.includeLocalVoiceClips}
                  onChange={(e) =>
                    setAiOpts({ ...aiOpts, includeLocalVoiceClips: e.target.checked })
                  }
                />
                <span>封入角色/旁白参考声纹与音色描述 (`voiceClips`)</span>
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={aiOpts.includeIllustratedAudiobook !== false}
                  onChange={(e) =>
                    setAiOpts({ ...aiOpts, includeIllustratedAudiobook: e.target.checked })
                  }
                />
                <span>同步带图有声读物画布、成品音轨与多服装/多场景变体</span>
              </label>
            </div>
          </div>

          <PostOptions options={aiOpts} set={setAiOpts} episodes={activeDetail.dramaPack?.episodes ?? []} />
          <CanvasDestination busy={Boolean(busyLabel) || sync.submitting || sync.pending}
            nativePath={lastExportReceipt?.slug === activeDetail.overview.slug
              ? lastExportReceipt.nativeProjectPath ?? activeDetail.latestCanvasProject : activeDetail.latestCanvasProject}
            onCreate={() => void triggerExportBundle({ ...aiOpts, nativeProject: true })}
            onReveal={(path) => void handleOpenPath(path, false)} />
          {lastExportReceipt?.post && lastExportReceipt.slug === activeDetail.overview.slug &&
            <PostDelivery key={lastExportReceipt.archiveSha256} receipt={lastExportReceipt} />}
          <div className="flex flex-wrap items-center gap-2 pt-1">
            {sync.target && !post && (
              <button type="button" className="ui-btn ui-btn--primary"
                disabled={Boolean(busyLabel) || sync.submitting || sync.pending}
                onClick={() => void sync.start(aiOpts).catch((err) => {
                  pushToast("error", err instanceof Error ? err.message : String(err));
                })}>
                <RefreshCw className="w-4 h-4" aria-hidden="true" />
                <span>{sync.submitting ? t("正在提交…", "Sending…") : t("同步到已关联工程", "Sync to linked project")}</span>
              </button>
            )}
            <button
              type="button"
              disabled={Boolean(busyLabel)}
              onClick={() => void triggerExportBundle(aiOpts)}
              className={sync.target && !post ? "ui-btn" : "ui-btn ui-btn--primary"}
            >
              <PackageCheck className="w-4 h-4" />
              <span>{t("仅打包归档 .aicanvas + .aicassets", "Build archives only")}</span>
            </button>

            <button
              type="button"
              onClick={() => void handleLaunchAiCanvas()}
              className="ui-btn"
              title={settings?.aiCanvasAppPath || "自动检测 /Applications/AI Canvas.app"}
            >
              <ExternalLink className="w-3.5 h-3.5" aria-hidden="true" />
              <span>{t("打开 AI Canvas", "Open AI Canvas")}</span>
            </button>

            <button
              type="button"
              onClick={() => setSettingsModalOpen(true)}
              className="ui-btn ui-btn--ghost text-xs"
              title="在「设置 → 全局代理与主网关」中自定义 AI Canvas 安装路径"
            >
              <Settings className="w-3.5 h-3.5" aria-hidden="true" />
              <span>{settings?.aiCanvasAppPath ? t("已指定应用路径", "Custom App Path") : t("配置应用路径", "App Location")}</span>
            </button>

            {aicanvasPath && (
              <button
                type="button"
                onClick={() => void handleOpenPath(aicanvasPath, false)}
                className="ui-btn"
              >
                <FolderOpen className="w-3.5 h-3.5" aria-hidden="true" />
                <span>{t("定位归档包", "Show archive in file manager")}</span>
              </button>
            )}
          </div>

          {sync.target && !post && (
            <p className="m-0 text-xs text-[var(--studio-text-secondary)]" role="status">
              {t("当前同步目标", "Sync target")} · {sync.target.projectName} · {sync.target.projectId.slice(-8)}
              {sync.delivery && <> · {receipt ? syncStatus[receipt.status] : t("待 AI Canvas 接收", "Waiting for AI Canvas")}</>}
              {receipt?.message && <> · {receipt.message}</>}
            </p>
          )}

          {lastExportReceipt && (
            <div className="p-3 rounded-lg bg-[var(--studio-elevated)] text-xs space-y-1 font-mono">
              <div>
                归档完成：{lastExportReceipt.assetCount} 项定妆资产 · {lastExportReceipt.episodeCount} 集预排线画布 ·{" "}
                {lastExportReceipt.packedVoiceClips} 条内嵌参考音频
              </div>
              <div className="text-[var(--studio-text-muted)] truncate">
                SHA-256: {lastExportReceipt.archiveSha256}
              </div>
            </div>
          )}
        </section>
      </div>
    </div>
  );
};
