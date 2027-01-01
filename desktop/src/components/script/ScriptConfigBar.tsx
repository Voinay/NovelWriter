/**
 * ScriptConfigBar.tsx —— 剧本与分镜台可折叠「制作模式与转制参数抽屉」。
 *
 * 有剧集时默认收起为单行摘要胶囊，点击「制作模式与规格」才展开详细参数，释放首屏空间给分镜与 BGM。
 */

import React, { useEffect, useState } from "react";

import { BookMarked, ChevronDown, ChevronUp, SlidersHorizontal, Sparkles } from "lucide-react";

import { GoalPicker } from "../inspiration/GoalPicker";
import { goals, validGoal } from "../../types/adaptation";
import { useI18n } from "../../i18n";

import { DurationField } from "./DurationField";
import { DurationSummary } from "./DurationSummary";
import { fromConfig, compileLength, changedLength } from "../../types/cutLength";
import type { DramaEpisode, ScriptCompileConfig } from "../../types";

interface ScriptConfigBarProps {
  cfg: ScriptCompileConfig;
  compiled?: DramaEpisode | null;
  shortWork?: boolean;
  compiledGoal?: ScriptCompileConfig["adaptationGoal"];
  hasEpisodes: boolean;
  disabled: boolean;
  onChange: (next: ScriptCompileConfig) => void;
  onOpenBible: () => void;
  onCompileAll: () => void;
  onCompileEpisode: () => void;
}

export const ScriptConfigBar: React.FC<ScriptConfigBarProps> = ({
  cfg,
  shortWork, compiledGoal, compiled,
  hasEpisodes,
  disabled,
  onChange,
  onOpenBible,
  onCompileAll, onCompileEpisode,
}) => {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(!hasEpisodes);

  useEffect(() => {
    setExpanded(!hasEpisodes);
  }, [hasEpisodes]);

  const retiming = compiled && changedLength(compiled, cfg);
  const existing = validGoal(compiledGoal) ? compiledGoal : "original";
  const selected = validGoal(cfg.adaptationGoal) ? cfg.adaptationGoal : "original";
  const PROJECT_MAX_CLIP_SEC = 15;
  const effectiveBlockSec = Math.min(cfg.blockDurationSec, PROJECT_MAX_CLIP_SEC);
  const hasHistoricalOverCap = cfg.blockDurationSec > PROJECT_MAX_CLIP_SEC;
  const modeSummary =
    (cfg.dialogueMode ?? "audio_video_sync") === "silent_post_dub"
      ? t("纯画面+后期配音", "Visual + Post-Dub")
      : t("原生音画同步", "Audio-Video Sync");
  const modelId = cfg.targetVideoModel ?? "minimax_h3";
  const modelLabel =
    modelId === "happywan"
      ? "Alibaba HappyWan"
      : modelId === "seedance_2_5"
        ? "Seedance 2.5"
        : modelId === "seedance_2_0"
          ? "Seedance 2.0"
          : "MiniMax H3";

  return (
    <div className="border-b border-[var(--studio-border)] bg-[var(--studio-surface)] px-5 py-2 shrink-0 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="ui-btn py-1 px-2.5 text-xs"
          >
            <SlidersHorizontal className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>{t("制作模式与编译参数", "Production Mode & Specs")}</span>
            {expanded ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          </button>

          {!expanded && (
            <div className="flex flex-wrap items-center gap-1.5 text-[var(--studio-text-secondary)]">
              <span className="ui-badge ui-badge--accent">{modelLabel}</span>
              <span className="ui-badge">{modeSummary}</span>
              {existing !== "original" && <span className="ui-badge">{t(goals[existing][0],goals[existing][1])}</span>}
              <span className="ui-badge">{cfg.aspectRatio}</span>
              <span className="ui-badge">
                {cfg.targetEpisodeSec === 0 ? t("按戏量弹性时长", "Adaptive Length") : `${cfg.targetEpisodeSec}s`} · {t("单次", "per task")} ≤ {effectiveBlockSec}s
              </span>
              {hasHistoricalOverCap && (
                <span className="ui-badge text-[var(--studio-warning)]">
                  {t(`历史 ${cfg.blockDurationSec}s→生效 15s`, `Legacy ${cfg.blockDurationSec}s→15s`)}
                </span>
              )}
              {cfg.actionTiming && <span className="ui-badge">{t("动作对时 · 额外文本调用", "Timing review · extra text calls")}</span>}
              {cfg.noSubNoBgmLock && (
                <span className="ui-badge">{t("视频无BGM锁", "No-BGM Lock")}</span>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          <button type="button" onClick={onOpenBible} className="ui-btn py-1 px-2.5 text-xs">
            <BookMarked className="w-3.5 h-3.5" />
            <span>{t("修改作品设定", "Edit Bible")}</span>
          </button>

          <button
            type="button"
            disabled={disabled}
            onClick={retiming ? onCompileEpisode : onCompileAll}
            className="ui-btn ui-btn--primary py-1 px-3 text-xs"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>
              {retiming ? t("按新时长重编本集", "Replan this episode") : hasEpisodes
                ? t("按规格重编全集", "Recompile All")
                : t("✨ 编译剧本与分镜", "✨ Compile Scripts & Shots")}
            </span>
          </button>
        </div>
      </div>

      {compiled && <DurationSummary ep={compiled} cfg={cfg} />}
      {hasEpisodes && existing !== selected && (
        <p role="status" className="mt-2 text-[var(--studio-warning)]">
          {t(`当前集仍是「${goals[existing][0]}」。新目标「${goals[selected][0]}」需重编后生效。`,
             `This episode still uses “${goals[existing][1]}”. Recompile to apply “${goals[selected][1]}”.`)}
        </p>
      )}
      {expanded && (
        <div className="mt-2.5 pt-2.5 border-t border-[var(--studio-border)] flex flex-wrap items-center gap-2.5">
          <div className="w-full"><GoalPicker context={shortWork ? "short_script" : undefined} value={selected} change={adaptationGoal => onChange({...cfg, adaptationGoal})} disabled={disabled} explain /></div>
          <span className="font-semibold text-[var(--studio-text-secondary)]">
            {t("目标视频模型：", "Video Model:")}
          </span>
          <select
            value={modelId}
            onChange={(e) => {
              const nextModel = e.target.value;
              const nextBlk = Math.min(cfg.blockDurationSec, PROJECT_MAX_CLIP_SEC);
              onChange({ ...cfg, targetVideoModel: nextModel, screenplayFirst: false, actionTiming: false, screenplayV2: false, blockDurationSec: nextBlk });
            }}
            className="ui-select w-64 py-1 text-xs"
          >
            <option value="minimax_h3">
              {t("MiniMax H3 (4–15s · ≤9图/≤3音)", "MiniMax H3 (4–15s · ≤9 img/≤3 aud)")}
            </option>
            <option value="seedance_2_0">
              {t("Seedance 2.0 (4–15s · ≤9图/≤3音)", "Seedance 2.0 (4–15s · ≤9 img/≤3 aud)")}
            </option>
            <option value="seedance_2_5">
              {t("Seedance 2.5 (4–30s · ≤30图/≤10音)", "Seedance 2.5 (4–30s · ≤30 img/≤10 aud)")}
            </option>
            <option value="happywan">
              {t("Alibaba HappyWan (2–45s · ≤50图/≤10音)", "Alibaba HappyWan (2–45s · ≤50 img/≤10 aud)")}
            </option>
          </select>

          <select
            value={cfg.dialogueMode ?? "audio_video_sync"}
            onChange={(e) => onChange({ ...cfg, dialogueMode: e.target.value, screenplayFirst: false, actionTiming: false, screenplayV2: false })}
            className="ui-select w-48 py-1 text-xs"
          >
            <option value="audio_video_sync">
              {t("🎬 原生音画同步直出 (推荐)", "🎬 Native Audio-Video Sync")}
            </option>
            <option value="silent_post_dub">
              {t("🎙️ 纯画面 + 后期独立配音", "🎙️ Visual Only + Post-Dub")}
            </option>
          </select>

          <DurationField value={fromConfig(cfg)} disabled={disabled} change={v => onChange({...cfg, ...compileLength(v)})} />

          <select
            value={cfg.blockDurationSec}
            onChange={(e) => onChange({ ...cfg, blockDurationSec: Number(e.target.value) })}
            className="ui-select w-40 py-1 text-xs"
            title={t("项目单次生成上限 15s（镜头按剧情自然分配，不凑整）", "Project max 15s/clip (shots sized naturally by plot)")}
          >
            <option value={8}>{t("单次上限 8s", "Max 8s / Clip")}</option>
            <option value={10}>{t("单次上限 10s", "Max 10s / Clip")}</option>
            <option value={15}>{t("单次上限 15s (项目上限)", "Max 15s (Project Cap)")}</option>
            {hasHistoricalOverCap && (
              <option value={cfg.blockDurationSec} disabled>
                {t(`历史配置 ${cfg.blockDurationSec}s（生效 15s）`, `Legacy ${cfg.blockDurationSec}s (effective 15s)`)}
              </option>
            )}
          </select>

          <select
            value={cfg.aspectRatio}
            onChange={(e) => onChange({ ...cfg, aspectRatio: e.target.value })}
            className="ui-select w-24 py-1 text-xs"
          >
            <option value="9:16">{t("9:16 竖屏", "9:16 Vert")}</option>
            <option value="16:9">{t("16:9 横屏", "16:9 Wide")}</option>
          </select>

          <label className="inline-flex items-center gap-1 cursor-pointer">
            <input
              type="checkbox"
              checked={cfg.noSubNoBgmLock}
              onChange={(e) => onChange({ ...cfg, noSubNoBgmLock: e.target.checked })}
            />
            <span>{t("视频无BGM锁", "No-BGM Lock")}</span>
          </label>

          {modelId === "minimax_h3" && cfg.dialogueMode !== "silent_post_dub" && (
            <label className="inline-flex items-center gap-1 cursor-pointer">
              <input
                type="checkbox"
                checked={cfg.screenplayFirst ?? false}
                onChange={(e) => onChange({ ...cfg, screenplayFirst: e.target.checked, actionTiming: false, screenplayV2: false })}
              />
              <span>{t("剧本先行 · 导演分镜（实验）", "Screenplay-first direction (beta)")}</span>
            </label>
          )}
          {cfg.screenplayFirst && modelId === "minimax_h3" && cfg.dialogueMode !== "silent_post_dub" && (
            <>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input type="checkbox" checked={cfg.actionTiming ?? false}
                  onChange={(e) => onChange({ ...cfg, actionTiming: e.target.checked })} />
                <span>{t("动作对时 · 每集增加文本校对，可能计费", "Timing review · extra text charges per episode may apply")}</span>
              </label>
              <label className="inline-flex items-center gap-1 cursor-pointer">
                <input type="checkbox" checked={cfg.screenplayV2 ?? false}
                  onChange={(e) => onChange({ ...cfg, screenplayV2: e.target.checked })} />
                <span>{t("v2 结构化逐镜拼装（显式启用）", "v2 structured per-shot H3 assembly (opt-in)")}</span>
              </label>
              {cfg.screenplayV2 && (
                <label className="inline-flex items-center gap-1 cursor-pointer">
                  <input type="checkbox" checked={!cfg.disableAutoRepair}
                    onChange={(e) => onChange({ ...cfg, disableAutoRepair: !e.target.checked })} />
                  <span>{t("校验失败时请原模型修订 · 每集最多两次，可能计费", "Ask the same model to fix validation errors · up to two extra calls per episode, charges may apply")}</span>
                </label>
              )}
            </>
          )}
          <label className="inline-flex items-center gap-1 cursor-pointer">
            <input
              type="checkbox"
              checked={cfg.silenceLock}
              onChange={(e) => onChange({ ...cfg, silenceLock: e.target.checked })}
            />
            <span>{t("空镜环境音锁", "Silence Lock")}</span>
          </label>
        </div>
      )}
    </div>
  );
};
