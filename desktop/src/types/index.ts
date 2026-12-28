/**
 * index.ts —— 全局领域类型聚合入口。
 */

export * from "./ipc";
export * from "./novel";
export * from "./drama";
export * from "./audiobook";
export * from "./modelRegistry";
export * from "./music";
export * from "./skills";
export * from "./polish";
export * from "./ipVault";
export * from "./campaign";

/** 独立创作工作台七大平级导航分区（⑥ 为资产定妆总览画布，位于 ⑤ 有声与 ⑦ 导出之间）。 */
export type StudioStage = "setup" | "novel" | "script" | "assets" | "audiobook" | "board" | "export";

/** 界面外观主题（宣纸墨蓝浅色 / 子夜玄墨深色）。 */
export type ThemeMode = "light" | "dark";

/** 软件界面显示语言（仅切换界面为中文或 English，不影响作品本身的多国创作语言）。 */
export type UILanguage = "zh" | "en";
