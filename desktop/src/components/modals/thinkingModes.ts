/** 模型 ID 与协议到可选强度的映射，规则由 Rust 与桌面共享。 */
import type { ApiProtocol, ThinkingMode } from "../../types/audiobook";
import profiles from "../../thinkingProfiles.json";

const rules = profiles.map(p => ({
  ...p, pattern: new RegExp("^(?:" + p.models + ")(?:-preview)?(?:-[0-9]{4}(?:-?[0-9]{2}-?[0-9]{2})?)?$"),
}));

/** 未知模型保留原有开关，不猜测它支持哪一档。 */
export function thinkingModes(protocol: ApiProtocol | undefined, model: string): ThinkingMode[] {
  const id = model.trim().toLowerCase().split("/").pop() ?? "";
  const rule = rules.find(r => protocol && r.protocols.includes(protocol) && r.pattern.test(id));
  return rule ? ["auto", ...rule.levels as ThinkingMode[]] : ["auto", "off", "on"];
}

/** 新增模型只在支持关闭时沿用关闭设置。 */
export function initialThinking(protocol: ApiProtocol, model: string): ThinkingMode {
  return thinkingModes(protocol, model).includes("off") ? "off" : "auto";
}

