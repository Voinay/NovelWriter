/**
 * pretextLayout.ts —— `@chenglou/pretext` 零回流文本测高、精准断行与 Canvas 绘制封装。
 *
 * 维护有界 LRU `PreparedText` 缓存，避免在虚拟滚动、窗口缩放或逐字编辑热路径中重复分段测宽。
 */

import {
  layout,
  layoutWithLines,
  prepare,
  prepareWithSegments,
  type PreparedText,
  type PreparedTextWithSegments,
} from "@chenglou/pretext";

const MAX_CACHE_SIZE = 1600;
const preparedCache = new Map<string, PreparedText>();
const segmentedCache = new Map<string, PreparedTextWithSegments>();

let fontsReadySubscribed = false;
const fontReadyListeners = new Set<() => void>();

/** 订阅浏览器字体加载完成事件（字体就绪后清理测量缓存并通知组件刷新）。 */
export function subscribeFontsReady(listener: () => void): () => void {
  fontReadyListeners.add(listener);
  if (!fontsReadySubscribed && typeof document !== "undefined" && document.fonts?.ready) {
    fontsReadySubscribed = true;
    void document.fonts.ready.then(() => {
      preparedCache.clear();
      segmentedCache.clear();
      fontReadyListeners.forEach((fn) => fn());
    });
  }
  return () => {
    fontReadyListeners.delete(listener);
  };
}

function getPrepared(text: string, font: string, whiteSpace: "normal" | "pre-wrap"): PreparedText {
  const key = `${whiteSpace}\0${font}\0${text}`;
  const hit = preparedCache.get(key);
  if (hit) return hit;
  if (preparedCache.size >= MAX_CACHE_SIZE) {
    const firstKey = preparedCache.keys().next().value;
    if (firstKey !== undefined) preparedCache.delete(firstKey);
  }
  const handle = prepare(text, font, { whiteSpace });
  preparedCache.set(key, handle);
  return handle;
}

function getPreparedWithSegments(
  text: string,
  font: string,
  whiteSpace: "normal" | "pre-wrap",
): PreparedTextWithSegments {
  const key = `${whiteSpace}\0${font}\0${text}`;
  const hit = segmentedCache.get(key);
  if (hit) return hit;
  if (segmentedCache.size >= 400) {
    const firstKey = segmentedCache.keys().next().value;
    if (firstKey !== undefined) segmentedCache.delete(firstKey);
  }
  const handle = prepareWithSegments(text, font, { whiteSpace });
  segmentedCache.set(key, handle);
  return handle;
}

/** 0.01ms 纯算术预测多行文本高度与行数（零 DOM 回流，兼容中/英/日/韩混排与空尾行）。 */
export function measureTextHeight(
  text: string,
  font: string,
  maxWidth: number,
  lineHeight: number,
  whiteSpace: "normal" | "pre-wrap" = "pre-wrap",
): { height: number; lineCount: number } {
  const safeWidth = Math.max(40, maxWidth);
  const safeLineHeight = Math.max(12, lineHeight);
  if (!text) return { height: safeLineHeight, lineCount: 1 };
  try {
    const sample = whiteSpace === "pre-wrap" && text.endsWith("\n") ? `${text}\u200b` : text;
    const res = layout(getPrepared(sample, font, whiteSpace), safeWidth, safeLineHeight);
    const lineCount = Math.max(1, res.lineCount);
    return { height: Math.max(safeLineHeight, res.height), lineCount };
  } catch {
    const estLines = Math.max(1, Math.ceil(text.length / Math.max(10, Math.floor(safeWidth / 12))));
    return { height: estLines * safeLineHeight, lineCount: estLines };
  }
}

/** 使用 `prepareWithSegments` + `layoutWithLines` 精确切分每一行字符串（供 Canvas/SVG 排版渲染）。 */
export function measureWrappedLines(
  text: string,
  font: string,
  maxWidth: number,
  lineHeight: number,
  whiteSpace: "normal" | "pre-wrap" = "pre-wrap",
): { height: number; lineCount: number; lines: string[] } {
  const safeWidth = Math.max(40, maxWidth);
  const safeLineHeight = Math.max(12, lineHeight);
  if (!text) return { height: safeLineHeight, lineCount: 1, lines: [""] };
  const res = layoutWithLines(getPreparedWithSegments(text, font, whiteSpace), safeWidth, safeLineHeight);
  return {
    height: Math.max(safeLineHeight, res.height),
    lineCount: Math.max(1, res.lineCount),
    lines: res.lines.map((l) => l.text),
  };
}

/** 在 Canvas 2D 上下文按 Pretext 精准断行绘制多行文本，返回绘制后的底部 Y 坐标。 */
export function drawWrappedPretextOnCanvas(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  maxWidth: number,
  lineHeight: number,
  font: string,
  color: string,
  whiteSpace: "normal" | "pre-wrap" = "pre-wrap",
): number {
  const { lines } = measureWrappedLines(text, font, maxWidth, lineHeight, whiteSpace);
  ctx.save();
  ctx.font = font;
  ctx.fillStyle = color;
  ctx.textBaseline = "top";
  let curY = y;
  for (const ln of lines) {
    ctx.fillText(ln, x, curY);
    curY += lineHeight;
  }
  ctx.restore();
  return curY;
}

export interface ElementFontSpec {
  font: string;
  lineHeight: number;
  horizontalPadding: number;
  verticalChrome: number;
}

/** 一次性读取 DOM 元素的计算字体、行高与内边距（仅在挂载/字号变化时调用，绝不在击键时读布局）。 */
export function readElementFontSpec(el: HTMLElement): ElementFontSpec {
  const cs = window.getComputedStyle(el);
  const fontSize = parseFloat(cs.fontSize) || 12;
  const lineHeightRaw = parseFloat(cs.lineHeight);
  const lineHeight = Number.isFinite(lineHeightRaw) ? lineHeightRaw : Math.round(fontSize * 1.6);
  const fontWeight = cs.fontWeight || "400";
  const fontStyle = cs.fontStyle && cs.fontStyle !== "normal" ? `${cs.fontStyle} ` : "";
  const fontFamily = cs.fontFamily || "sans-serif";
  const padX = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0)
    + (parseFloat(cs.borderLeftWidth) || 0) + (parseFloat(cs.borderRightWidth) || 0);
  const padY = (parseFloat(cs.paddingTop) || 0) + (parseFloat(cs.paddingBottom) || 0)
    + (parseFloat(cs.borderTopWidth) || 0) + (parseFloat(cs.borderBottomWidth) || 0);
  return {
    font: `${fontStyle}${fontWeight} ${fontSize}px ${fontFamily}`,
    lineHeight,
    horizontalPadding: padX,
    verticalChrome: padY,
  };
}
