/**
 * BgmModelStudioPanel.tsx —— 统一五大家族（Google Lyria / Suno / MiniMax / ACE-Step / YuE）精简生成与回传面板。
 *
 * 每首曲目仅需两步：1）选模型家族；2）二选一「直接生成 (API/中转/本地)」或「网页复制 + 上传」。
 */

import React, { useEffect, useMemo, useState } from "react";

import { FolderPlus, Globe, Loader2, Play, Settings, Sparkles, Zap } from "lucide-react";

import {
  MUSIC_MODEL_FAMILIES,
  type MusicModelFamily,
  resolveDirectRoutes,
} from "./bgmModelRouting";
import { BgmWebCopyUploadSection } from "./BgmWebCopyUploadSection";
import { useLatestRead } from "../../lib/useLatestRead";
import { HappyShrimpMusicPanel } from "./HappyShrimpMusicPanel";

import {
  buildLyriaEnglishPack,
  generateProjectMusic,
  importProjectMusic,
  previewCompiledMusicPrompt,
  promoteProjectMusicToBgm,
  readProjectMusicAudio,
} from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

import type {
  CompiledMusicPrompt,
  GeneratedMusicTrack,
  LyriaEnglishPack,
  MaskedMusicSettings,
  MusicPromptIntent,
} from "../../types/music";

interface BgmModelStudioPanelProps {
  slug: string;
  trackId: string;
  intent: MusicPromptIntent;
  musicCfg: MaskedMusicSettings | null;
  existingTrack?: GeneratedMusicTrack | null;
  onGenerated: (track: GeneratedMusicTrack) => void;
}

export const BgmModelStudioPanel: React.FC<BgmModelStudioPanelProps> = ({
  slug,
  trackId,
  intent,
  musicCfg,
  existingTrack,
  onGenerated,
}) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);

  const [family, setFamily] = useState<MusicModelFamily>("lyria");
  const [mode, setMode] = useState<"direct" | "web">("direct");
  const [routeKey, setRouteKey] = useState("");
  const [modelVersion, setModelVersion] = useState("lyria-4");
  const [generating, setGenerating] = useState(false);

  const [lyriaPack, setLyriaPack] = useState<LyriaEnglishPack | null>(null);
  const [lyriaLoading, setLyriaLoading] = useState(false);
  const [compiled, setCompiled] = useState<CompiledMusicPrompt | null>(null);
  const [compiling, setCompiling] = useState(false);

  const [uploading, setUploading] = useState(false);
  const [promoting, setPromoting] = useState(false);
  const [audioUrl, setAudioUrl] = useState<string | null>(existingTrack?.audioDataUrl ?? null);

  const familyMeta = useMemo(
    () => MUSIC_MODEL_FAMILIES.find((m) => m.id === family) ?? MUSIC_MODEL_FAMILIES[0],
    [family],
  );
  const routes = useMemo(() => resolveDirectRoutes(family, musicCfg), [family, musicCfg]);
  const activeRoute = routes.find((r) => r.key === routeKey) ?? routes[0] ?? null;

  useEffect(() => {
    setAudioUrl(existingTrack?.audioDataUrl ?? null);
  }, [existingTrack?.fileName, existingTrack?.audioDataUrl]);

  useEffect(() => {
    const first = routes[0];
    setRouteKey(first?.key ?? "");
    setModelVersion(first?.defaultModel || familyMeta.defaultModel);
  }, [family, routes, familyMeta.defaultModel]);

  useEffect(() => {
    if (mode !== "web" || family === "lyria") return;
    let alive = true;
    setCompiling(true);
    void previewCompiledMusicPrompt({
      intent,
      modelId: modelVersion || familyMeta.defaultModel,
      protocolOrEngine: familyMeta.compileProtocol,
    })
      .then(({ data }) => { if (alive) setCompiled(data); })
      .catch(() => {})
      .finally(() => { if (alive) setCompiling(false); });
    return () => { alive = false; };
  }, [mode, family, intent, modelVersion, familyMeta.defaultModel, familyMeta.compileProtocol]);

  const handleTranslateLyria = async () => {
    setLyriaLoading(true);
    try {
      const { data } = await buildLyriaEnglishPack(slug, intent);
      setLyriaPack(data);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setLyriaLoading(false);
    }
  };

  const handleDirectGenerate = async () => {
    if (!activeRoute) {
      pushToast("info", `尚未配置 ${familyMeta.label} 直连引擎，请先配置或切换为「网页复制 + 上传」`);
      return;
    }
    setGenerating(true);
    try {
      const { data } = await generateProjectMusic({
        slug,
        trackId,
        targetKind: activeRoute.kind,
        endpointId: activeRoute.endpointId ?? null,
        modelOverride: modelVersion.trim() || activeRoute.defaultModel || null,
        intent,
      });
      if (data.audioDataUrl) setAudioUrl(data.audioDataUrl);
      onGenerated(data);
      pushToast("success", `「${intent.title}」已生成并保存到 ${data.relPath}`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setGenerating(false);
    }
  };

  const handleUploadAudio = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 50 * 1024 * 1024) {
      pushToast("error", "音频文件超过 50 MB 上限，请先压缩为 MP3/M4A");
      return;
    }
    setUploading(true);
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : "");
        reader.onerror = () => reject(new Error("读取本地音频失败"));
        reader.readAsDataURL(file);
      });
      const { data } = await importProjectMusic({
        slug,
        trackId,
        title: intent.title,
        fileName: file.name,
        audioBase64: dataUrl,
      });
      if (data.audioDataUrl) setAudioUrl(data.audioDataUrl);
      onGenerated(data);
      pushToast("success", `已将「${file.name}」保存到版本列表`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  const beginRead = useLatestRead(JSON.stringify([slug, trackId, existingTrack?.fileName]));
  const handleLoadAudio = async () => {
    const current = beginRead();
    if (!existingTrack) return;
    try {
      const { data } = await readProjectMusicAudio(slug, existingTrack.fileName);
      if (current()) setAudioUrl(data);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const handlePromote = async () => {
    if (!existingTrack) return;
    setPromoting(true);
    try {
      await promoteProjectMusicToBgm(slug, existingTrack.fileName, intent.mood || "custom");
      pushToast("success", `已加入 ⑤ 有声工坊全局 BGM 库（${existingTrack.fileName}）`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setPromoting(false);
    }
  };

  return (
    <div className="space-y-3 text-xs">
      {/* 第 1 步：选模型家族 + 第 2 步：二选一模式开关 */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {MUSIC_MODEL_FAMILIES.map((m) => (
            <button
              key={m.id}
              type="button"
              onClick={() => setFamily(m.id)}
              className={`ui-btn py-1 px-3 text-xs ${m.id === family ? "ui-btn--primary" : ""}`}
            >
              {m.label}
            </button>
          ))}
        </div>

        {family !== "happyshrimp" && (
          <div className="ui-tabs" role="tablist">
            <button type="button" role="tab" aria-selected={mode === "direct"} onClick={() => setMode("direct")} className="ui-tab text-xs py-1 px-2.5">
              <Zap className="w-3 h-3 inline mr-1" />
              <span>直接生成</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === "web"}
              onClick={() => {
                setMode("web");
                if (family === "lyria" && !lyriaPack && !lyriaLoading) void handleTranslateLyria();
              }}
              className="ui-tab text-xs py-1 px-2.5"
            >
              <Globe className="w-3 h-3 inline mr-1" />
              <span>网页复制 + 上传</span>
            </button>
          </div>
        )}
      </div>

      {/* 路径 0：HappyShrimp 官网账号直连（登录 → 报价 → 确认 → 生成 → 轮询 → 下载） */}
      {family === "happyshrimp" ? (
        <HappyShrimpMusicPanel
          slug={slug}
          trackId={trackId}
          intent={intent}
          onGenerated={(track) => {
            if (track.audioDataUrl) setAudioUrl(track.audioDataUrl);
            onGenerated(track);
          }}
        />
      ) : mode === "direct" ? (
        <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3.5 space-y-3">
          <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">{familyMeta.directHint}</p>

          {routes.length > 0 ? (
            <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
              <select
                value={activeRoute?.key ?? ""}
                onChange={(e) => {
                  setRouteKey(e.target.value);
                  const picked = routes.find((r) => r.key === e.target.value);
                  if (picked?.defaultModel) setModelVersion(picked.defaultModel);
                }}
                className="ui-select py-1.5 text-xs sm:col-span-8"
              >
                {routes.map((r) => <option key={r.key} value={r.key}>{r.label}</option>)}
              </select>
              <input
                value={modelVersion}
                onChange={(e) => setModelVersion(e.target.value)}
                placeholder="模型版本（可自定义）"
                title="可手动填写最新模型版本号（如 lyria-4 / lyria-3.5 / chirp-v6 / ace-step-1.5）"
                className="ui-input py-1.5 px-2 text-xs font-mono sm:col-span-4"
              />
            </div>
          ) : (
            <div className="rounded-md border border-dashed border-[var(--studio-border)] p-3 text-[11px] text-[var(--studio-text-secondary)]">
              尚未添加 <strong>{familyMeta.label}</strong> 的在线 API / 中转或本地小模型服务。点击下方「配置引擎」（支持自定义 Base URL、API Key、模型与连通校验），或切到右上角「网页复制 + 上传」。
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2">
            <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn text-xs">
              <Settings className="w-3.5 h-3.5" />
              <span>配置 API / 中转 / 本地模型</span>
            </button>
            <button
              type="button"
              disabled={generating || !activeRoute}
              onClick={() => void handleDirectGenerate()}
              className="ui-btn ui-btn--primary text-xs px-4"
            >
              {generating ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
              <span>{generating ? "正在生成音频..." : `✨ 用 ${familyMeta.label} 一键生成`}</span>
            </button>
          </div>
        </div>
      ) : (
        <BgmWebCopyUploadSection
          familyMeta={familyMeta}
          intent={intent}
          lyriaPack={lyriaPack}
          lyriaLoading={lyriaLoading}
          compiled={compiled}
          compiling={compiling}
          uploading={uploading}
          existingTrack={existingTrack}
          onTranslateLyria={() => void handleTranslateLyria()}
          onUploadFile={(e) => void handleUploadAudio(e)}
        />
      )}

      {/* 底部试听与入库条 */}
      {existingTrack && (
        <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-2.5 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--studio-text-secondary)] truncate">
              试听版本（交付选择见版本列表）：<strong>{existingTrack.fileName}</strong>
            </span>
            <div className="flex items-center gap-1.5 shrink-0">
              {!audioUrl && (
                <button type="button" onClick={() => void handleLoadAudio()} className="ui-btn py-0.5 px-2 text-[11px]">
                  <Play className="w-3 h-3" /> 试听
                </button>
              )}
              <button type="button" disabled={promoting} onClick={() => void handlePromote()} className="ui-btn py-0.5 px-2 text-[11px]">
                <FolderPlus className="w-3 h-3" />
                <span>{promoting ? "入库中..." : "加入 ⑤ BGM库"}</span>
              </button>
            </div>
          </div>
          {audioUrl && <audio controls src={audioUrl} className="w-full h-8" />}
        </div>
      )}
    </div>
  );
};
