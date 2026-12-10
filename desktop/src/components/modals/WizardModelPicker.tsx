/**
 * WizardModelPicker.tsx —— 向导步骤 6～8：拉取结果多选（标记已添加防重）/ 手填 Model ID → 逐个设参数 → 预览汇总。
 */

import React, { useMemo, useState } from "react";

import { Plus, Search, Trash2 } from "lucide-react";

import type { ApiProtocol, ThinkingMode } from "../../types/audiobook";
import { protocolShortLabel, THINKING_LABELS } from "../../types/modelRegistry";

export interface DraftModel {
  modelId: string;
  alias: string;
  maxTokens: number | null;
  temperature: number | null;
  thinking: ThinkingMode;
}

interface WizardModelPickerProps {
  protocol: ApiProtocol;
  displaySource: string;
  fetchedModels: string[];
  alreadySavedIds: Set<string>;
  drafts: DraftModel[];
  onToggleModel: (modelId: string) => void;
  onAddManualIds: (ids: string[]) => void;
  onUpdateDraft: (modelId: string, patch: Partial<DraftModel>) => void;
}

export const WizardModelPicker: React.FC<WizardModelPickerProps> = ({
  protocol,
  displaySource,
  fetchedModels,
  alreadySavedIds,
  drafts,
  onToggleModel,
  onAddManualIds,
  onUpdateDraft,
}) => {
  const [modelSearch, setModelSearch] = useState("");
  const [manualInput, setManualInput] = useState("");

  const selectedIds = useMemo(() => new Set(drafts.map((d) => d.modelId)), [drafts]);
  const filteredFetched = useMemo(() => {
    const q = modelSearch.trim().toLowerCase();
    return q ? fetchedModels.filter((id) => id.toLowerCase().includes(q)) : fetchedModels;
  }, [fetchedModels, modelSearch]);

  const submitManual = () => {
    const ids = manualInput
      .split(/[\n,，]+/)
      .map((s) => s.trim())
      .filter((id) => Boolean(id) && !alreadySavedIds.has(id));
    if (ids.length === 0) return;
    onAddManualIds(ids);
    setManualInput("");
  };

  return (
    <div className="space-y-3">
      {/* 步骤 6：拉取后多选 或 手填 Model ID */}
      <div className="space-y-2 rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="font-semibold text-[11.5px]">
            6. 选择模型（拉取后可多选）或 手动填入 Model ID（可多选添加）
          </span>
          {alreadySavedIds.size > 0 && (
            <span className="text-[10.5px] text-[var(--studio-text-muted)]">
              该来源已有 {alreadySavedIds.size} 个模型（下方标为「已添加」，可直接补选其他模型）
            </span>
          )}
        </div>

        {fetchedModels.length > 0 ? (
          <div className="space-y-1.5">
            <div className="relative">
              <Search className="w-3.5 h-3.5 absolute left-2 top-1/2 -translate-y-1/2 text-[var(--studio-text-muted)]" />
              <input
                value={modelSearch}
                onChange={(e) => setModelSearch(e.target.value)}
                placeholder={`搜索已拉取的 ${fetchedModels.length} 个模型（勾选即加入待配置列表）...`}
                className="ui-input py-1 pl-7 text-xs"
              />
            </div>
            <div className="max-h-40 overflow-y-auto grid grid-cols-1 sm:grid-cols-2 gap-1 pr-1">
              {filteredFetched.slice(0, 150).map((id) => {
                const alreadySaved = alreadySavedIds.has(id);
                const checked = alreadySaved || selectedIds.has(id);
                return (
                  <label
                    key={id}
                    className={`flex items-center justify-between gap-1.5 px-2 py-1 rounded border text-[11px] font-mono ${
                      alreadySaved
                        ? "border-[var(--studio-border)] bg-[var(--studio-surface)]/50 opacity-65 cursor-default"
                        : checked
                          ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/10 cursor-pointer"
                          : "border-[var(--studio-border)] bg-[var(--studio-surface)] cursor-pointer"
                    }`}
                  >
                    <span className="flex items-center gap-1.5 min-w-0">
                      <input
                        type="checkbox"
                        checked={checked}
                        disabled={alreadySaved}
                        onChange={() => onToggleModel(id)}
                      />
                      <span className="truncate" title={id}>
                        {id}
                      </span>
                    </span>
                    {alreadySaved && <span className="ui-badge text-[9.5px] shrink-0">已添加</span>}
                  </label>
                );
              })}
            </div>
          </div>
        ) : (
          <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
            点上方「拉取模型」后可勾选多个模型；也可以直接在下方手动填入一个或多个 Model ID（逗号分隔）。
          </p>
        )}

        <div className="flex gap-1.5">
          <input
            value={manualInput}
            onChange={(e) => setManualInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                submitManual();
              }
            }}
            placeholder="手动填入 Model ID（支持多个，逗号分隔，如 gpt-5.4, gemini-decision-1）"
            className="ui-input py-1 text-xs font-mono flex-1"
          />
          <button type="button" onClick={submitManual} className="ui-btn py-1 px-2.5 text-[11px] shrink-0">
            <Plus className="w-3 h-3" /> 加入
          </button>
        </div>
      </div>

      {/* 步骤 7：逐个设置参数 */}
      {drafts.length > 0 && (
        <div className="space-y-2">
          <div className="font-semibold text-[11.5px]">7. 为本次新增的 {drafts.length} 个模型分别设置参数</div>
          <div className="space-y-1.5">
            {drafts.map((d) => (
              <div
                key={d.modelId}
                className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-2 space-y-1.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-mono font-semibold text-[11.5px] truncate">{d.modelId}</span>
                  <button
                    type="button"
                    onClick={() => onToggleModel(d.modelId)}
                    className="ui-btn ui-btn--ghost p-1 text-rose-500"
                    title="移出待添加列表"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
                <div className="grid grid-cols-2 md:grid-cols-4 gap-1.5">
                  <input
                    value={d.alias}
                    onChange={(e) => onUpdateDraft(d.modelId, { alias: e.target.value })}
                    placeholder={`别名（默认 ${d.modelId}）`}
                    className="ui-input py-1 text-[11px]"
                  />
                  <input
                    type="number"
                    min={128}
                    step={512}
                    value={d.maxTokens ?? ""}
                    onChange={(e) =>
                      onUpdateDraft(d.modelId, { maxTokens: e.target.value ? Number(e.target.value) : null })
                    }
                    placeholder="Max Tokens（默认）"
                    className="ui-input py-1 text-[11px]"
                  />
                  <input
                    type="number"
                    min={0}
                    max={2}
                    step={0.1}
                    value={d.temperature ?? ""}
                    onChange={(e) =>
                      onUpdateDraft(d.modelId, {
                        temperature: e.target.value !== "" ? Number(e.target.value) : null,
                      })
                    }
                    placeholder="Temp（0~2 默认）"
                    className="ui-input py-1 text-[11px]"
                  />
                  <select
                    value={d.thinking}
                    onChange={(e) => onUpdateDraft(d.modelId, { thinking: e.target.value as ThinkingMode })}
                    className="ui-select py-1 text-[11px]"
                  >
                    <option value="off">思考：关闭</option>
                    <option value="auto">思考：模型默认</option>
                    <option value="on">思考：开启</option>
                  </select>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* 步骤 8：预览确认 */}
      {drafts.length > 0 && (
        <div className="rounded-md bg-[var(--studio-elevated)] border border-[var(--studio-border)] p-2.5 space-y-1.5">
          <div className="font-semibold text-[11.5px]">
            8. 保存前预览（归属：{displaySource} · {protocolShortLabel(protocol)} · 本次新增 {drafts.length} 条）
          </div>
          <div className="flex flex-wrap gap-1.5">
            {drafts.map((d) => (
              <span key={d.modelId} className="ui-badge text-[10.5px]">
                {d.alias.trim() || d.modelId} · Max:{d.maxTokens ?? "默认"} · T:{d.temperature ?? "默认"} ·{" "}
                {THINKING_LABELS[d.thinking]}
              </span>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
