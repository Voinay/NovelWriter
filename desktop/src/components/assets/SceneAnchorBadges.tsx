/**
 * SceneAnchorBadges.tsx —— 场景卡内「本场景已绑定固定资产」可视化展示与快捷增删控件。
 *
 * 直观展示当前场景绑定了哪些固定器物角色或大件布景道具（导出场景母版时自动 @ 复用定妆图），
 * 并支持在场景卡内一键解绑或新增绑定（单场景上限 4 个以防生图串图）。
 */

import React from "react";

import { Link2, X } from "lucide-react";

import type { CharacterSheet, PropSheet, SceneSheet } from "../../types";

const MAX_SCENE_ANCHORS = 4;

interface SceneAnchorBadgesProps {
  sceneId: string;
  allScenes?: SceneSheet[];
  parentSceneId?: string;
  parentSceneRelation?: string;
  characters: CharacterSheet[];
  propsList: PropSheet[];
  onChangeParentScene?: (parentId: string, relation: "sub_area" | "adjacent") => void;
  onBindCharacter: (assetId: string, sceneId: string) => void;
  onBindProp: (assetId: string, sceneId: string) => void;
}

function wouldCreateCycle(allScenes: SceneSheet[], selfId: string, candidateParentId: string): boolean {
  let cur: string | undefined = candidateParentId;
  const seen = new Set<string>([selfId]);
  while (cur) {
    if (seen.has(cur)) return true;
    seen.add(cur);
    cur = allScenes.find((s) => s.asset_id === cur)?.parent_scene_id;
  }
  return false;
}

export const SceneAnchorBadges: React.FC<SceneAnchorBadgesProps> = ({
  sceneId,
  allScenes = [],
  parentSceneId = "",
  parentSceneRelation = "adjacent",
  characters,
  propsList,
  onChangeParentScene,
  onBindCharacter,
  onBindProp,
}) => {
  const hasParent = Boolean(parentSceneId && allScenes.some((s) => s.asset_id === parentSceneId));
  const fixtureQuota = hasParent ? MAX_SCENE_ANCHORS - 1 : MAX_SCENE_ANCHORS;
  const parentCandidates = allScenes.filter(
    (s) => s.asset_id !== sceneId && !wouldCreateCycle(allScenes, sceneId, s.asset_id),
  );
  const relValue: "sub_area" | "adjacent" = parentSceneRelation === "sub_area" ? "sub_area" : "adjacent";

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
    totalBound < fixtureQuota && (availableChars.length > 0 || availableProps.length > 0);

  return (
    <div className="rounded-md border border-[var(--studio-border)] bg-[var(--studio-elevated)] px-2.5 py-2 space-y-2">
      {onChangeParentScene && allScenes.length > 1 && (
        <div className="flex flex-wrap items-center gap-1.5 pb-1.5 border-b border-[var(--studio-border)] text-[11px]">
          <span className="font-semibold text-[var(--studio-text-secondary)] shrink-0">母场景参考:</span>
          <select
            value={hasParent ? parentSceneId : ""}
            onChange={(e) => onChangeParentScene(e.target.value, relValue)}
            className="ui-select py-0.5 px-2 text-[11px] flex-1 min-w-[140px]"
            title="指定本场景归属或相邻的母场景，生图时自动参考母场景墙地材质与色温"
          >
            <option value="">独立顶层主场景（无母图）</option>
            {parentCandidates.map((s) => (
              <option key={s.asset_id} value={s.asset_id}>
                {s.name}（{s.asset_id}）
              </option>
            ))}
          </select>
          {hasParent && (
            <select
              value={relValue}
              onChange={(e) =>
                onChangeParentScene(parentSceneId, e.target.value === "sub_area" ? "sub_area" : "adjacent")
              }
              className="ui-select py-0.5 px-2 text-[11px] w-36 shrink-0"
              title="局部子机位继承建筑结构与材质；同屋相邻只继承年代材质色温不搬家具"
            >
              <option value="sub_area">局部子机位</option>
              <option value="adjacent">同屋相邻房间</option>
            </select>
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <span className="inline-flex items-center gap-1 font-semibold text-[var(--studio-text-primary)]">
          <Link2 className="w-3 h-3 text-[var(--studio-accent)]" />
          <span>场景已绑定器物（{Math.min(totalBound, fixtureQuota)}/{fixtureQuota}）</span>
        </span>
        <span className="text-[10px] text-[var(--studio-text-muted)]">
          {totalBound > 0 || hasParent ? "生成本场景母版时自动 @ 复用定妆图" : "纯空场 · 未绑定母场景或固定家具"}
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
