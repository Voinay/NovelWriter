/**
 * SidebarIpFilter.tsx —— 书架顶部极轻量 IP 归组筛选胶囊（无 IP 关联项目时自动隐藏，零打扰）。
 */

import React from "react";

import type { ProjectOverview } from "../types";

interface SidebarIpFilterProps {
  projects: ProjectOverview[];
  activeIpFilter: string;
  onChange: (ipId: string) => void;
}

export const SidebarIpFilter: React.FC<SidebarIpFilterProps> = ({
  projects,
  activeIpFilter,
  onChange,
}) => {
  const ipMap = new Map<string, { name: string; count: number }>();
  for (const p of projects) {
    if (!p.ipId) continue;
    const prev = ipMap.get(p.ipId);
    ipMap.set(p.ipId, {
      name: prev?.name || p.ipName || p.ipId,
      count: (prev?.count ?? 0) + 1,
    });
  }
  if (ipMap.size === 0) return null;

  return (
    <div className="flex flex-wrap gap-1">
      <button
        type="button"
        onClick={() => onChange("")}
        className={`px-2 py-0.5 rounded text-[11px] border ${
          activeIpFilter === ""
            ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] font-semibold"
            : "border-[var(--studio-border)] text-[var(--studio-text-muted)]"
        }`}
      >
        全部 ({projects.length})
      </button>
      {[...ipMap.entries()].map(([id, info]) => (
        <button
          key={id}
          type="button"
          onClick={() => onChange(activeIpFilter === id ? "" : id)}
          className={`px-2 py-0.5 rounded text-[11px] border truncate max-w-[140px] ${
            activeIpFilter === id
              ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)] font-semibold"
              : "border-[var(--studio-border)] text-[var(--studio-text-muted)]"
          }`}
          title={info.name}
        >
          {info.name} ({info.count})
        </button>
      ))}
    </div>
  );
};
