/**
 * BgmStudioEditor.tsx —— 分 Tab 单列完整配乐台（主界面直接展示与编辑每首曲目的风格提示词、参数与歌词；每首仅保留 1-2 个清爽按钮，点击弹出统一多模型生曲/上传弹窗）。
 */

import React, { useEffect, useRef, useState } from "react";

import { CheckCircle2, Disc3, Loader2, Mic2, Music, Plus, RefreshCw, Save, Settings, Sparkles } from "lucide-react";

import { StorySoundCard } from "./StorySoundCard";
import { MusicVersions } from "./MusicVersions";
import { BgmBedCard } from "./BgmBedCard";
import { createDefaultBgmBed } from "./bgmModelRouting";
import { type ActiveTrackModalTarget, BgmTrackStudioModal } from "./BgmTrackStudioModal";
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
  const [activeDirIdx, setActiveDirIdx] = useState(0);
  const [modalTarget, setModalTarget] = useState<ActiveTrackModalTarget | null>(null);
  const [planning, setPlanning] = useState(false);
  const [saving, setSaving] = useState(false);
  const [regenPackOpen, setRegenPackOpen] = useState(false);
  const [regenPackNote, setRegenPackNote] = useState("");
  const [regeningPack, setRegeningPack] = useState(false);
  const [musicCfg, setMusicCfg] = useState<MaskedMusicSettings | null>(null);
  const [revision, setRevision] = useState(0);
  const [selection, setSelection] = useState(0);
  const refresh = () => { setRevision(v => v + 1); setSelection(v => v + 1); };
  const preview = (track: GeneratedMusicTrack) => {
    setSavedTracks(prev => ({ ...prev, [track.trackId]: track }));
    setRevision(v => v + 1);
  };
  const [savedTracks, setSavedTracks] = useState<Record<string, GeneratedMusicTrack>>({});

  useEffect(() => {
    const slug = activeDetail?.overview.slug ?? "";
    const sig = activeDetail?.musicPack ? `${slug}::${JSON.stringify(activeDetail.musicPack)}` : `${slug}::null`;
    if (sig === lastPackSyncSigRef.current) return;
    lastPackSyncSigRef.current = sig;
    if (activeDetail?.musicPack) {
      const cloned = structuredClone(activeDetail.musicPack);
      setPack(cloned);
      const selIdx = cloned.directions.findIndex((d) => d.direction_id === (cloned.selected_direction_id ?? "A"));
      setActiveDirIdx(selIdx >= 0 ? selIdx : 0);
    } else {
      setPack(null);
    }
  }, [activeDetail?.overview.slug, activeDetail?.musicPack]);

  useEffect(() => {
    const slug = activeDetail?.overview.slug;
    let alive = true;
    const refreshMusicConfig = () => {
      void fetchMusicSettings()
        .then(({ data }) => { if (alive) setMusicCfg(data); })
        .catch(() => {});
    };
    refreshMusicConfig();
    window.addEventListener("nw-music-settings-updated", refreshMusicConfig);
    if (slug) {
      void listProjectMusic(slug)
        .then(({ data }) => {
          if (!alive) return;
          const map: Record<string, GeneratedMusicTrack> = {};
          for (const t of data) map[t.trackId] = t;
          setSavedTracks(map);
        })
        .catch(() => { if (alive) setSavedTracks({}); });
    }
    return () => {
      alive = false;
      window.removeEventListener("nw-music-settings-updated", refreshMusicConfig);
    };
  }, [activeDetail?.overview.slug, settingsModalOpen, selection]);

  if (!activeDetail) return null;
  const versions = <MusicVersions key={activeDetail.overview.slug} slug={activeDetail.overview.slug} revision={revision} onSaved={refresh}/>;
  const sound = <StorySoundCard key={`${activeDetail.overview.slug}:${revision}:${activeDetail.musicPack?.story_score?.source_sha256}`} detail={activeDetail}
    hasChanges={JSON.stringify(pack) !== JSON.stringify(activeDetail.musicPack ?? null)}
    disabled={saving || regeningPack || !!modalTarget || regenPackOpen} lock={setPlanning}/>;
  if (!pack || pack.directions.length === 0) {
    return <div className="space-y-4">{sound}{versions}</div>;
  }

  const safeIdx = Math.min(activeDirIdx, pack.directions.length - 1);
  const dir = pack.directions[safeIdx];
  const isMain = (pack.selected_direction_id ?? "A") === dir.direction_id;
  const beds = dir.pure_instrumental_beds ?? [];
  const songs = dir.character_vocal_songs ?? [];

  const updateDir = (idx: number, patch: Partial<MusicDirection>) => {
    setPack({ ...pack, directions: pack.directions.map((d, i) => (i === idx ? { ...d, ...patch } : d)) });
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data, timestamp } = await saveMusicPack(activeDetail.overview.slug, pack);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "配乐参数与歌词修改已保存！");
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
      pushToast("success", "已按最新剧本重做整套 A/B 配乐方案！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setRegeningPack(false);
    }
  };

  const cue = pack.story_score?.music;
  const modalDir = modalTarget ? pack.directions[modalTarget.directionIndex] : null;
  const modalBed = modalTarget?.kind === "bed" ? (modalDir?.pure_instrumental_beds ?? [])[modalTarget.itemIndex] : undefined;
  const modalSong = modalTarget?.kind === "song" ? (modalDir?.character_vocal_songs ?? [])[modalTarget.itemIndex] : undefined;
  const modalTrackId = modalTarget && modalDir
    ? modalTarget.kind === "bed"
      ? (modalBed?.track_id || `dir_${modalDir.direction_id}_bed_${modalTarget.itemIndex + 1}`)
      : `dir_${modalDir.direction_id}_song_${modalTarget.itemIndex + 1}`
    : "";

  return (
    <div className="space-y-4 text-xs">
      {sound}
      {versions}
      <fieldset disabled={planning} className="space-y-4 min-w-0">
      {/* 精简顶栏：方向切换 Tab + 引擎设置 + 保存 */}
      <div className="ui-card p-3 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="ui-tabs" role="tablist">
            {pack.directions.map((d, idx) => (
              <button
                key={d.direction_id}
                type="button"
                role="tab"
                aria-selected={safeIdx === idx}
                onClick={() => setActiveDirIdx(idx)}
                className="ui-tab text-xs py-1 px-3"
              >
                <span>
                  方向 {d.direction_id}{(pack.selected_direction_id ?? "A") === d.direction_id ? " ★ 主推" : ""}
                </span>
              </button>
            ))}
          </div>

          <div className="flex items-center gap-1.5">
            <button type="button" onClick={() => setSettingsModalOpen(true)} className="ui-btn text-xs">
              <Settings className="w-3.5 h-3.5" />
              <span>音乐引擎设置</span>
            </button>
            <button type="button" onClick={() => setRegenPackOpen((v) => !v)} className="ui-btn text-xs">
              <Sparkles className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>{regenPackOpen ? "收起" : "重做配乐"}</span>
            </button>
            <button type="button" disabled={saving} onClick={() => void handleSave()} className="ui-btn ui-btn--primary text-xs">
              <Save className="w-3.5 h-3.5" />
              <span>{saving ? "保存中..." : "保存"}</span>
            </button>
          </div>
        </div>

        {regenPackOpen && (
          <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-[var(--studio-border)]">
            <input
              value={regenPackNote}
              onChange={(e) => setRegenPackNote(e.target.value)}
              placeholder="可选风格要求（如：冷幽默老爵士+悬疑弦乐、去掉民俗唢呐）"
              className="ui-input py-1.5 px-2.5 text-xs flex-1 min-w-[240px]"
            />
            <button type="button" disabled={regeningPack} onClick={() => void handleRegeneratePack()} className="ui-btn ui-btn--primary text-xs shrink-0">
              {regeningPack ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
              <span>{regeningPack ? "重做中..." : "立即重做 A/B 配乐"}</span>
            </button>
          </div>
        )}
      </div>

      {/* 当前方向单列完整视图：所有曲目详情、风格提示词、设置与歌词一览无余 */}
      <div className="ui-card p-4 space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-[var(--studio-border)]">
          <div className="flex items-center gap-3 flex-1 min-w-0">
            <div className="w-9 h-9 rounded-lg bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] flex items-center justify-center shrink-0">
              <Music className="w-4.5 h-4.5" />
            </div>
            <div className="min-w-0 flex-1 space-y-0.5">
              <input
                value={dir.direction_name}
                onChange={(e) => updateDir(safeIdx, { direction_name: e.target.value })}
                className="ui-input py-1 text-xs font-bold w-full max-w-md"
              />
              <div className="text-[11px] text-[var(--studio-text-muted)] truncate">
                {[...(dir.musical_dna?.lead_instruments ?? []), dir.musical_dna?.default_bpm ? `${dir.musical_dna.default_bpm} BPM` : ""].filter(Boolean).join(" · ")}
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
            <span>{isMain ? "当前主推方向" : "设为主推方向"}</span>
          </button>
        </div>

        {/* 1. 角色主题曲（完整展示曲风、音色绑定与歌词 + 底部极简生曲/上传入口） */}
        {songs.length > 0 && (
          <div className="space-y-3">
            <div className="font-semibold flex items-center gap-1.5 text-[var(--studio-text)]">
              <Mic2 className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>角色音色主题曲 ({songs.length} 首)</span>
            </div>
            <div className="space-y-3">
              {songs.map((song, sIdx) => {
                const tid = `dir_${dir.direction_id}_song_${sIdx + 1}`;
                return (
                  <VocalSongCard
                    key={tid}
                    slug={activeDetail.overview.slug}
                    direction={dir}
                    songIndex={sIdx}
                    song={song}
                    voiceCharacters={activeDetail.voiceCast?.characters ?? []}
                    target={null}
                    existingTrack={savedTracks[tid]}
                    onOpenStudio={(dur) => setModalTarget({ kind: "song", directionIndex: safeIdx, itemIndex: sIdx, durationSec: dur })}
                    onChangeSong={(nextSong) => {
                      const list = [...songs];
                      list[sIdx] = nextSong;
                      updateDir(safeIdx, { character_vocal_songs: list });
                    }}
                    onGenerated={preview}
                  />
                );
              })}
            </div>
          </div>
        )}

        {/* 2. 纯音乐循环底床 BGM（完整展示场景、BPM、器乐提示词 + 底部极简生曲/上传入口） */}
        <div className="space-y-3">
          <div className="flex items-center justify-between gap-2">
            <div className="font-semibold flex items-center gap-1.5 text-[var(--studio-text)]">
              <Disc3 className="w-3.5 h-3.5 text-[var(--studio-accent)]" />
              <span>纯音乐循环底床 BGM ({beds.length} 首)</span>
            </div>
            <button
              type="button"
              onClick={() => updateDir(safeIdx, { pure_instrumental_beds: [...beds, createDefaultBgmBed(dir, beds.length + 1)] })}
              className="ui-btn py-0.5 px-2 text-[11px]"
            >
              <Plus className="w-3 h-3" /> 新增底曲
            </button>
          </div>
          <div className="space-y-3">
            {beds.map((bed, bIdx) => {
              const tid = bed.track_id || `dir_${dir.direction_id}_bed_${bIdx + 1}`;
              return (
                <BgmBedCard
                  key={tid}
                  slug={activeDetail.overview.slug}
                  direction={dir}
                  bedIndex={bIdx}
                  bed={bed}
                  target={null}
                  existingTrack={savedTracks[tid]}
                  onOpenStudio={() => setModalTarget({ kind: "bed", directionIndex: safeIdx, itemIndex: bIdx,
                    durationSec: cue && cue.track_id === bed.track_id ? Math.ceil(cue.end_sec - cue.start_sec) : undefined })}
                  onChangeBed={(nextBed) => {
                    const list = [...beds];
                    list[bIdx] = nextBed;
                    updateDir(safeIdx, { pure_instrumental_beds: list });
                  }}
                  onDeleteBed={() => updateDir(safeIdx, { pure_instrumental_beds: beds.filter((_, i) => i !== bIdx) })}
                  onGenerated={preview}
                />
              );
            })}
          </div>
        </div>
      </div>

      {/* 专注生曲与上传弹窗 */}
      {modalTarget && modalDir && (
        <BgmTrackStudioModal
          slug={activeDetail.overview.slug}
          direction={modalDir}
          kind={modalTarget.kind}
          itemIndex={modalTarget.itemIndex}
          durationSec={modalTarget.durationSec}
          bed={modalBed}
          song={modalSong}
          voiceCharacters={activeDetail.voiceCast?.characters ?? []}
          musicCfg={musicCfg}
          existingTrack={savedTracks[modalTrackId]}
          onClose={() => setModalTarget(null)}
          onGenerated={preview}
        />
      )}
      </fieldset>
    </div>
  );
};
