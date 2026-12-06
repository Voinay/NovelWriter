/**
 * ScenePropEditor.tsx —— 场景四视图与 `#808080` 中性灰道具/武器可编辑面板。
 */

import React, { useEffect, useState } from "react";

import { Copy, Plus, Save, Trash2 } from "lucide-react";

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
                    name: "新常驻场景",
                    place_type: "内景",
                    time_of_day: "夜晚",
                    spatial_notes: "主光源与东西南北陈设锚点",
                    four_view_prompt: "16:9四宫格无人物场景设定图...",
                    aspect_ratio: "16:9",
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
                  onClick={() =>
                    setPack({ ...pack, scene_sheets: scenes.filter((_, i) => i !== idx) })
                  }
                  className="ui-btn ui-btn--ghost p-1"
                >
                  <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                </button>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <input
                  value={sc.place_type ?? "内景"}
                  onChange={(e) => updateScene(idx, { place_type: e.target.value })}
                  placeholder="内景 / 外景"
                  className="ui-input py-1"
                />
                <input
                  value={sc.time_of_day ?? "夜晚"}
                  onChange={(e) => updateScene(idx, { time_of_day: e.target.value })}
                  placeholder="昼 / 夜 / 黄昏"
                  className="ui-input py-1"
                />
              </div>
              <textarea
                rows={3}
                value={sc.four_view_prompt}
                onChange={(e) => updateScene(idx, { four_view_prompt: e.target.value })}
                className="ui-textarea text-xs"
              />
              <div className="pt-2 border-t border-[var(--studio-border)] space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold text-[var(--studio-text-secondary)]">
                    同场景多状态变化 ({sc.state_variants?.length ?? 0}) · 共享空间格局
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      updateScene(idx, {
                        state_variants: [
                          ...(sc.state_variants ?? []),
                          { variant_name: "深夜断电版", time_of_day: "深夜", state_prompt: "保持房间户型与家具摆位不变，灯光熄灭仅留窗外冷月光..." },
                        ],
                      })
                    }
                    className="ui-btn py-0.5 px-2 text-[11px]"
                  >
                    <Plus className="w-3 h-3" /> 新增变化
                  </button>
                </div>
                {(sc.state_variants ?? []).map((sv, sidx) => (
                  <div key={sidx} className="flex items-center gap-1.5 bg-[var(--studio-elevated)] p-1.5 rounded">
                    <input
                      value={sv.variant_name}
                      onChange={(e) => {
                        const next = (sc.state_variants ?? []).map((x, j) =>
                          j === sidx ? { ...x, variant_name: e.target.value } : x,
                        );
                        updateScene(idx, { state_variants: next });
                      }}
                      placeholder="状态名"
                      className="ui-input py-0.5 text-xs w-24 shrink-0"
                    />
                    <input
                      value={sv.time_of_day ?? ""}
                      onChange={(e) => {
                        const next = (sc.state_variants ?? []).map((x, j) =>
                          j === sidx ? { ...x, time_of_day: e.target.value } : x,
                        );
                        updateScene(idx, { state_variants: next });
                      }}
                      placeholder="昼/夜"
                      className="ui-input py-0.5 text-xs w-16 shrink-0"
                    />
                    <input
                      value={sv.state_prompt}
                      onChange={(e) => {
                        const next = (sc.state_variants ?? []).map((x, j) =>
                          j === sidx ? { ...x, state_prompt: e.target.value } : x,
                        );
                        updateScene(idx, { state_variants: next });
                      }}
                      placeholder="光线/天气/陈设变化细节..."
                      className="ui-input py-0.5 text-xs flex-1"
                    />
                    <button
                      type="button"
                      onClick={() =>
                        updateScene(idx, {
                          state_variants: (sc.state_variants ?? []).filter((_, j) => j !== sidx),
                        })
                      }
                      className="ui-btn ui-btn--ghost p-1"
                      title="移除此场景变化"
                    >
                      <Trash2 className="w-3 h-3 text-[var(--studio-danger)]" />
                    </button>
                  </div>
                ))}
              </div>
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
                    name: "新道具",
                    is_weapon: false,
                    owner_name: "",
                    neutral_gray_808080_required: true,
                    scale_cm_note: "长约 18cm，单手可握",
                    image_generation_prompt: "1:1 道具设定图，#808080 中性灰背景...",
                    aspect_ratio: "1:1",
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
                {pr.neutral_gray_808080_required && (
                  <span className="neutral-gray-swatch">#808080</span>
                )}
                <button
                  type="button"
                  onClick={() =>
                    setPack({ ...pack, prop_sheets: propsList.filter((_, i) => i !== idx) })
                  }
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
                  <span>#808080 中性灰棚拍底</span>
                </label>
                <label className="inline-flex items-center gap-1 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={Boolean(pr.is_weapon)}
                    onChange={(e) => updateProp(idx, { is_weapon: e.target.checked })}
                  />
                  <span>标记为 weapon 武器/法器</span>
                </label>
              </div>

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

              <textarea
                rows={3}
                value={pr.image_generation_prompt}
                onChange={(e) => updateProp(idx, { image_generation_prompt: e.target.value })}
                className="ui-textarea text-xs"
              />
            </div>
          ))}
        </div>
      </section>
    </div>
  );
};
