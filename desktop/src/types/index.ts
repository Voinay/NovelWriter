/**
 * index.ts —— 全局领域类型聚合入口。
 */

export * from "./ipc";
export * from "./novel";
export * from "./drama";
export * from "./audiobook";

/** 独立创作工作台六大平级导航分区。 */
export type StudioStage = "setup" | "novel" | "script" | "assets" | "audiobook" | "export";

/** 界面外观主题（宣纸墨蓝浅色 / 子夜玄墨深色）。 */
export type ThemeMode = "light" | "dark";

/** 软件界面显示语言（仅切换界面为中文或 English，不影响作品本身的多国创作语言）。 */
export type UILanguage = "zh" | "en";
