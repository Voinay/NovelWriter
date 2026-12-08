/**
 * EpisodeBgmCueCard.tsx —— 首屏右上置顶「后期独立 BGM 卡点建议单 + 本集音色速览」卡片。
 *
 * 与左侧多切视频分镜块首屏并列展示，点开工作台即可直接对照分镜查看/复制 BGM 卡点与本集角色口音锁。
 */

import React, { useState } from "react";

import { ChevronDown, ChevronUp, Copy, Mic, Music, Plus, Trash2 } from "lucide-react";

import type { BgmCuePoint, BgmCueSheet, CharacterVoiceEntry, MusicPack } from "../../types";

interface EpisodeBgmCueCardProps {
  episodeNum: number;
  episodeScript: string;
  cueSheet: BgmCueSheet | null | undefined;
  musicPack?: MusicPack | null;
  voiceChars: CharacterVoiceEntry[];
  onChangeCueSheet: (next: BgmCueSheet) => void;
  onJumpToVoices: () => void;
  onCopySuccess: (msg: string) => void;
}

export const EpisodeBgmCueCard: React.FC<EpisodeBgmCueCardProps> = ({
  episodeNum,
  episodeScript,
  cueSheet,
  musicPack,
  voiceChars,
  onChangeCueSheet,
  onJumpToVoices,
  onCopySuccess,
}) => {
  const [voicesExpanded, setVoicesExpanded] = useState(false);

  const presentVoices = voiceChars.filter((v) => episodeScript.includes(v.name));
  const displayVoices = presentVoices.length > 0 ? presentVoices : voiceChars.slice(0, 5);

  const sheet: BgmCueSheet = cueSheet ?? {
    recommended_mood: "贴合剧情冲突纯器乐（独立音轨，后期可自由替换为任意自有音乐）",
    ducking_db: -16,
    cues: [],
  };
  const cues = sheet.cues ?? [];

  const selectedDirId = musicPack?.selected_direction_id ?? "A";
  const activeDir =
    musicPack?.directions?.find((d) => d.direction_id === selectedDirId) ??
    musicPack?.directions?.[0];
  const libraryBeds = activeDir?.pure_instrumental_beds ?? [];
  const matchedEpMusic = activeDir?.episode_scene_cues?.find((c) => c.episode_num === episodeNum);
  const bgmGenPrompt =
    matchedEpMusic?.suno_api?.payload?.prompt ||
    matchedEpMusic?.minimax_music_api?.payload?.prompt ||
    libraryBeds[0]?.suno_api?.payload?.style ||
    "";

  const updateCue = (idx: number, patch: Partial<BgmCuePoint>) => {
    onChangeCueSheet({
      ...sheet,
      cues: cues.map((c, i) => (i === idx ? { ...c, ...patch } : c)),
    });
  };

  const handleCopyCueSheet = () => {
    const lines = [
      `【EP${String(episodeNum).padStart(3, "0")} 后期独立 BGM 配乐与剪映卡点建议单】`,
      activeDir ? `联动 ④ 配乐方向：方向 ${activeDir.direction_id} · ${activeDir.direction_name}` : "",
      `推荐氛围：${sheet.recommended_mood ?? ""}`,
      `对白闪避：建议 ${sheet.ducking_db ?? -16}dB（剪映开启“智能闪避”）`,
      ...cues.map(
        (c) =>
          `- [${c.time_range}] (${c.block_id})${c.track_title ? ` 曲目：${c.track_title} ｜` : ""} ${c.action} ｜ 对位画面/台词：${c.anchor_quote} ｜ ${c.note}`,
      ),
    ].filter(Boolean);
    void navigator.clipboard.writeText(lines.join("\n"));
    onCopySuccess("已复制本集《后期 BGM 卡点建议单》，可在剪映后期对照贴音乐！");
  };

  return (
    <div className="space-y-3 text-xs">
      {/* 置顶主卡：本集后期独立 BGM 剧情情绪分段单 */}
      <div className="ui-card p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="inline-flex items-center gap-1.5 font-semibold text-sm text-[var(--studio-accent)]">
            <Music className="w-4 h-4 shrink-0" />
            <span>后期剪辑 BGM 情绪分段单 ({cues.length} 段)</span>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {bgmGenPrompt && (
              <button
                type="button"
                onClick={() => {
                  void navigator.clipboard.writeText(bgmGenPrompt);
                  onCopySuccess("已复制本集 Suno/MiniMax 纯音乐生成提示词");
                }}
                className="ui-btn py-1 px-2 text-xs"
              >
                <Copy className="w-3 h-3" />
                <span>复制配乐词</span>
              </button>
            )}
            <button type="button" onClick={handleCopyCueSheet} className="ui-btn py-1 px-2 text-xs">
              <Copy className="w-3 h-3" />
              <span>复制配乐单</span>
            </button>
            <button
              type="button"
              onClick={() =>
                onChangeCueSheet({
                  ...sheet,
                  cues: [
                    ...cues,
                    {
                      time_range: "00:35-00:40",
                      block_id: "S03-S04",
                      anchor_quote: "反转台词/动作锚点",
                      action: "剧情转折 · 硬切静音留白 1.5s",
                      note: "留白突出台词反差后再切入副曲",
                    },
                  ],
                })
              }
              className="ui-btn py-1 px-2 text-xs"
            >
              <Plus className="w-3 h-3" />
              <span>加情绪段</span>
            </button>
          </div>
        </div>

        {activeDir && (
          <div className="rounded-md bg-[var(--studio-elevated)] border border-[var(--studio-border)] px-2.5 py-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span className="text-[var(--studio-text-secondary)] truncate">
              联动 ④ 主推曲库：<strong className="text-[var(--studio-text)]">方向 {activeDir.direction_id} · {activeDir.direction_name}</strong>（{libraryBeds.length} 首）
            </span>
            <button type="button" onClick={onJumpToVoices} className="ui-btn py-0.5 px-2 text-[11px] shrink-0">
              去 ④ 换曲库/改曲风
            </button>
          </div>
        )}

        <p className="m-0 text-[11px] text-[var(--studio-text-muted)] leading-relaxed">
          按剧情起承转合跨切片连续铺曲（1 集通常 2～4 段），可直接选用 ④ 曲库曲目、静音留白或手填自有音乐。
        </p>

        <div className="flex items-center gap-2">
          <input
            type="text"
            value={sheet.recommended_mood ?? ""}
            onChange={(e) => onChangeCueSheet({ ...sheet, recommended_mood: e.target.value })}
            placeholder="本集推荐 BGM 曲风情绪（后期可自由换曲）"
            className="ui-input py-1.5 px-2.5 text-xs flex-1 min-w-0"
          />
          <div className="flex items-center gap-1 shrink-0">
            <span className="text-[var(--studio-text-muted)] whitespace-nowrap">人声闪避:</span>
            <input
              type="number"
              value={sheet.ducking_db ?? -16}
              onChange={(e) => onChangeCueSheet({ ...sheet, ducking_db: Number(e.target.value) })}
              className="ui-input py-1.5 px-2 text-xs font-mono text-center w-16"
            />
            <span className="text-[var(--studio-text-muted)]">dB</span>
          </div>
        </div>

        <div className="space-y-2">
          {cues.map((c, idx) => (
            <div
              key={idx}
              className="bg-[var(--studio-elevated)] border border-[var(--studio-border)] p-2.5 rounded-lg space-y-1.5"
            >
              <div className="grid grid-cols-12 gap-1.5 items-center">
                <input
                  type="text"
                  value={c.block_id}
                  onChange={(e) => updateCue(idx, { block_id: e.target.value })}
                  placeholder="S01-S03"
                  title="覆盖分镜范围（如 S01-S03）"
                  className="ui-input col-span-3 py-1 px-2 text-xs font-mono"
                />
                <input
                  type="text"
                  value={c.time_range}
                  onChange={(e) => updateCue(idx, { time_range: e.target.value })}
                  placeholder="00:00-00:45"
                  title="预计时间区间"
                  className="ui-input col-span-3 py-1 px-2 text-xs font-mono"
                />
                <input
                  type="text"
                  value={c.action}
                  onChange={(e) => updateCue(idx, { action: e.target.value })}
                  placeholder="开篇铺底 / 反转静音 / 高潮尾钩"
                  className="ui-input col-span-5 py-1 px-2 text-xs font-semibold"
                />
                <div className="col-span-1 flex justify-end">
                  <button
                    type="button"
                    onClick={() =>
                      onChangeCueSheet({ ...sheet, cues: cues.filter((_, i) => i !== idx) })
                    }
                    className="ui-btn ui-btn--ghost p-1 text-[var(--studio-danger)]"
                    title="删除本段配乐建议"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <div className="flex items-center gap-1.5">
                <select
                  value={
                    !c.track_title
                      ? ""
                      : c.track_title === "静音留白"
                        ? "静音留白"
                        : libraryBeds.some((b) => b.title === c.track_title)
                          ? c.track_title
                          : "__custom__"
                  }
                  onChange={(e) => {
                    const v = e.target.value;
                    updateCue(idx, { track_title: v === "__custom__" ? c.track_title || "自有外部音乐" : v });
                  }}
                  className="ui-select py-1 px-2 text-[11px] flex-1 min-w-0"
                  title="选择 ④ 曲库曲目、静音留白或外部自有音乐"
                >
                  <option value="">🎵 未指定曲目（点击从 ④ 曲库选用）</option>
                  {libraryBeds.map((b, bi) => (
                    <option key={b.track_id || bi} value={b.title}>
                      🎵 {b.title}{b.usage_scenario ? `（${b.usage_scenario}）` : ""}
                    </option>
                  ))}
                  <option value="静音留白">🔇 硬切静音留白（无配乐）</option>
                  <option value="__custom__">✏️ 自定义 / 外部自有音乐</option>
                </select>
                {c.track_title &&
                  c.track_title !== "静音留白" &&
                  !libraryBeds.some((b) => b.title === c.track_title) && (
                    <input
                      type="text"
                      value={c.track_title}
                      onChange={(e) => updateCue(idx, { track_title: e.target.value })}
                      placeholder="输入自有音乐名"
                      className="ui-input py-1 px-2 text-[11px] w-36 shrink-0"
                    />
                  )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
                <input
                  type="text"
                  value={c.anchor_quote}
                  onChange={(e) => updateCue(idx, { anchor_quote: e.target.value })}
                  placeholder="对位关键台词或剧情转折点"
                  className="ui-input py-1 px-2 text-xs"
                />
                <input
                  type="text"
                  value={c.note}
                  onChange={(e) => updateCue(idx, { note: e.target.value })}
                  placeholder="后期混音 / 剪映卡点提示"
                  className="ui-input py-1 px-2 text-xs"
                />
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* 次级折叠卡：本集出场角色音色与方言锁速览 */}
      <div className="ui-card p-3.5 space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={() => setVoicesExpanded((v) => !v)}
            className="inline-flex items-center gap-1.5 font-semibold text-xs text-[var(--studio-text)] bg-transparent border-0 p-0 cursor-pointer"
          >
            <Mic className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
            <span>本集角色音色与方言口音锁 ({displayVoices.length} 人)</span>
            {voicesExpanded ? <ChevronUp className="w-3.5 h-3.5" /> : <ChevronDown className="w-3.5 h-3.5" />}
          </button>
          <button type="button" onClick={onJumpToVoices} className="ui-btn py-1 px-2.5 text-xs">
            去音色/配乐台精调
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {displayVoices.map((vc) => (
            <span key={vc.character_id} className="ui-badge">
              {vc.name} · {vc.language_or_dialect ?? vc.dialect_tag ?? "中文·普通话"}
            </span>
          ))}
        </div>

        {voicesExpanded && (
          <div className="space-y-1.5 pt-1 border-t border-[var(--studio-border)]">
            {displayVoices.map((vc) => (
              <div key={vc.character_id} className="p-2 rounded bg-[var(--studio-elevated)] space-y-0.5">
                <div className="font-semibold">
                  {vc.name}{" "}
                  <span className="font-normal text-[var(--studio-text-muted)]">
                    ({vc.doubao_tts_2_0.voice_id} / {vc.minimax_speech_2_8.voice_id})
                  </span>
                </div>
                <div className="text-[var(--studio-text-secondary)] line-clamp-2">
                  {vc.voice_design_prompt}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
