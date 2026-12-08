/**
 * AssetVariantsList.tsx —— 场景变化与道具变化共用的可编辑子卡列表（支持场景变体按需手动关联道具）。
 */

import React from "react";

import { Link2, Plus, Trash2, X } from "lucide-react";

const MAX_VARIANT_PROPS = 4;

export interface VariantPropOption {
  asset_id: string;
  name: string;
}

export interface VariantRowItem {
  variant_name: string;
  tag?: string;
  state_prompt: string;
  referenced_prop_ids?: string[];
}

interface AssetVariantsListProps {
  title: string;
  addLabel: string;
  namePlaceholder: string;
  tagPlaceholder: string;
  promptPlaceholder: string;
  defaultNewItem: VariantRowItem;
  items: VariantRowItem[];
  propOptions?: VariantPropOption[];
  onChange: (next: VariantRowItem[]) => void;
}

export const AssetVariantsList: React.FC<AssetVariantsListProps> = ({
  title,
  addLabel,
  namePlaceholder,
  tagPlaceholder,
  promptPlaceholder,
  defaultNewItem,
  items,
  propOptions,
  onChange,
}) => {
  const propMap = new Map((propOptions ?? []).map((p) => [p.asset_id, p]));

  const updateItem = (idx: number, patch: Partial<VariantRowItem>) => {
    onChange(items.map((x, j) => (j === idx ? { ...x, ...patch } : x)));
  };

  return (
    <div className="pt-2 border-t border-[var(--studio-border)] space-y-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="font-semibold text-[var(--studio-text-secondary)]">
          {title} ({items.length})
        </span>
        <button
          type="button"
          onClick={() => onChange([...items, { ...defaultNewItem }])}
          className="ui-btn py-0.5 px-2 text-[11px]"
        >
          <Plus className="w-3 h-3" /> {addLabel}
        </button>
      </div>
      {items.map((item, idx) => {
        const explicitIds = (item.referenced_prop_ids ?? []).filter((id) => propMap.has(id));
        const addable = (propOptions ?? []).filter((p) => !explicitIds.includes(p.asset_id));

        return (
          <div key={idx} className="bg-[var(--studio-elevated)] p-1.5 rounded space-y-1.5">
            <div className="flex items-center gap-1.5">
              <input
                value={item.variant_name}
                onChange={(e) => updateItem(idx, { variant_name: e.target.value })}
                placeholder={namePlaceholder}
                className="ui-input py-0.5 text-xs w-24 shrink-0"
              />
              <input
                value={item.tag ?? ""}
                onChange={(e) => updateItem(idx, { tag: e.target.value })}
                placeholder={tagPlaceholder}
                className="ui-input py-0.5 text-xs w-20 shrink-0"
              />
              <input
                value={item.state_prompt}
                onChange={(e) => updateItem(idx, { state_prompt: e.target.value })}
                placeholder={promptPlaceholder}
                className="ui-input py-0.5 text-xs flex-1"
              />
              <button
                type="button"
                onClick={() => onChange(items.filter((_, j) => j !== idx))}
                className="ui-btn ui-btn--ghost p-1"
                title="移除此变化"
              >
                <Trash2 className="w-3 h-3 text-[var(--studio-danger)]" />
              </button>
            </div>
            {propOptions && propOptions.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5 text-[10.5px] pl-0.5">
                <span
                  className="inline-flex items-center gap-1 text-[var(--studio-text-muted)]"
                  title="仅显式勾选的道具会在 2×2 同景变化中附加 @ 参考图；留空则仅引用母场景，画面最纯净"
                >
                  <Link2 className="w-3 h-3" />
                  <span>按需附加道具：</span>
                </span>
                {explicitIds.map((pid) => {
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
                          updateItem(idx, {
                            referenced_prop_ids: explicitIds.filter((id) => id !== pid),
                          })
                        }
                        title={`取消关联「${pr.name}」`}
                        className="hover:opacity-70"
                      >
                        <X className="w-2.5 h-2.5" />
                      </button>
                    </span>
                  );
                })}
                {explicitIds.length < MAX_VARIANT_PROPS && addable.length > 0 && (
                  <select
                    value=""
                    onChange={(e) => {
                      const pid = e.target.value;
                      if (!pid) return;
                      updateItem(idx, { referenced_prop_ids: [...explicitIds, pid] });
                    }}
                    className="ui-select py-0 px-1.5 text-[10.5px] max-w-[155px]"
                  >
                    <option value="">+ 关联道具（可选）...</option>
                    {addable.map((pr) => (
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
  );
};
