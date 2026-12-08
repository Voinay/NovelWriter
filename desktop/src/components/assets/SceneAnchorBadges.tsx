/**
 * SceneAnchorBadges.tsx —— 场景卡内「本场景已绑定固定资产」可视化展示与快捷增删控件。
 *
 * 直观展示当前场景绑定了哪些固定器物角色或大件布景道具（导出场景母版时自动 @ 复用定妆图），
 * 并支持在场景卡内一键解绑或新增绑定（单场景上限 4 个以防生图串图）。
 */

import React from "react";

import { Link2, X } from "lucide-react";

import type { CharacterSheet, PropSheet } from "../../types";

const MAX_SCENE_ANCHORS = 4;

interface SceneAnchorBadgesProps {
  sceneId: string;
  characters: CharacterSheet[];
  propsList: PropSheet[];
  onBindCharacter: (assetId: string, sceneId: string) => void;
  onBindProp: (assetId: string, sceneId: string) => void;
}

export const SceneAnchorBadges: React.FC<SceneAnchorBadgesProps> = ({
  sceneId,
  characters,
  propsList,
  onBindCharacter,
  onBindProp,
}) => {
  const boundChars = characters.filter(
    (c) => c.is_object_speaker && c.anchored_scene_id === sceneId,
  );
  const boundProps = propsList.filter(
    (p) => p.placement === "scene_fixture" && p.anchored_scene_id === sceneId,
  );
  const totalBound = boundChars.length + boundProps.length;

  const availableChars = characters.filter(
    (c) => c.is_object_speaker && c.anchored_scene_id !== sceneId,
  );
  const availableProps = propsList.filter(
    (p) => !(p.placement === "scene_fixture" && p.anchored_scene_id === sceneId),
  );
  const canAddMore =
    totalBound < MAX_SCENE_ANCHORS && (availableChars.length > 0 || availableProps.length > 0);

  return (
    <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] px-2.5 py-2 space-y-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <span className="inline-flex items-center gap-1 font-semibold text-[var(--studio-text-primary)]">
          <Link2 className="w-3 h-3 text-[var(--studio-accent)]" />
          <span>场景已绑定资产（{Math.min(totalBound, MAX_SCENE_ANCHORS)}/{MAX_SCENE_ANCHORS}）</span>
        </span>
        <span className="text-[10px] text-[var(--studio-text-muted)]">
          {totalBound > 0 ? "生成本场景母版时自动 @ 复用定妆图" : "纯空场 · 未绑定固定家具或大件"}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {boundChars.map((ch) => (
          <span
            key={ch.asset_id}
            className="inline-flex items-center gap-1 rounded-full bg-[var(--studio-accent-soft)] text-[var(--studio-accent)] px-2 py-0.5 text-[11px] font-medium"
          >
            <span>器物 · @{ch.name}</span>
            <button
              type="button"
              onClick={() => onBindCharacter(ch.asset_id, "")}
              title={`从本场景解绑「${ch.name}」`}
              className="hover:opacity-70"
            >
              <X className="w-3 h-3" />
            </button>
          </span>
        ))}
        {boundProps.map((pr) => (
          <span
            key={pr.asset_id}
            className="inline-flex items-center gap-1 rounded-full border border-[var(--studio-border-strong)] bg-[var(--studio-surface)] text-[var(--studio-text-primary)] px-2 py-0.5 text-[11px] font-medium"
          >
            <span>大件 · @{pr.name}</span>
            <button
              type="button"
              onClick={() => onBindProp(pr.asset_id, "")}
              title={`从本场景解绑「${pr.name}」`}
              className="hover:opacity-70"
            >
              <X className="w-3 h-3" />
            </button>
          </span>
        ))}
        {canAddMore && (
          <select
            value=""
            onChange={(e) => {
              const raw = e.target.value;
              if (raw.startsWith("char:")) onBindCharacter(raw.slice(5), sceneId);
              if (raw.startsWith("prop:")) onBindProp(raw.slice(5), sceneId);
            }}
            className="ui-select py-0.5 px-2 text-[11px] max-w-[190px]"
          >
            <option value="">+ 绑定固定器物/大件...</option>
            {availableChars.length > 0 && (
              <optgroup label="固定器物角色">
                {availableChars.map((ch) => (
                  <option key={ch.asset_id} value={`char:${ch.asset_id}`}>
                    {ch.name}（{ch.asset_id}）
                  </option>
                ))}
              </optgroup>
            )}
            {availableProps.length > 0 && (
              <optgroup label="道具（绑定后设为固定大件）">
                {availableProps.map((pr) => (
                  <option key={pr.asset_id} value={`prop:${pr.asset_id}`}>
                    {pr.name}（{pr.asset_id}）
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        )}
      </div>
    </div>
  );
};
