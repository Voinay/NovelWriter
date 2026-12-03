/**
 * BgmStudioEditor.tsx —— Suno `chirp-v6` + MiniMax `music-01` 双方向配乐与主题曲可编辑台。
 *
 * 支持持久化切换主推方向（A/B），直接修改主奏乐器母题、BPM、闪避分贝与角色主题曲歌词。
 */

import React, { useEffect, useState } from "react";

import { CheckCircle2, Copy, Disc3, Mic2, Save } from "lucide-react";

import { saveMusicPack } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { MusicDirection, MusicPack } from "../../types";

export const BgmStudioEditor: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [pack, setPack] = useState<MusicPack | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (activeDetail?.musicPack) {
      setPack(structuredClone(activeDetail.musicPack));
    } else {
      setPack(null);
    }
  }, [activeDetail?.musicPack]);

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

  return (
    <div className="space-y-4 text-xs">
      <div className="flex justify-end">
        <button
          type="button"
          disabled={saving}
          onClick={() => void handleSave()}
          className="ui-btn ui-btn--primary text-xs"
        >
          <Save className="w-3.5 h-3.5" />
          <span>{saving ? "保存中..." : "保存配乐与歌词修改"}</span>
        </button>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {pack.directions.map((dir, dIdx) => {
          const isMain = (pack.selected_direction_id ?? "A") === dir.direction_id;
          const songs = dir.character_vocal_songs ?? [];
          const beds = dir.pure_instrumental_beds ?? [];

          return (
            <div key={dir.direction_id} className="vinyl-card space-y-4">
              <div className="flex items-start justify-between gap-2">
                <div className="flex items-center gap-3 flex-1">
                  <div className="vinyl-disc" aria-hidden="true" />
                  <div className="flex-1 space-y-1">
                    <input
                      value={dir.direction_name}
                      onChange={(e) => updateDir(dIdx, { direction_name: e.target.value })}
                      className="ui-input py-1 text-xs font-bold"
                    />
                    <div className="opacity-80 text-[11px]">
                      乐器母题：{(dir.musical_dna?.lead_instruments ?? []).join(" + ")} ·{" "}
                      {dir.musical_dna?.default_bpm ?? 108} BPM
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  onClick={() => setPack({ ...pack, selected_direction_id: dir.direction_id })}
                  className={`ui-btn text-xs ${isMain ? "ui-btn--primary" : ""}`}
                >
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  <span>{isMain ? "已选主推" : "设为主推"}</span>
                </button>
              </div>

              {beds.length > 0 && (
                <div className="space-y-2">
                  <div className="font-semibold flex items-center gap-1.5">
                    <Disc3 className="w-3.5 h-3.5" />
                    <span>纯音乐循环底床 ({beds.length})</span>
                  </div>
                  {beds.map((bed, bIdx) => {
                    const styleStr =
                      bed.suno_api?.payload?.style ?? bed.minimax_music_api?.payload?.prompt ?? "";
                    return (
                      <div key={bIdx} className="p-2.5 rounded bg-black/25 border border-white/10 space-y-1.5">
                        <div className="flex items-center justify-between">
                          <span className="font-semibold">{bed.title}</span>
                          <button
                            type="button"
                            onClick={() => {
                              void navigator.clipboard.writeText(JSON.stringify(bed, null, 2));
                              pushToast("success", `已复制 ${bed.title} API 参数`);
                            }}
                            className="ui-btn py-0.5 px-2 text-[11px]"
                          >
                            <Copy className="w-3 h-3" /> 复制参数
                          </button>
                        </div>
                        <textarea
                          rows={2}
                          value={styleStr}
                          onChange={(e) => {
                            const nextBeds = [...beds];
                            nextBeds[bIdx] = {
                              ...bed,
                              suno_api: { payload: { ...bed.suno_api?.payload, style: e.target.value } },
                              minimax_music_api: {
                                payload: { ...bed.minimax_music_api?.payload, prompt: e.target.value },
                              },
                            };
                            updateDir(dIdx, { pure_instrumental_beds: nextBeds });
                          }}
                          className="ui-textarea text-xs"
                        />
                      </div>
                    );
                  })}
                </div>
              )}

              {songs.length > 0 && (
                <div className="space-y-2">
                  <div className="font-semibold flex items-center gap-1.5">
                    <Mic2 className="w-3.5 h-3.5" />
                    <span>角色音色主题曲（可直接改歌名、演唱角色与歌词）</span>
                  </div>
                  {songs.map((song, sIdx) => {
                    const lyr = song.lyrics ?? song.lyrics_structured ?? "";
                    return (
                      <div key={sIdx} className="p-2.5 rounded bg-black/30 border border-white/15 space-y-2">
                        <div className="grid grid-cols-2 gap-2">
                          <input
                            value={song.title ?? song.song_title ?? ""}
                            onChange={(e) => {
                              const next = [...songs];
                              next[sIdx] = { ...song, title: e.target.value };
                              updateDir(dIdx, { character_vocal_songs: next });
                            }}
                            placeholder="歌曲标题"
                            className="ui-input py-1 text-xs"
                          />
                          <input
                            value={song.singer_character ?? song.vocal_character ?? ""}
                            onChange={(e) => {
                              const next = [...songs];
                              next[sIdx] = { ...song, singer_character: e.target.value };
                              updateDir(dIdx, { character_vocal_songs: next });
                            }}
                            placeholder="演唱角色"
                            className="ui-input py-1 text-xs"
                          />
                        </div>
                        <textarea
                          rows={5}
                          value={lyr}
                          onChange={(e) => {
                            const next = [...songs];
                            next[sIdx] = { ...song, lyrics: e.target.value };
                            updateDir(dIdx, { character_vocal_songs: next });
                          }}
                          className="ui-textarea text-xs"
                        />
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
