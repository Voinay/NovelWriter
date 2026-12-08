/**
 * BgmStudioEditor.tsx —— Suno `chirp-v6` + MiniMax `music-01` 双方向配乐与主题曲可编辑台。
 *
 * 支持持久化切换主推方向（A/B），直接修改主奏乐器母题、BPM、闪避分贝与角色主题曲歌词。
 */

import React, { useEffect, useRef, useState } from "react";

import { CheckCircle2, Disc3, Loader2, Mic2, Music, Plus, RefreshCw, Save, Settings, Sparkles } from "lucide-react";

import { BgmBedCard } from "./BgmBedCard";
import { type SelectedMusicTarget } from "./BgmTrackGenerateBar";
import { VocalSongCard } from "./VocalSongCard";

import { fetchMusicSettings, listProjectMusic, regenerateMusicPack } from "../../services/musicService";
import { saveMusicPack } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { GeneratedMusicTrack, MaskedMusicSettings, MusicDirection, MusicPack } from "../../types";

export const BgmStudioEditor: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const settingsModalOpen = useStudioStore((s) => s.settingsModalOpen);
  const setSettingsModalOpen = useStudioStore((s) => s.setSettingsModalOpen);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [pack, setPack] = useState<MusicPack | null>(null);
  const lastPackSyncSigRef = useRef<string>("");
  const [saving, setSaving] = useState(false);
  const [regenPackOpen, setRegenPackOpen] = useState(false);
  const [regenPackNote, setRegenPackNote] = useState("");
  const [regeningPack, setRegeningPack] = useState(false);
  const [musicCfg, setMusicCfg] = useState<MaskedMusicSettings | null>(null);
  const [selectedTargetKey, setSelectedTargetKey] = useState("");
  const [savedTracks, setSavedTracks] = useState<Record<string, GeneratedMusicTrack>>({});

  useEffect(() => {
    const slug = activeDetail?.overview.slug ?? "";
    const sig = activeDetail?.musicPack ? `${slug}::${JSON.stringify(activeDetail.musicPack)}` : `${slug}::null`;
    if (sig === lastPackSyncSigRef.current) return;
    lastPackSyncSigRef.current = sig;
    if (activeDetail?.musicPack) {
      setPack(structuredClone(activeDetail.musicPack));
    } else {
      setPack(null);
    }
  }, [activeDetail?.overview.slug, activeDetail?.musicPack]);

  useEffect(() => {
    const slug = activeDetail?.overview.slug;
    let alive = true;
    const refreshMusicConfig = () => {
      void fetchMusicSettings()
        .then(({ data }) => {
          if (!alive) return;
          setMusicCfg(data);
          setSelectedTargetKey((prev) => {
            const hasPrev =
              (prev === "local" && data.local.enabled) ||
              data.cloudEndpoints.some((c) => `cloud:${c.id}` === prev);
            if (hasPrev) return prev;
            if (data.cloudEndpoints[0]) return `cloud:${data.cloudEndpoints[0].id}`;
            if (data.local.enabled) return "local";
            return "";
          });
        })
        .catch(() => { /* 静默降级 */ });
    };
    refreshMusicConfig();
    const onUpdated = () => refreshMusicConfig();
    window.addEventListener("nw-music-settings-updated", onUpdated);
    if (slug) {
      void listProjectMusic(slug)
        .then(({ data }) => {
          if (!alive) return;
          const map: Record<string, GeneratedMusicTrack> = {};
          for (const t of data) map[t.trackId] = t;
          setSavedTracks(map);
        })
        .catch(() => { /* 静默降级 */ });
    }
    return () => {
      alive = false;
      window.removeEventListener("nw-music-settings-updated", onUpdated);
    };
  }, [activeDetail?.overview.slug, settingsModalOpen]);

  const targetOptions: Array<{ key: string; target: SelectedMusicTarget }> = [];
  if (musicCfg) {
    for (const c of musicCfg.cloudEndpoints) {
      targetOptions.push({
        key: `cloud:${c.id}`,
        target: {
          kind: "cloud",
          endpointId: c.id,
          modelId: c.model,
          protocolOrEngine: c.protocol,
          label: `☁️ ${c.name}${c.model ? ` (${c.model})` : ""}`,
        },
      });
    }
    if (musicCfg.local.enabled) {
      const mLabel = musicCfg.local.model ? ` · ${musicCfg.local.model}` : ` (${musicCfg.local.serverUrl})`;
      targetOptions.push({
        key: "local",
        target: {
          kind: "local",
          modelId: musicCfg.local.model,
          protocolOrEngine: musicCfg.local.engine,
          label: `🖥️ 本地 ${musicCfg.local.engine}${mLabel}`,
        },
      });
    }
  }
  const effectiveKey = targetOptions.some((o) => o.key === selectedTargetKey)
    ? selectedTargetKey
    : (targetOptions[0]?.key ?? "");
  const activeTarget = targetOptions.find((o) => o.key === effectiveKey)?.target ?? null;

  if (!activeDetail) return null;

  if (!pack || pack.directions.length === 0) {
    return (
      <div className="ui-card p-8 text-center text-xs text-[var(--studio-text-muted)]">
        尚未生成配乐方案，点击上方「✨ AI 生成/刷新声画设定」即可自动设计 A/B 双方向免版税配乐与主角主题曲。
      </div>
    );
  }

  const updateDir = (idx: number, patch: Partial<MusicDirection>) => {
    setPack({
      ...pack,
      directions: pack.directions.map((d, i) => (i === idx ? { ...d, ...patch } : d)),
    });
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data, timestamp } = await saveMusicPack(activeDetail.overview.slug, pack);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "双方向配乐参数与主题曲歌词已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRegeneratePack = async () => {
    setRegeningPack(true);
    try {
      const { data, timestamp } = await regenerateMusicPack(activeDetail.overview.slug, regenPackNote.trim());
      applyUpdatedDetail(data, timestamp);
      setRegenPackOpen(false);
      setRegenPackNote("");
      pushToast("success", "已按最新剧本与风格要求重做整套 A/B 配乐方案与曲库！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setRegeningPack(false);
    }
  };

  return (
    <div className="space-y-4 text-xs">
      <div className="ui-card p-3 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-semibold inline-flex items-center gap-1">
              <Music className="w-3.5 h-3.5 text-[var(--studio-accent)]" /> 生成目标引擎：
            </span>
            {targetOptions.length > 0 ? (
              <select
                value={effectiveKey}
                onChange={(e) => setSelectedTargetKey(e.target.value)}
                className="ui-select py-1 text-xs w-80"
              >
                {targetOptions.map((o) => (
                  <option key={o.key} value={o.key}>{o.target.label}</option>
                ))}
              </select>
            ) : (
              <span className="text-[var(--studio-text-muted)]">尚未配置云端或本地音乐引擎</span>
            )}
            <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn ui-btn--sm">
              <Settings className="w-3 h-3" /> 配置引擎
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setRegenPackOpen((v) => !v)}
              className="ui-btn text-xs"
            >
              <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>{regenPackOpen ? "收起重做面板" : "按最新剧本重做整套配乐"}</span>
            </button>
            <button type="button" disabled={saving} onClick={() => void handleSave()} className="ui-btn ui-btn--primary text-xs">
              <Save className="w-3.5 h-3.5" />
              <span>{saving ? "保存中..." : "保存配乐与歌词修改"}</span>
            </button>
          </div>
        </div>

        {regenPackOpen && (
          <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-[var(--studio-border)]">
            <input
              value={regenPackNote}
              onChange={(e) => setRegenPackNote(e.target.value)}
              placeholder="可选整包风格要求（如：不要民俗唢呐，A 方向做冷幽默老爵士+悬疑弦乐，B 方向做暗黑电子）"
              className="ui-input py-1.5 px-2.5 text-xs flex-1 min-w-[260px]"
            />
            <button
              type="button"
              disabled={regeningPack}
              onClick={() => void handleRegeneratePack()}
              className="ui-btn ui-btn--primary text-xs shrink-0"
            >
              {regeningPack ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
              <span>{regeningPack ? "正在结合最新剧本重做..." : "立即重做整套 A/B 配乐"}</span>
            </button>
          </div>
        )}
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {pack.directions.map((dir, dIdx) => {
          const isMain = (pack.selected_direction_id ?? "A") === dir.direction_id;
          const songs = dir.character_vocal_songs ?? [];
          const beds = dir.pure_instrumental_beds ?? [];

          return (
            <div
              key={dir.direction_id}
              className={`ui-card p-4 space-y-4 ${isMain ? "border-[var(--studio-accent)]" : ""}`}
            >
              <div className="flex items-start justify-between gap-2 pb-3 border-b border-[var(--studio-border)]">
                <div className="flex items-center gap-3 flex-1 min-w-0">
                  <div className="w-9 h-9 rounded-lg bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] flex items-center justify-center shrink-0">
                    <Disc3 className="w-5 h-5" />
                  </div>
                  <div className="flex-1 min-w-0 space-y-1">
                    <div className="flex items-center gap-1.5">
                      <span className="ui-badge ui-badge--accent text-[10px] shrink-0">方向 {dir.direction_id}</span>
                      <input
                        value={dir.direction_name}
                        onChange={(e) => updateDir(dIdx, { direction_name: e.target.value })}
                        className="ui-input py-1 text-xs font-bold flex-1 min-w-0"
                      />
                    </div>
                    <div className="text-[var(--studio-text-muted)] text-[11px] truncate">
                      乐器母题：{(dir.musical_dna?.lead_instruments ?? []).join(" + ")} ·{" "}
                      {dir.musical_dna?.default_bpm ?? 108} BPM
                      {dir.musical_dna?.key_and_mode ? ` · ${dir.musical_dna.key_and_mode}` : ""}
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  onClick={() => setPack({ ...pack, selected_direction_id: dir.direction_id })}
                  className={`ui-btn text-xs shrink-0 ${isMain ? "ui-btn--primary" : ""}`}
                >
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  <span>{isMain ? "已选主推" : "设为主推"}</span>
                </button>
              </div>

              <div className="space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <div className="font-semibold flex items-center gap-1.5 text-[var(--studio-text)]">
                    <Disc3 className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
                    <span>纯音乐循环底床 ({beds.length} 首 · 同步供 ③ 分镜选曲)</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      const nextIdx = beds.length + 1;
                      const newBed = {
                        track_id: `bgm-dir${dir.direction_id.toLowerCase()}-bed-${String(nextIdx).padStart(2, "0")}`,
                        title: `新增纯音乐底曲 ${nextIdx}`,
                        usage_scenario: "悬疑/反转/日常铺底",
                        bpm: dir.musical_dna?.default_bpm ?? 104,
                        dialogue_ducking_db: -16,
                        suno_api: { payload: { model: "chirp-v6", customMode: true, instrumental: true, title: `新增纯音乐底曲 ${nextIdx}`, style: dir.musical_dna?.style_anchor_en ?? dir.direction_name, prompt: "[Instrumental]" } },
                        minimax_music_api: { payload: { model: "music-01", is_instrumental: true, prompt: dir.musical_dna?.style_anchor_en ?? dir.direction_name, lyrics: "[Intro]\n##\n[Main Groove]" } },
                      };
                      updateDir(dIdx, { pure_instrumental_beds: [...beds, newBed] });
                    }}
                    className="ui-btn py-0.5 px-2 text-[11px]"
                  >
                    <Plus className="w-3 h-3" /> 新增底曲
                  </button>
                </div>
                {beds.map((bed, bIdx) => (
                  <BgmBedCard
                    key={bed.track_id || bIdx}
                    slug={activeDetail.overview.slug}
                    direction={dir}
                    bedIndex={bIdx}
                    bed={bed}
                    target={activeTarget}
                    existingTrack={savedTracks[bed.track_id || `dir_${dir.direction_id}_bed_${bIdx + 1}`]}
                    onGenerated={(t) => setSavedTracks((prev) => ({ ...prev, [t.trackId]: t }))}
                    onChangeBed={(nextBed) => {
                      const nextBeds = [...beds];
                      nextBeds[bIdx] = nextBed;
                      updateDir(dIdx, { pure_instrumental_beds: nextBeds });
                    }}
                    onDeleteBed={() =>
                      updateDir(dIdx, { pure_instrumental_beds: beds.filter((_, i) => i !== bIdx) })
                    }
                  />
                ))}
              </div>

              {songs.length > 0 && (
                <div className="space-y-2.5">
                  <div className="font-semibold flex items-center gap-1.5 text-[var(--studio-text)]">
                    <Mic2 className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
                    <span>角色音色主题曲（关联角色音色库 · 支持 AI 重写与 20s 长参考干声）</span>
                  </div>
                  {songs.map((song, sIdx) => (
                    <VocalSongCard
                      key={sIdx}
                      slug={activeDetail.overview.slug}
                      direction={dir}
                      songIndex={sIdx}
                      song={song}
                      voiceCharacters={activeDetail.voiceCast?.characters ?? []}
                      target={activeTarget}
                      existingTrack={savedTracks[`dir_${dir.direction_id}_song_${sIdx + 1}`]}
                      onGenerated={(t) => setSavedTracks((prev) => ({ ...prev, [t.trackId]: t }))}
                      onChangeSong={(nextSong) => {
                        const next = [...songs];
                        next[sIdx] = nextSong;
                        updateDir(dIdx, { character_vocal_songs: next });
                      }}
                    />
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
