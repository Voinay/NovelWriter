/**
 * PretextTextArea.tsx —— 基于 `@chenglou/pretext` 的零回流自适应高度多行输入框。
 *
 * 彻底替代每次击键强制读写 `scrollHeight` 的传统自动撑高方案：
 * 仅在容器宽度变化时通过 `ResizeObserver` 更新宽度，击键时用纯算术 0.01ms 算出精确高度。
 */

import React, { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";

import {
  measureTextHeight,
  readElementFontSpec,
  subscribeFontsReady,
  type ElementFontSpec,
} from "../../lib/pretextLayout";

export interface PretextTextAreaProps
  extends Omit<React.TextareaHTMLAttributes<HTMLTextAreaElement>, "rows"> {
  value: string;
  minRows?: number;
  maxRows?: number;
}

const FALLBACK_SPEC: ElementFontSpec = {
  font: "400 12px -apple-system, BlinkMacSystemFont, sans-serif",
  lineHeight: 20,
  horizontalPadding: 20,
  verticalChrome: 16,
};

export const PretextTextArea = forwardRef<HTMLTextAreaElement, PretextTextAreaProps>(
  ({ value, minRows = 3, maxRows = 16, style, className = "", ...rest }, forwardedRef) => {
    const innerRef = useRef<HTMLTextAreaElement | null>(null);
    useImperativeHandle(forwardedRef, () => innerRef.current as HTMLTextAreaElement, []);

    const [boxWidth, setBoxWidth] = useState(0);
    const [spec, setSpec] = useState<ElementFontSpec>(FALLBACK_SPEC);
    const [fontTick, setFontTick] = useState(0);

    useEffect(() => subscribeFontsReady(() => setFontTick((v) => v + 1)), []);

    useEffect(() => {
      const el = innerRef.current;
      if (!el) return;
      const syncMetrics = () => {
        setSpec(readElementFontSpec(el));
        setBoxWidth(el.clientWidth || el.getBoundingClientRect().width);
      };
      syncMetrics();
      if (typeof ResizeObserver === "undefined") return;
      const ro = new ResizeObserver((entries) => {
        const w = entries[0]?.contentRect.width;
        if (w && w > 0) setBoxWidth(w);
      });
      ro.observe(el);
      return () => ro.disconnect();
    }, [className, fontTick]);

    const { computedHeight, scrollable } = useMemo(() => {
      void fontTick;
      const minH = Math.ceil(minRows * spec.lineHeight + spec.verticalChrome);
      const maxH = Math.ceil(maxRows * spec.lineHeight + spec.verticalChrome);
      if (boxWidth <= 0) {
        return { computedHeight: minH, scrollable: false };
      }
      // 预留 6px 滚动条/光标防抖余量，确保末尾字符不触发意外提前换行
      const contentWidth = Math.max(48, boxWidth - spec.horizontalPadding - 6);
      const { height } = measureTextHeight(value, spec.font, contentWidth, spec.lineHeight, "pre-wrap");
      const rawH = Math.ceil(height + spec.verticalChrome + 2);
      if (rawH > maxH) {
        return { computedHeight: maxH, scrollable: true };
      }
      return { computedHeight: Math.max(minH, rawH), scrollable: false };
    }, [value, boxWidth, spec, minRows, maxRows, fontTick]);

    return (
      <textarea
        ref={innerRef}
        value={value}
        rows={minRows}
        className={className}
        style={{
          ...style,
          height: `${computedHeight}px`,
          overflowY: scrollable ? "auto" : "hidden",
          resize: "none",
        }}
        {...rest}
      />
    );
  },
);

PretextTextArea.displayName = "PretextTextArea";
