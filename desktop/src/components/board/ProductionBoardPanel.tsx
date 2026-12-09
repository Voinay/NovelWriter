/**
 * ProductionBoardPanel.tsx —— 工作区 ⑥「全剧资产定妆与音色总览画布」（位于 ⑤ 有声与 ⑦ 导出之间）。
 *
 * 1:1 预览将同步至 AI-Canvas「00 · 全剧资产定妆与音色总览」画布的全部定妆内容：
 * 人物定妆与多服装变体、场景四视图/180°反打与多状态变化、道具与多状态变化、角色锁定音色、以及 H3/Seedance 视频提示词。
 */

import React, { useState } from "react";

import {
  Clapperboard,
  Copy,
  FolderOutput,
  Layers,
  Mic,
  Package,
  Palette,
  Users,
  Video,
} from "lucide-react";

import { useI18n } from "../../i18n";
import { useStudioStore } from "../../store/useStudioStore";

type BoardFilter = "all" | "characters" | "scenes" | "props" | "voices" | "videos";

export const ProductionBoardPanel: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const setAssetsTab = useStudioStore((s) => s.setAssetsTab);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();
  const [filter, setFilter] = useState<BoardFilter>("all");

  if (!activeDetail) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-[var(--studio-text-muted)]">
        {t("请先在左侧书架选择一部作品。", "Select a project from the bookshelf first.")}
      </div>
    );
  }

  const chars = activeDetail.styledAssets.character_sheets ?? [];
  const scenes = activeDetail.styledAssets.scene_sheets ?? [];
  const propsList = activeDetail.styledAssets.prop_sheets ?? [];
  const voices = activeDetail.voiceCast.characters ?? [];
  const episodes = activeDetail.dramaPack?.episodes ?? [];

  const outfitCount = chars.reduce((acc, c) => acc + (c.outfit_variants?.length ?? 0), 0);
  const sceneVarCount = scenes.reduce((acc, s) => acc + (s.state_variants?.length ?? 0), 0);
  const propVarCount = propsList.reduce((acc, p) => acc + (p.state_variants?.length ?? 0), 0);
  const lockedVoiceCount = voices.filter((v) => Boolean(v.local_reference_audio?.rel_path)).length;
  const totalVideoBlocks = episodes.reduce((acc, ep) => acc + (ep.video_15s_blocks?.length ?? 0), 0);

  const copyPrompt = (label: string, text: string) => {
    void navigator.clipboard.writeText(text);
    pushToast("success", `已复制「${label}」提示词`);
  };

  const jumpEdit = (tab: "characters" | "scenes_props" | "voices") => {
    setAssetsTab(tab);
    setActiveStage("assets");
  };

  const show = (k: BoardFilter) => filter === "all" || filter === k;
  const stats = [
    { icon: Users, label: "人物与换装", val: `${chars.length} 位 · ${outfitCount} 换装` },
    { icon: Clapperboard, label: "场景与变化", val: `${scenes.length} 处 · ${sceneVarCount} 变化` },
    { icon: Package, label: "道具与变化", val: `${propsList.length} 件 · ${propVarCount} 变化` },
    { icon: Mic, label: "角色锁定音色", val: `${lockedVoiceCount} / ${voices.length} 已锁参考音` },
    { icon: Video, label: "带 @ 视频分镜", val: `${episodes.length} 集 · ${totalVideoBlocks} 段` },
  ];

  return (
    <div className="studio-page-scroll h-full p-6">
      <div className="max-w-6xl mx-auto space-y-5 text-xs">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="serif-heading text-xl font-bold m-0 flex items-center gap-2">
              <Layers className="w-5 h-5 text-[var(--studio-accent)]" />
              <span>
                {t(
                  `《${activeDetail.overview.seriesTitle}》 · 全剧资产定妆与音色总览画布`,
                  `${activeDetail.overview.seriesTitle} · Master Setup & Voice Board`,
                )}
              </span>
            </h1>
            <p className="m-0 mt-1 text-[var(--studio-text-secondary)]">
              {t(
                "对应导入 AI-Canvas 后的独立置顶画布「00 · 全剧资产定妆与音色总览」，可逐项核验人物/换装、场景/反打/变化、道具/变化、参考声纹与视频提示词。",
                "1:1 preview of the top-level AI-Canvas master setup canvas (cast, outfits, scenes, variants, props, voices & video prompts).",
              )}
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button type="button" onClick={() => jumpEdit("voices")} className="ui-btn text-xs">
              <Mic className="w-3.5 h-3.5" />
              <span>{t("去 ④ 补锁音色", "Lock Voices in ④")}</span>
            </button>
            <button
              type="button"
              onClick={() => setActiveStage("export")}
              className="ui-btn ui-btn--primary text-xs"
            >
              <FolderOutput className="w-3.5 h-3.5" />
              <span>{t("前往 ⑦ 同步到 AI Canvas", "Go to ⑦ Export / Sync")}</span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-3">
          {stats.map(({ icon: StatIcon, label, val }) => (
            <div key={label} className="ui-card p-3 space-y-1">
              <div className="text-[var(--studio-text-secondary)] flex items-center gap-1">
                <StatIcon className="w-3.5 h-3.5" /> {label}
              </div>
              <div className="text-base font-bold">{val}</div>
            </div>
          ))}
        </div>

        <div className="ui-tabs" role="tablist">
          {(
            [
              ["all", "全部总览"],
              ["characters", `人物 (${chars.length})`],
              ["scenes", `场景 (${scenes.length})`],
              ["props", `道具 (${propsList.length})`],
              ["voices", `音色 (${voices.length})`],
              ["videos", `视频提示词 (${totalVideoBlocks})`],
            ] as Array<[BoardFilter, string]>
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={filter === id}
              onClick={() => setFilter(id)}
              className="ui-tab"
            >
              {label}
            </button>
          ))}
        </div>

        {show("characters") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-bold m-0">一、人物基础定妆与同人换装 ({chars.length})</h2>
              <button type="button" onClick={() => jumpEdit("characters")} className="ui-btn ui-btn--sm">
                <Palette className="w-3 h-3" /> 去 ④ 编辑人物
              </button>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {chars.map((c) => (
                <div key={c.asset_id} className="ui-card p-3 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 font-bold">
                      <span className="ui-badge font-mono">{c.asset_id}</span>
                      <span>{c.name}</span>
                      {c.role && <span className="text-[var(--studio-text-muted)] font-normal">· {c.role}</span>}
                    </div>
                    <button
                      type="button"
                      onClick={() => copyPrompt(c.name, c.primary_sheet_prompt)}
                      className="ui-btn ui-btn--sm"
                    >
                      <Copy className="w-3 h-3" /> 复制定妆词
                    </button>
                  </div>
                  <p className="m-0 text-[var(--studio-text-secondary)] line-clamp-3">{c.primary_sheet_prompt}</p>
                  {(c.outfit_variants?.length ?? 0) > 0 && (
                    <div className="pt-1.5 border-t border-[var(--studio-border)] flex flex-wrap gap-1.5">
                      {c.outfit_variants!.map((v, i) => (
                        <span key={i} className="ui-badge ui-badge--accent">换装：{v.variant_name || v.label || `造型 ${i + 1}`}</span>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </section>
        )}

        {show("scenes") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-bold m-0">二、场景四视图母版与同景变化 ({scenes.length})</h2>
              <button type="button" onClick={() => jumpEdit("scenes_props")} className="ui-btn ui-btn--sm">
                <Palette className="w-3 h-3" /> 去 ④ 编辑场景
              </button>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {scenes.map((s) => (
                <div key={s.asset_id} className="ui-card p-3 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5 font-bold">
                      <span className="ui-badge font-mono">{s.asset_id}</span>
                      <span>{s.name}</span>
                      <span className="ui-badge">{s.place_type ?? "内景"} · {s.time_of_day ?? "夜晚"}</span>
                      {s.parent_scene_id && <span className="ui-badge ui-badge--accent">{s.parent_scene_relation === "sub_area" ? "局部子机位" : "同屋相邻"} ← {scenes.find((p) => p.asset_id === s.parent_scene_id)?.name ?? s.parent_scene_id}</span>}
                    </div>
                    <button
                      type="button"
                      onClick={() => copyPrompt(`${s.name}·四视图`, s.four_view_prompt)}
                      className="ui-btn ui-btn--sm"
                    >
                      <Copy className="w-3 h-3" /> 复制四视图
                    </button>
                  </div>
                  <p className="m-0 text-[var(--studio-text-secondary)] line-clamp-3">{s.four_view_prompt}</p>
                  {s.reverse_angle_prompt && (
                    <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--studio-text-muted)]">
                      <span className="truncate">可选 180°反打（四视图右下已含，按需单补）：{s.reverse_angle_prompt}</span>
                      <button type="button" onClick={() => copyPrompt(`${s.name}·可选反打`, s.reverse_angle_prompt!)} className="ui-btn ui-btn--ghost py-0.5 px-1.5 text-[10.5px] shrink-0">复制</button>
                    </div>
                  )}
                  {(s.state_variants?.length ?? 0) > 0 && (
                    <div className="pt-1.5 border-t border-[var(--studio-border)] flex flex-wrap gap-1.5">
                      {s.state_variants!.map((v, i) => (
                        <span key={i} className="ui-badge ui-badge--accent">场景变化：{v.variant_name}</span>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </section>
        )}

        {show("props") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-bold m-0">三、道具 / 武器（#808080）与状态变化 ({propsList.length})</h2>
              <button type="button" onClick={() => jumpEdit("scenes_props")} className="ui-btn ui-btn--sm">
                <Palette className="w-3 h-3" /> 去 ④ 编辑道具
              </button>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {propsList.map((p) => (
                <div key={p.asset_id} className="ui-card p-3 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 font-bold">
                      <span className="ui-badge font-mono">{p.asset_id}</span>
                      <span>{p.name}</span>
                      {p.is_weapon && <span className="ui-badge ui-badge--warn">武器</span>}
                    </div>
                    <button
                      type="button"
                      onClick={() => copyPrompt(p.name, p.image_generation_prompt)}
                      className="ui-btn ui-btn--sm"
                    >
                      <Copy className="w-3 h-3" /> 复制提示词
                    </button>
                  </div>
                  <p className="m-0 text-[var(--studio-text-secondary)] line-clamp-3">{p.image_generation_prompt}</p>
                  {(p.state_variants?.length ?? 0) > 0 && (
                    <div className="pt-1.5 border-t border-[var(--studio-border)] flex flex-wrap gap-1.5">
                      {p.state_variants!.map((v, i) => (
                        <span key={i} className="ui-badge ui-badge--accent">道具变化：{v.variant_name}</span>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </section>
        )}

        {show("voices") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-bold m-0">四、角色音色与锁定参考声纹 ({lockedVoiceCount}/{voices.length})</h2>
              <button type="button" onClick={() => jumpEdit("voices")} className="ui-btn ui-btn--sm">
                <Mic className="w-3 h-3" /> 去 ④ 锁定参考音
              </button>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {voices.map((v) => {
                const locked = Boolean(v.local_reference_audio?.rel_path);
                return (
                  <div key={v.character_id} className="ui-card p-3 space-y-1">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 font-bold">
                        <span className="ui-badge font-mono">{v.character_id}</span>
                        <span>{v.name}</span>
                      </div>
                      <span className={`ui-badge ${locked ? "ui-badge--success" : "ui-badge--warn"}`}>
                        {locked ? `✓ 已锁定 (${v.local_reference_audio?.file_name})` : "待锁本地参考音"}
                      </span>
                    </div>
                    <p className="m-0 text-[var(--studio-text-secondary)]">{v.voice_design_prompt}</p>
                  </div>
                );
              })}
            </div>
          </section>
        )}

        {show("videos") && (
          <section className="space-y-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-bold m-0">五、带 @drama 引用的视频分镜提示词 ({totalVideoBlocks} 段)</h2>
              <button type="button" onClick={() => setActiveStage("script")} className="ui-btn ui-btn--sm">
                <Video className="w-3 h-3" /> 去 ③ 编改分镜
              </button>
            </div>
            {episodes.length === 0 ? (
              <div className="ui-card p-4 text-[var(--studio-text-muted)]">
                尚未在 ③ 剧本与分镜台编译视频提示词；前四项定妆与音色资产已可直接同步至 AI-Canvas。
              </div>
            ) : (
              <div className="space-y-2.5">
                {episodes.map((ep) => (
                  <div key={ep.episode_num} className="ui-card p-3 space-y-2">
                    <div className="flex items-center justify-between">
                      <span className="font-bold">EP{String(ep.episode_num).padStart(2, "0")} · {ep.title}</span>
                      <span className="ui-badge ui-badge--accent">
                        模型：{ep.target_video_model ?? "minimax_h3"} · {ep.video_15s_blocks.length} 段
                      </span>
                    </div>
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                      {ep.video_15s_blocks.map((blk, i) => {
                        const text = blk.prompt ?? blk.video_prompt_15s ?? "";
                        return (
                          <div key={i} className="rounded border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-2.5 space-y-1">
                            <div className="flex items-center justify-between gap-2">
                              <span className="font-semibold">
                                第 {i + 1} 段 ({blk.duration_sec ?? 15}s)
                              </span>
                              <button
                                type="button"
                                onClick={() => copyPrompt(`EP${ep.episode_num}第${i + 1}段`, text)}
                                className="ui-btn ui-btn--sm"
                              >
                                <Copy className="w-3 h-3" /> 复制
                              </button>
                            </div>
                            <p className="m-0 whitespace-pre-wrap text-[11px] text-[var(--studio-text-secondary)] line-clamp-5">
                              {text}
                            </p>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
};
