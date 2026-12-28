/**
 * CharacterSheetEditor.tsx —— 角色 `4:5` 五宫格定妆与换装可编辑面板。
 *
 * 支持修改外貌骨相、默认常服、器物/非人角色开关（`is_object_speaker`）、换装子卡与完整生图提示词。
 */

import { CollectButton } from "../fitting/CollectButton";
import React, { useEffect, useState } from "react";

import { Copy, Link2, Plus, Save, Trash2, X } from "lucide-react";

import { saveStyledAssets } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";
import { PretextTextArea } from "../ui/PretextTextArea";

import type { CharacterSheet, StyledAssetsPack } from "../../types";

export const CharacterSheetEditor: React.FC = () => {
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

  const list = pack.character_sheets ?? [];
  const scenes = pack.scene_sheets ?? [];
  const propsList = pack.prop_sheets ?? [];
  const propMap = new Map(propsList.map((p) => [p.asset_id, p]));
  const absentSet = new Set(activeDetail.syncStatus?.absentCharacterNames ?? []);

  const updateChar = (idx: number, patch: Partial<CharacterSheet>) => {
    const next = list.map((item, i) => (i === idx ? { ...item, ...patch } : item));
    setPack({ ...pack, character_sheets: next });
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data, timestamp } = await saveStyledAssets(activeDetail.overview.slug, pack);
      applyUpdatedDetail(data, timestamp);
      pushToast("success", "角色造型与换装设定已保存！");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs text-[var(--studio-text-secondary)]">
          共 {list.length} 名角色 · 支持直接改外貌、常服、器物本体开关及 4:5 五宫格生图词
        </span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() =>
              setPack({
                ...pack,
                character_sheets: [
                  ...list,
                  {
                    asset_id: `char-${String(list.length + 1).padStart(3, "0")}`,
                    name: "新角色",
                    role: "重要配角",
                    is_object_speaker: false,
                    appearance: "五官轮廓清晰，辨识度高",
                    wardrobe_default: "日常实穿常服",
                    aspect_ratio: "4:5",
                    primary_sheet_prompt: "4:5竖版上二下三人物五格设定图...",
                    outfit_variants: [],
                  },
                ],
              })
            }
            className="ui-btn text-xs"
          >
            <Plus className="w-3.5 h-3.5" /> 新增角色卡
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave()}
            className="ui-btn ui-btn--primary text-xs"
          >
            <Save className="w-3.5 h-3.5" />
            <span>{saving ? "保存中..." : "保存角色设定"}</span>
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {list.map((ch, idx) => (
          <div key={ch.asset_id} className="ui-card p-4 space-y-2.5 text-xs">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 flex-1">
                <span className="ui-badge ui-badge--accent font-mono">{ch.asset_id}</span>
                <CollectButton name={ch.name} slug={activeDetail.overview.slug} roleId={ch.asset_id}
                  disabled={!activeDetail.styledAssets.character_sheets.some(s => s.asset_id === ch.asset_id && s.name === ch.name)}/>
                {absentSet.has(ch.name) && (
                  <span className="ui-badge text-[10px]" title="该角色在当前全书正文中暂未出场（已删戏或待后续登场），绝不自动删除，可按需手动移除">
                    未在正文出场
                  </span>
                )}
                <input
                  value={ch.name}
                  onChange={(e) => updateChar(idx, { name: e.target.value })}
                  className="ui-input py-1 text-xs font-bold w-36"
                />
                <label className="inline-flex items-center gap-1 cursor-pointer text-[var(--studio-text-secondary)]">
                  <input
                    type="checkbox"
                    checked={Boolean(ch.is_object_speaker)}
                    onChange={(e) =>
                      updateChar(idx, {
                        is_object_speaker: e.target.checked,
                        anchored_scene_id: e.target.checked ? ch.anchored_scene_id : "",
                      })
                    }
                  />
                  <span>非人/器物本体</span>
                </label>
              </div>

              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => {
                    void navigator.clipboard.writeText(ch.primary_sheet_prompt);
                    pushToast("success", `已复制「${ch.name}」定妆词`);
                  }}
                  className="ui-btn py-1 px-2 text-xs"
                >
                  <Copy className="w-3 h-3" /> 复制
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setPack({
                      ...pack,
                      character_sheets: list.filter((_, i) => i !== idx),
                    })
                  }
                  className="ui-btn ui-btn--ghost p-1"
                >
                  <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                </button>
              </div>
            </div>

            {ch.is_object_speaker && scenes.length > 0 && (
              <div className="flex flex-wrap items-center gap-2 rounded bg-[var(--studio-elevated)] px-2.5 py-1.5">
                <span className="font-semibold text-[var(--studio-text-secondary)]">
                  固定锚定场景（导出该场景母版时自动 @ 本器物）：
                </span>
                <select
                  value={ch.anchored_scene_id ?? ""}
                  onChange={(e) => updateChar(idx, { anchored_scene_id: e.target.value })}
                  className="ui-select py-0.5 text-xs flex-1 min-w-[160px]"
                >
                  <option value="">不锚定（随剧情自由出场）</option>
                  {scenes.map((sc) => (
                    <option key={sc.asset_id} value={sc.asset_id}>
                      {sc.asset_id} · {sc.name}
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div>
              <label className="block font-semibold mb-1 text-[var(--studio-text-secondary)]">
                默认锁定常服锚点 (`wardrobe_default`)
              </label>
              <input
                value={ch.wardrobe_default ?? ""}
                onChange={(e) => updateChar(idx, { wardrobe_default: e.target.value })}
                className="ui-input text-xs"
              />
            </div>

            <div>
              <label className="block font-semibold mb-1 text-[var(--studio-text-secondary)]">
                4:5 定妆生图完整提示词（可直接修改）
              </label>
              <PretextTextArea
                minRows={3}
                maxRows={14}
                value={ch.primary_sheet_prompt}
                onChange={(e) => updateChar(idx, { primary_sheet_prompt: e.target.value })}
                className="ui-textarea text-xs leading-relaxed"
              />
            </div>

            <div className="pt-2 border-t border-[var(--studio-border)] space-y-2">
              <div className="flex items-center justify-between gap-2">
                <span className="font-semibold text-[var(--studio-text-secondary)]">
                  同人物多服装变体 ({ch.outfit_variants?.length ?? 0}) · 共享同脸同音色
                </span>
                <button
                  type="button"
                  onClick={() =>
                    updateChar(idx, {
                      outfit_variants: [
                        ...(ch.outfit_variants ?? []),
                        { variant_name: "新服装造型", outfit_prompt: "保持脸型与发型一致，更换服装描述..." },
                      ],
                    })
                  }
                  className="ui-btn py-0.5 px-2 text-[11px]"
                >
                  <Plus className="w-3 h-3" /> 新增换装
                </button>
              </div>
              {(ch.outfit_variants ?? []).map((ov, oidx) => {
                const vName = ov.variant_name ?? ov.label ?? "";
                const vPrompt = ov.outfit_prompt ?? ov.wardrobe_desc ?? "";
                const refIds = (ov.referenced_prop_ids ?? []).filter((id) => propMap.has(id));
                const addableProps = propsList.filter((p) => !refIds.includes(p.asset_id));
                const patchVariant = (patch: Partial<NonNullable<CharacterSheet["outfit_variants"]>[number]>) => {
                  const next = (ch.outfit_variants ?? []).map((x, j) =>
                    j === oidx ? { ...x, variant_name: vName, outfit_prompt: vPrompt, ...patch } : x,
                  );
                  updateChar(idx, { outfit_variants: next });
                };
                return (
                  <div key={oidx} className="bg-[var(--studio-elevated)] p-2 rounded space-y-1.5">
                    <div className="flex items-start gap-1.5">
                      <input
                        value={vName}
                        onChange={(e) => patchVariant({ variant_name: e.target.value })}
                        placeholder="服装名（如雨夜外套）"
                        className="ui-input py-1 text-xs w-28 shrink-0"
                      />
                      <input
                        value={vPrompt}
                        onChange={(e) => patchVariant({ outfit_prompt: e.target.value })}
                        placeholder="颜色、材质、款式等服装细节..."
                        className="ui-input py-1 text-xs flex-1"
                      />
                      <button
                        type="button"
                        onClick={() =>
                          updateChar(idx, {
                            outfit_variants: (ch.outfit_variants ?? []).filter((_, j) => j !== oidx),
                          })
                        }
                        className="ui-btn ui-btn--ghost p-1"
                        title="移除此换装"
                      >
                        <Trash2 className="w-3 h-3 text-[var(--studio-danger)]" />
                      </button>
                    </div>
                    {propsList.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5 text-[10.5px] pl-0.5">
                        <span
                          className="inline-flex items-center gap-1 text-[var(--studio-text-muted)]"
                          title="仅显式勾选的道具会在 4:5 换装设定图中附加 @ 参考图；留空则仅引用角色母图"
                        >
                          <Link2 className="w-3 h-3" />
                          <span>按需附加物品：</span>
                        </span>
                        {refIds.map((pid) => {
                          const pr = propMap.get(pid);
                          if (!pr) return null;
                          return (
                            <span
                              key={pid}
                              className="inline-flex items-center gap-1 rounded-full bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] px-2 py-0.5 font-medium"
                            >
                              <span>@{pr.name}</span>
                              <button
                                type="button"
                                onClick={() =>
                                  patchVariant({ referenced_prop_ids: refIds.filter((id) => id !== pid) })
                                }
                                title={`取消关联「${pr.name}」`}
                                className="hover:opacity-70"
                              >
                                <X className="w-2.5 h-2.5" />
                              </button>
                            </span>
                          );
                        })}
                        {refIds.length < 4 && addableProps.length > 0 && (
                          <select
                            value=""
                            onChange={(e) => {
                              const pid = e.target.value;
                              if (!pid) return;
                              patchVariant({ referenced_prop_ids: [...refIds, pid] });
                            }}
                            className="ui-select py-0 px-1.5 text-[10.5px] max-w-[165px]"
                          >
                            <option value="">+ 关联穿戴/手持物品...</option>
                            {addableProps.map((pr) => (
                              <option key={pr.asset_id} value={pr.asset_id}>
                                {pr.name}（{pr.asset_id}）
                              </option>
                            ))}
                          </select>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};
