/**
 * AudiobookStudioPanel.tsx —— 工作区 ⑤「有声读物工坊」（纯 `.mp3` 多角色零人工介入出片）。
 */

import React, { useCallback, useEffect, useMemo, useState } from "react";

import { AlertTriangle, ChevronDown, ChevronRight, KeyRound, RefreshCw } from "lucide-react";

import { useI18n } from "../../i18n";
import {
  cancelAudiobookTask,
  compileAudiobookScript,
  fetchAudioSettings,
  fetchAudiobookCatalog,
  fetchAudiobookWorkspace,
  fetchProjectAudiobooks,
  probeBreezeStatus,
  readAudiobookAudioUri,
  renderAudiobook,
  saveAudiobookWorkspace,
} from "../../services/audiobookService";
import { revealOrOpenExport } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import { AudiobookControlsCard } from "./AudiobookControlsCard";
import { AudiobookPlayerAndHistory } from "./AudiobookPlayerAndHistory";
import { AudiobookScriptEditor } from "./AudiobookScriptEditor";

import type {
  AudioTtsProvider,
  AudiobookCatalogView,
  AudiobookEpisodeSummary,
  AudiobookMode,
  AudiobookRenderReceipt,
  AudiobookWorkspaceBundle,
  BreezeStatusView,
  MaskedAudioSettings,
} from "../../types/audiobook";

export const AudiobookStudioPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const progressEvent = useStudioStore((s) => s.progressEvent);
  const settingsModalOpen = useStudioStore((s) => s.settingsModalOpen);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const [catalog, setCatalog] = useState<AudiobookCatalogView | null>(null);
  const [audioSettings, setAudioSettings] = useState<MaskedAudioSettings | null>(null);
  const [breezeStatus, setBreezeStatus] = useState<BreezeStatusView | null>(null);
  const [episodes, setEpisodes] = useState<AudiobookEpisodeSummary[]>([]);
  const [workspace, setWorkspace] = useState<AudiobookWorkspaceBundle | null>(null);
  const [chapterNum, setChapterNum] = useState<number>(1);
  const [provider, setProvider] = useState<AudioTtsProvider>("fish");
  const [mode, setMode] = useState<AudiobookMode>("full");
  const [bgmSelection, setBgmSelection] = useState<string>("auto");
  const [enableSfx, setEnableSfx] = useState<boolean>(true);
  const [targetSec, setTargetSec] = useState<number>(55);
  const [enableQa, setEnableQa] = useState<boolean>(false);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [lastError, setLastError] = useState<string | null>(null);
  const [savingScript, setSavingScript] = useState(false);
  const [dirtyCount, setDirtyCount] = useState(0);
  const [lastSavedAt, setLastSavedAt] = useState<string>("");
  const [upperCollapsed, setUpperCollapsed] = useState(false);

  const [lastReceipt, setLastReceipt] = useState<AudiobookRenderReceipt | null>(null);
  const [playingSrc, setPlayingSrc] = useState<string | null>(null);
  const [playingLabel, setPlayingLabel] = useState<string>("");

  const slug = activeDetail?.overview.slug ?? "";
  const chapters = useMemo(() => activeDetail?.chapters ?? [], [activeDetail]);

  const handleLoadAudio = useCallback(async (mp3Path: string, label: string) => {
    if (!slug) return;
    try {
      const { data } = await readAudiobookAudioUri(slug, mp3Path);
      setPlayingSrc(data);
      setPlayingLabel(label);
    } catch (err) { pushToast("error", err instanceof Error ? err.message : String(err)); }
  }, [slug, pushToast]);

  const refreshMetadata = useCallback(async () => {
    try {
      const [catRes, setRes, brRes] = await Promise.all([
        fetchAudiobookCatalog(),
        fetchAudioSettings(),
        probeBreezeStatus(),
      ]);
      setCatalog(catRes.data);
      setAudioSettings(setRes.data);
      setBreezeStatus(brRes.data);
      if (brRes.data.ready) setProvider((cur) => (cur === "fish" ? "breeze" : cur));
      else if (!setRes.data.fishAudioKeyConfigured && setRes.data.volcengineKeyConfigured) setProvider("doubao");
    } catch { /* 静默降级 */ }
  }, []);

  const refreshProjectState = useCallback(async () => {
    if (!slug) return;
    try {
      const [listRes, wsRes] = await Promise.all([
        fetchProjectAudiobooks(slug),
        fetchAudiobookWorkspace(slug, chapterNum),
      ]);
      setEpisodes(listRes.data);
      setWorkspace(wsRes.data);
      const currentEp = listRes.data.find((e) => e.chapterNum === chapterNum);
      if (currentEp?.provider && ["breeze", "fish", "doubao", "qwen", "custom"].includes(currentEp.provider)) {
        setProvider(currentEp.provider as AudioTtsProvider);
      }
      if (currentEp?.hasMp3 && currentEp.outputMp3) {
        void handleLoadAudio(
          currentEp.outputMp3,
          `${currentEp.title}（${currentEp.provider ?? "mp3"} · ${currentEp.durationSec ?? ""}s）`,
        );
      } else {
        setPlayingSrc(null);
        setPlayingLabel("");
      }
    } catch {
      setWorkspace(null);
    }
  }, [slug, chapterNum, handleLoadAudio]);

  useEffect(() => { if (!settingsModalOpen) void refreshMetadata(); }, [refreshMetadata, settingsModalOpen]);
  useEffect(() => {
    if (chapters.length > 0 && !chapters.some((c) => c.chapterNum === chapterNum)) {
      setChapterNum(chapters[0].chapterNum);
    }
  }, [chapters, chapterNum]);
  useEffect(() => { void refreshProjectState(); }, [refreshProjectState]);
  useEffect(() => {
    if (!busyAction) { setElapsedSec(0); setCancelling(false); return; }
    const start = Date.now();
    const timer = window.setInterval(() => setElapsedSec(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, [busyAction]);

  useEffect(() => {
    if (!workspace || dirtyCount === 0 || !slug || busyAction) return;
    const timer = window.setTimeout(() => {
      void saveAudiobookWorkspace({ slug, chapterNum, script: workspace.script, cast: workspace.cast, mixConfig: workspace.mixConfig })
        .then(() => {
          setDirtyCount(0);
          setLastSavedAt(new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" }));
        })
        .catch(() => {});
    }, 2200);
    return () => window.clearTimeout(timer);
  }, [dirtyCount, workspace, slug, chapterNum, busyAction]);

  if (!activeDetail) {
    return <div className="h-full flex items-center justify-center text-sm text-[var(--studio-text-muted)]">请先在左侧书架选择一部已写章节的作品。</div>;
  }

  const keyReady =
    provider === "fish" ? Boolean(audioSettings?.fishAudioKeyConfigured)
      : provider === "doubao" ? Boolean(audioSettings?.volcengineKeyConfigured)
        : provider === "breeze" ? Boolean(breezeStatus?.ready)
          : provider === "qwen" ? Boolean(audioSettings?.qwenTtsKeyConfigured)
            : Boolean(audioSettings?.customTtsBaseUrl);

  const handleCancel = async () => {
    setCancelling(true);
    try { await cancelAudiobookTask(); pushToast("info", "已发送停止指令，正在立刻中断当前有声任务..."); }
    catch (err) { pushToast("error", err instanceof Error ? err.message : String(err)); }
  };

  const handleCompileOnly = async () => {
    setLastError(null);
    setBusyAction("compiling");
    try {
      const { data } = await compileAudiobookScript({ slug, chapterNum, provider, mode, targetDurationSec: targetSec });
      setWorkspace(data);
      await refreshProjectState();
      pushToast("success", `第 ${chapterNum} 章有声剧本已编译（${data.script.lines.length} 句）`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setLastError(msg);
      pushToast("error", msg);
    } finally { setBusyAction(null); }
  };

  const handleSaveWorkspace = async () => {
    if (!workspace) return;
    setSavingScript(true);
    try {
      const { data } = await saveAudiobookWorkspace({ slug, chapterNum, script: workspace.script, cast: workspace.cast, mixConfig: workspace.mixConfig });
      setWorkspace(data);
      setDirtyCount(0);
      setLastSavedAt(new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" }));
      pushToast("success", "已保存全部修改（之后任意改动也会每 1.5 秒自动落盘）");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally { setSavingScript(false); }
  };

  const handleRenderMp3 = async () => {
    setLastError(null);
    setBusyAction("rendering");
    try {
      if (workspace) {
        const saved = await saveAudiobookWorkspace({ slug, chapterNum, script: workspace.script, cast: workspace.cast, mixConfig: workspace.mixConfig });
        setWorkspace(saved.data);
      }
      const { data } = await renderAudiobook({
        slug, chapterNum, provider,
        fishModel: audioSettings?.fishAudioModel || "s3-pro-free",
        proxyOverride: "", bgmSelection, enableSfx,
        enableQa: Boolean(audioSettings?.audioQaEnabled && enableQa),
        mode, targetDurationSec: targetSec, recompileScript: false,
      });
      setLastReceipt(data);
      await refreshProjectState();
      await handleLoadAudio(data.outputMp3, `${data.title}（${data.provider} · ${data.durationSec}s）`);
      pushToast("success", `纯 .mp3 有声读物已生成（${data.durationSec} 秒）`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setLastError(msg);
      pushToast("error", msg);
    } finally {
      setBusyAction(null);
    }
  };

  const handleReveal = async (targetPath: string) => {
    try { await revealOrOpenExport(targetPath, false); }
    catch (err) { pushToast("error", err instanceof Error ? err.message : String(err)); }
  };

  return (
    <div className="ui-scroll h-full p-6">
      <div className="max-w-5xl mx-auto space-y-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <span className="ui-badge ui-badge--accent">v0.4 纯 .mp3 多角色工坊</span>
            <h1 className="serif-heading text-2xl font-bold m-0 mt-1">
              {t(
                `《${activeDetail.overview.seriesTitle}》 · 有声读物工坊`,
                `${activeDetail.overview.seriesTitle} · Audiobook Studio`,
              )}
            </h1>
            <p className="m-0 mt-1 text-xs text-[var(--studio-text-secondary)]">
              支持 Fish Audio / 豆包 3.0 / 阿里百炼 Qwen TTS / 自定义兼容 TTS 一键直出纯 `.mp3`，内置去重呼吸防线与本地零成本 BGM。
            </p>
          </div>

          <div className="flex items-center gap-2 text-xs">
            <button type="button" onClick={() => void refreshMetadata()} className="ui-btn text-xs">
              <RefreshCw className="w-3.5 h-3.5" />
              <span>刷新环境</span>
            </button>
            <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn text-xs">
              <KeyRound className="w-3.5 h-3.5" />
              <span>配置语音/代理</span>
            </button>
          </div>
        </div>

        {(!catalog?.ffmpegAvailable || !keyReady) && (
          <div className="rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] p-3 text-xs flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 text-[var(--studio-warn)] shrink-0" />
              <span>
                {!catalog?.ffmpegAvailable
                  ? "未检测到系统 ffmpeg / ffprobe，请先执行 `brew install ffmpeg` 后点击刷新环境。"
                  : provider === "breeze"
                    ? `本地 Breeze-TTS-2 未就绪（${breezeStatus?.summary || "尚未配置"}），请点击右上角「配置语音/代理」完成检测。`
                    : `当前选中引擎 (${provider}) 尚未配置密钥或接口地址，请点击右上角「配置语音/代理」填入。`}
              </span>
            </div>
            {!keyReady && (
              <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn ui-btn--primary text-xs py-1">
                去配置
              </button>
            )}
          </div>
        )}

        <div className="space-y-2">
          <button
            type="button"
            onClick={() => setUpperCollapsed((v) => !v)}
            className="inline-flex items-center gap-1 text-xs font-semibold text-[var(--studio-text-secondary)] hover:text-[var(--studio-text)] cursor-pointer"
          >
            {upperCollapsed ? <ChevronRight className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
            <span>{upperCollapsed ? "展开引擎控制台、BGM 与播放器区" : "折叠上方控制台与播放器（腾出空间改台词）"}</span>
          </button>

          {!upperCollapsed && (
            <>
              <AudiobookControlsCard
                chapters={chapters} chapterNum={chapterNum} provider={provider} mode={mode}
                bgmSelection={bgmSelection} enableSfx={enableSfx} targetSec={targetSec} enableQa={enableQa}
                busyAction={busyAction} cancelling={cancelling} elapsedSec={elapsedSec}
                progressEvent={progressEvent} lastError={lastError}
                catalog={catalog} audioSettings={audioSettings} breezeStatus={breezeStatus} workspace={workspace}
                onChapterChange={setChapterNum} onProviderChange={setProvider} onModeChange={setMode}
                onBgmChange={setBgmSelection}
                onBgmImported={(savedPath, nextCatalog) => { setCatalog(nextCatalog); setBgmSelection(savedPath); }}
                onEnableSfxChange={setEnableSfx} onTargetSecChange={setTargetSec} onEnableQaChange={setEnableQa}
                onRender={() => void handleRenderMp3()} onCompileOnly={() => void handleCompileOnly()}
                onCancel={() => void handleCancel()} onDismissError={() => setLastError(null)}
              />
              <AudiobookPlayerAndHistory
                playingSrc={playingSrc} playingLabel={playingLabel} lastReceipt={lastReceipt} episodes={episodes}
                onPlayEpisode={(p, lbl) => void handleLoadAudio(p, lbl)}
                onSelectChapterToRender={(ch) => { setChapterNum(ch); pushToast("info", `已选中第 ${ch} 章，点击上方「一键出片」即可合成`); }}
                onRevealPath={(p) => void handleReveal(p)}
              />
            </>
          )}
        </div>

        {workspace && activeDetail.syncStatus?.staleAudiobookChapters?.includes(chapterNum) && (
          <div className="rounded-lg border border-[var(--studio-warn)] bg-[var(--studio-elevated)] px-3.5 py-2.5 text-xs flex flex-wrap items-center justify-between gap-2">
            <span>⚠️ 第 {chapterNum} 章正文已改写，当前下方有声剧本为旧版本。确认改稿满意后可点击右侧重新编译同步。</span>
            <button type="button" disabled={Boolean(busyAction)} onClick={() => void handleCompileOnly()} className="ui-btn ui-btn--primary text-[11px] py-1 shrink-0">
              重新编译同步最新正文
            </button>
          </div>
        )}

        {workspace && (
          <AudiobookScriptEditor
            workspace={workspace}
            provider={provider}
            catalog={catalog}
            saving={savingScript}
            hasUnsaved={dirtyCount > 0}
            lastSavedAt={lastSavedAt}
            upperCollapsed={upperCollapsed}
            onToggleUpperCollapsed={() => setUpperCollapsed((v) => !v)}
            onChangeWorkspace={(next) => {
              setWorkspace(next);
              setDirtyCount((c) => c + 1);
            }}
            onCatalogUpdated={setCatalog}
            onChapterRemixed={(mp3, dur) => { void handleLoadAudio(mp3, `${workspace.script.title}（${provider} · ${dur}s）`); void refreshProjectState(); }}
            onSave={() => void handleSaveWorkspace()}
          />
        )}
      </div>
    </div>
  );
};
