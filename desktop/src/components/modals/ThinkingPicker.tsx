/** 模型中心共用的思考档位控件。匹配模型 ID 和协议，代理是否接受参数需由实际请求确认。 */
import React from "react";
import type { ApiProtocol, ThinkingMode } from "../../types/audiobook";
import { THINKING_LABELS, type ThinkingOverride } from "../../types/modelRegistry";
import { thinkingModes } from "./thinkingModes";

interface Props<T extends ThinkingOverride> {
  protocol?: ApiProtocol;
  model: string;
  value: T;
  update: (value: T) => void;
  inherit?: ThinkingMode;
  role?: boolean;
  fallback?: { protocol?: ApiProtocol; model: string };
}

/** 保留旧值直至用户明确更换。职能设置也显示继承值与备用模型的不兼容提示。 */
export function ThinkingPicker<T extends ThinkingOverride>({ protocol, model, value, update, inherit, role, fallback }: Props<T>) {
  const choices: ThinkingOverride[] = thinkingModes(protocol, model);
  const custom = !choices.includes("on");
  const valid = value === "inherit" ? role : choices.includes(value);
  const mismatch = fallback && !["inherit", "auto", "off", "on"].includes(value)
    && !thinkingModes(fallback.protocol, fallback.model).includes(value as ThinkingMode);
  const inherited = inherit ? THINKING_LABELS[inherit] : "";
  return <div className="space-y-1">
    <select className="ui-select py-1 text-xs" aria-label={role ? "职能思考强度" : "模型思考强度"}
      value={value} onChange={e => update(e.target.value as T)}>
      {role && <option value="inherit">跟随模型{inherited ? " · " + inherited : "默认"}</option>}
      {!valid && value !== "inherit" && <option value={value} disabled>原设置 · {THINKING_LABELS[value as ThinkingMode] ?? value}</option>}
      {choices.map(v => <option key={v} value={v}>{THINKING_LABELS[v as ThinkingMode]}</option>)}
    </select>
    {(!valid || (value === "inherit" && inherit && !choices.includes(inherit))) &&
      <p className="text-xs text-[var(--studio-text-muted)]">旧设置不在当前档位内，建议重新选择。</p>}
    {custom && <p className="text-[10.5px] text-[var(--studio-text-muted)]">具体档位以接入源为准。指定强度被拒时不自动降档。</p>}
    {mismatch && <p className="text-xs text-[var(--studio-text-muted)]">备用模型不支持此档，切换时使用备用模型自身设置。</p>}
  </div>;
}
