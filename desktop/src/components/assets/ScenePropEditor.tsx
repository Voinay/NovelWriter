/**
 * ScenePropEditor.tsx —— 场景四视图与 `#808080` 中性灰道具/武器可编辑面板。
 */

import React, { useEffect, useState } from "react";

import { Copy, Plus, Save, Trash2 } from "lucide-react";

import { AssetVariantsList } from "./AssetVariantsList";
import { SceneAnchorBadges } from "./SceneAnchorBadges";
import { PretextTextArea } from "../ui/PretextTextArea";

import { saveStyledAssets } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { PropSheet, SceneSheet, StyledAssetsPack } from "../../types";

export const ScenePropEditor: React.FC = () => {
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [pack, setPack] = useState<StyledAssetsPack | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (activeDetail?.styledAssets) {
      setPack(structuredClone(activeDetail.styledAssets));
    }
  }, [activeDetail?.styledAssets]);

  if (!activeDetail || !pack) return null;

  const scenes = pack.scene_sheets ?? [];
  const propsList = pack.prop_sheets ?? [];
  const charsList = pack.character_sheets ?? [];

  const bindCharacterToScene = (assetId: string, sceneId: string) => {
    setPack({
      ...pack,
      character_sheets: charsList.map((c) =>
        c.asset_id === assetId ? { ...c, anchored_scene_id: sceneId } : c,
      ),
    });
  };

  const bindPropToScene = (assetId: string, sceneId: string) => {
    setPack({
      ...pack,
      prop_sheets: propsList.map((p) =>
        p.asset_id === assetId
          ? { ...p, placement: sceneId ? "scene_fixture" : "portable", anchored_scene_id: sceneId }
          : p,
      ),
    });
  };

  const updateScene = (idx: number, patch: Partial<SceneSheet>) => {
    setPack({
      ...pack,
      scene_sheets: scenes.map((s, i) => (i === idx ? { ...s, ...patch } : s)),
    });
  };

  const updateProp = (idx: number, patch: Partial<PropSheet>) => {
    setPack({
      ...pack,
      prop_sheets: propsList.map((p, i) => (i === idx ? { ...p, ...patch } : p)),
    });
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data, timestamp } = await saveStyledAssets(activeDetail.overview.slug, pack);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "场景与道具设定已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-6 text-xs">
      <div className="flex justify-end">
        <button
          type="button"
          disabled={saving}
          onClick={() => void handleSave()}
          className="ui-btn ui-btn--primary text-xs"
        >
          <Save className="w-3.5 h-3.5" />
          <span>{saving ? "保存中..." : "保存场景与道具修改"}</span>
        </button>
      </div>

      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <span className="font-semibold text-sm">常驻场景与 180° 反打空间锚点 ({scenes.length})</span>
          <button
            type="button"
            onClick={() =>
              setPack({
                ...pack,
                scene_sheets: [
                  ...scenes,
                  {
                    asset_id: `scene-${String(scenes.length + 1).padStart(3, "0")}`,
                    name: "新常驻场景", place_type: "内景", time_of_day: "夜晚",
                    spatial_notes: "主光源与东西南北陈设锚点",
                    four_view_prompt: "16:9四宫格无人物场景设定图...", aspect_ratio: "16:9",
                  },
                ],
              })
            }
            className="ui-btn text-xs"
          >
            <Plus className="w-3.5 h-3.5" /> 新增场景
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {scenes.map((sc, idx) => (
            <div key={sc.asset_id} className="ui-card p-4 space-y-2">
              <div className="flex items-center gap-2">
                <span className="ui-badge font-mono">{sc.asset_id}</span>
                <input
                  value={sc.name}
                  onChange={(e) => updateScene(idx, { name: e.target.value })}
                  className="ui-input py-1 font-bold flex-1"
                />
                <button
                  type="button"
                  onClick={() => {
                    void navigator.clipboard.writeText(sc.four_view_prompt);
                    pushToast("success", `已复制「${sc.name}」四视图提示词`);
                  }}
                  className="ui-btn py-1 px-2"
                >
                  <Copy className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => setPack({ ...pack, scene_sheets: scenes.filter((_, i) => i !== idx) })}
                  className="ui-btn ui-btn--ghost p-1"
                >
                  <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                </button>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <input value={sc.place_type ?? "内景"} onChange={(e) => updateScene(idx, { place_type: e.target.value })} placeholder="内景 / 外景" className="ui-input py-1" />
                <input value={sc.time_of_day ?? "夜晚"} onChange={(e) => updateScene(idx, { time_of_day: e.target.value })} placeholder="昼 / 夜 / 黄昏" className="ui-input py-1" />
              </div>
              <SceneAnchorBadges
                sceneId={sc.asset_id} allScenes={scenes} parentSceneId={sc.parent_scene_id} parentSceneRelation={sc.parent_scene_relation}
                characters={charsList} propsList={propsList} onBindCharacter={bindCharacterToScene} onBindProp={bindPropToScene}
                onChangeParentScene={(pid, rel) => updateScene(idx, { parent_scene_id: pid || undefined, parent_scene_relation: pid ? rel : undefined })}
              />
              <PretextTextArea
                minRows={3}
                maxRows={14}
                value={sc.four_view_prompt}
                onChange={(e) => updateScene(idx, { four_view_prompt: e.target.value })}
                className="ui-textarea text-xs leading-relaxed"
              />
              <AssetVariantsList
                title="同场景多状态变化 · 共享空间格局"
                addLabel="新增变化"
                namePlaceholder="状态名"
                tagPlaceholder="昼/夜"
                promptPlaceholder="光线/天气/陈设变化细节..."
                defaultNewItem={{
                  variant_name: "深夜断电版",
                  tag: "深夜",
                  state_prompt: "保持房间户型与家具摆位不变，灯光熄灭仅留窗外冷月光...",
                }}
                items={(sc.state_variants ?? []).map((sv) => ({
                  variant_name: sv.variant_name,
                  tag: sv.time_of_day ?? "",
                  state_prompt: sv.state_prompt,
                  referenced_prop_ids: sv.referenced_prop_ids ?? [],
                }))}
                propOptions={propsList.map((p) => ({ asset_id: p.asset_id, name: p.name }))}
                onChange={(next) =>
                  updateScene(idx, {
                    state_variants: next.map((x) => ({
                      variant_name: x.variant_name,
                      time_of_day: x.tag ?? "",
                      state_prompt: x.state_prompt,
                      referenced_prop_ids: x.referenced_prop_ids?.length ? x.referenced_prop_ids : undefined,
                    })),
                  })
                }
              />
            </div>
          ))}
        </div>
      </section>

      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <span className="font-semibold text-sm">关键道具与武器库 ({propsList.length})</span>
          <button
            type="button"
            onClick={() =>
              setPack({
                ...pack,
                prop_sheets: [
                  ...propsList,
                  {
                    asset_id: `prop-${String(propsList.length + 1).padStart(3, "0")}`,
                    name: "新道具", is_weapon: false, placement: "portable", owner_name: "",
                    neutral_gray_808080_required: true, scale_cm_note: "长约 18cm，单手可握",
                    image_generation_prompt: "1:1 道具设定图，#808080 中性灰背景...", aspect_ratio: "1:1",
                  },
                ],
              })
            }
            className="ui-btn text-xs"
          >
            <Plus className="w-3.5 h-3.5" /> 新增道具
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {propsList.map((pr, idx) => (
            <div key={pr.asset_id} className="ui-card p-4 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2 flex-1">
                  <span className="ui-badge font-mono">{pr.asset_id}</span>
                  <input
                    value={pr.name}
                    onChange={(e) => updateProp(idx, { name: e.target.value })}
                    className="ui-input py-1 font-bold flex-1"
                  />
                </div>
                {pr.neutral_gray_808080_required && <span className="neutral-gray-swatch">#808080</span>}
                <button
                  type="button"
                  onClick={() => setPack({ ...pack, prop_sheets: propsList.filter((_, i) => i !== idx) })}
                  className="ui-btn ui-btn--ghost p-1"
                >
                  <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                </button>
              </div>

              <div className="flex flex-wrap items-center gap-3">
                <label className="inline-flex items-center gap-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={Boolean(pr.neutral_gray_808080_required)}
                    onChange={(e) =>
                      updateProp(idx, { neutral_gray_808080_required: e.target.checked })
                    }
                  />
                  <span title="使用纯中灰色棚拍背景（色号 #808080），防止透明/浅色/金属反光道具在白底上融化看不清">
                    中性灰棚拍底（防反光穿帮）
                  </span>
                </label>
                <label className="inline-flex items-center gap-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={Boolean(pr.is_weapon)}
                    onChange={(e) => updateProp(idx, { is_weapon: e.target.checked })}
                  />
                  <span>weapon 武器/法器</span>
                </label>
                <label className="inline-flex items-center gap-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={pr.placement === "scene_fixture"}
                    onChange={(e) =>
                      updateProp(idx, {
                        placement: e.target.checked ? "scene_fixture" : "portable",
                        anchored_scene_id: e.target.checked ? pr.anchored_scene_id : "",
                      })
                    }
                  />
                  <span>场景固定大件</span>
                </label>
              </div>
              {pr.placement === "scene_fixture" && scenes.length > 0 && (
                <select
                  value={pr.anchored_scene_id ?? ""}
                  onChange={(e) => updateProp(idx, { anchored_scene_id: e.target.value })}
                  className="ui-select py-1 text-xs w-full"
                >
                  <option value="">选择锚定场景（导出该场景母版时自动 @ 本大件）</option>
                  {scenes.map((sc) => (
                    <option key={sc.asset_id} value={sc.asset_id}>
                      {sc.asset_id} · {sc.name}
                    </option>
                  ))}
                </select>
              )}

              <div className="grid grid-cols-2 gap-2">
                <input
                  value={pr.owner_name ?? ""}
                  onChange={(e) => updateProp(idx, { owner_name: e.target.value })}
                  placeholder="归属角色名"
                  className="ui-input py-1"
                />
                <input
                  value={pr.scale_cm_note ?? ""}
                  onChange={(e) => updateProp(idx, { scale_cm_note: e.target.value })}
                  placeholder="手掌厘米尺寸参照"
                  className="ui-input py-1"
                />
              </div>

              <PretextTextArea
                minRows={3}
                maxRows={14}
                value={pr.image_generation_prompt}
                onChange={(e) => updateProp(idx, { image_generation_prompt: e.target.value })}
                className="ui-textarea text-xs leading-relaxed"
              />
              <AssetVariantsList
                title="同道具多状态变化 · 共享造型与尺寸"
                addLabel="新增形态"
                namePlaceholder="形态名"
                tagPlaceholder="触发条件"
                promptPlaceholder="破损/发光/出鞘/升级后的视觉变化细节..."
                defaultNewItem={{
                  variant_name: "觉醒发光态",
                  tag: "激战时",
                  state_prompt: "保持主体造型与尺寸比例一致，表面纹路亮起冷蓝微光，边缘带细微战损划痕...",
                }}
                items={(pr.state_variants ?? []).map((pv) => ({
                  variant_name: pv.variant_name,
                  tag: pv.condition ?? "",
                  state_prompt: pv.state_prompt,
                }))}
                onChange={(next) =>
                  updateProp(idx, {
                    state_variants: next.map((x) => ({
                      variant_name: x.variant_name,
                      condition: x.tag ?? "",
                      state_prompt: x.state_prompt,
                    })),
                  })
                }
              />
            </div>
          ))}
        </div>
      </section>
    </div>
  );
};
