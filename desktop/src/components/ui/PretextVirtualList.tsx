/**
 * PretextVirtualList.tsx —— 基于 `@chenglou/pretext` 精准预估高度的零跳动虚拟滚动列表。
 *
 * 采用「顶部垫片 + 仅挂载可视窗节点 + 底部垫片」结构：
 * 1. 只渲染当前可视区域及上下缓冲区的少量卡片（200+ 条台词/分镜仅挂 ~12 个 DOM 节点）；
 * 2. 即使卡片内展开下拉菜单或自适应输入框撑高，也不会与下方卡片重叠；
 * 3. `scrollToIndex` 基于前缀偏移直接定位，即便目标项尚未挂载也能一步滚到。
 */

import React, { useEffect, useMemo, useRef, useState } from "react";

import { subscribeFontsReady } from "../../lib/pretextLayout";

export interface VirtualScrollTarget {
  index: number;
  nonce: number;
}

interface PretextVirtualListProps<T> {
  items: T[];
  estimateHeight: (item: T, containerWidth: number) => number;
  getKey: (item: T, index: number) => string | number;
  renderItem: (item: T, index: number) => React.ReactNode;
  gap?: number;
  overscanPx?: number;
  className?: string;
  scrollToTarget?: VirtualScrollTarget | null;
}

function findStartIndex(offsets: number[], targetY: number): number {
  let lo = 0;
  let hi = offsets.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >>> 1;
    if (offsets[mid] <= targetY) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

export function PretextVirtualList<T>({
  items,
  estimateHeight,
  getKey,
  renderItem,
  gap = 8,
  overscanPx = 420,
  className = "",
  scrollToTarget,
}: PretextVirtualListProps<T>): React.ReactElement {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [viewport, setViewport] = useState({ width: 0, height: 520 });
  const [scrollTop, setScrollTop] = useState(0);
  const [fontTick, setFontTick] = useState(0);

  useEffect(() => subscribeFontsReady(() => setFontTick((v) => v + 1)), []);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const sync = () => setViewport({ width: el.clientWidth, height: el.clientHeight || 520 });
    sync();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect) setViewport({ width: rect.width, height: rect.height || 520 });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const layoutData = useMemo(() => {
    void fontTick;
    const width = viewport.width || 720;
    const heights: number[] = new Array(items.length);
    const offsets: number[] = new Array(items.length);
    let cursor = 0;
    for (let i = 0; i < items.length; i += 1) {
      offsets[i] = cursor;
      const h = Math.max(48, Math.ceil(estimateHeight(items[i], width)));
      heights[i] = h;
      cursor += h + (i < items.length - 1 ? gap : 0);
    }
    return { heights, offsets, totalHeight: cursor };
  }, [items, estimateHeight, viewport.width, gap, fontTick]);

  useEffect(() => {
    if (!scrollToTarget || !scrollRef.current) return;
    const idx = Math.max(0, Math.min(items.length - 1, scrollToTarget.index));
    const targetTop = layoutData.offsets[idx] ?? 0;
    const centerOffset = Math.max(0, targetTop - viewport.height * 0.35);
    scrollRef.current.scrollTo({ top: centerOffset, behavior: "smooth" });
  }, [scrollToTarget, items.length, layoutData.offsets, viewport.height]);

  const { startIdx, endIdx, topSpacer, bottomSpacer } = useMemo(() => {
    const n = items.length;
    if (n === 0) return { startIdx: 0, endIdx: -1, topSpacer: 0, bottomSpacer: 0 };
    if (n <= 18) return { startIdx: 0, endIdx: n - 1, topSpacer: 0, bottomSpacer: 0 };

    const minY = Math.max(0, scrollTop - overscanPx);
    const maxY = scrollTop + viewport.height + overscanPx;
    const start = findStartIndex(layoutData.offsets, minY);
    let end = start;
    while (end < n - 1 && layoutData.offsets[end] + layoutData.heights[end] < maxY) {
      end += 1;
    }
    const top = layoutData.offsets[start] ?? 0;
    const renderedBottom = (layoutData.offsets[end] ?? 0) + (layoutData.heights[end] ?? 0);
    const bottom = Math.max(0, layoutData.totalHeight - renderedBottom);
    return { startIdx: start, endIdx: end, topSpacer: top, bottomSpacer: bottom };
  }, [items.length, scrollTop, viewport.height, overscanPx, layoutData]);

  const visibleSlice = endIdx >= startIdx ? items.slice(startIdx, endIdx + 1) : [];

  return (
    <div
      ref={scrollRef}
      onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
      className={className}
    >
      {topSpacer > 0 && <div style={{ height: `${topSpacer}px` }} aria-hidden="true" />}
      <div style={{ display: "flex", flexDirection: "column", gap: `${gap}px` }}>
        {visibleSlice.map((item, localIdx) => {
          const idx = startIdx + localIdx;
          return <React.Fragment key={getKey(item, idx)}>{renderItem(item, idx)}</React.Fragment>;
        })}
      </div>
      {bottomSpacer > 0 && <div style={{ height: `${bottomSpacer}px` }} aria-hidden="true" />}
    </div>
  );
}
