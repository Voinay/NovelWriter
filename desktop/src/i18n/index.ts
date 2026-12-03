/**
 * i18n/index.ts —— 轻量强类型「中文 ⇄ English」双语界面翻译与出海语种徽章工具。
 *
 * 严格遵循 Zustand 精确 selector 规范：
 * - `uiLang` 仅切换软件界面显示（中文 / English），方便创作者日常阅读与操作；
 * - 作品本身的创作语言（`contentLanguage`：中/繁/英/日/韩/西/德）在立项室与设定抽屉独立配置。
 */

import { useCallback } from "react";

import { useStudioStore } from "../store/useStudioStore";

const GENRE_EN_MAP: Record<string, string> = {
  auto: "✨ Auto Smart-Match (Recommended)",
  street_suspense_comedy: "Urban Slices · Suspense Comedy",
  urban_counterattack: "Modern Underdog · Corporate Drama",
  crime_psychology: "Crime Detective · Psychological Thriller",
  ancient_court: "Historical Court · Political Intrigue",
  realistic_era: "Period Drama · Family & Emotion",
  eastern_xuanhuan: "Eastern Fantasy · Xianxia",
  western_fantasy: "Western Fantasy · Epic Magic",
  scifi_mecha: "Sci-Fi Wasteland · Mecha",
  rule_weird: "Rule Horror · Eldritch Beasts",
  urban_folklore: "Urban Folklore · Sentient Relics",
  superpower_action: "High-Octane Superpower Action",
};

const CONTENT_LANG_SHORT_MAP: Record<string, { zh: string; en: string }> = {
  "zh-CN": { zh: "简中", en: "ZH-CN" },
  "zh-TW": { zh: "繁中", en: "ZH-TW" },
  en: { zh: "英语出海", en: "EN" },
  ja: { zh: "日语出海", en: "JA" },
  ko: { zh: "韩语出海", en: "KO" },
  es: { zh: "西语出海", en: "ES" },
  de: { zh: "德语出海", en: "DE" },
};

export function isWordCountedLang(code?: string | null): boolean {
  const c = (code ?? "zh-CN").trim().toLowerCase();
  return c === "en" || c === "es" || c === "de" || c === "fr" || c === "pt";
}

export function useI18n() {
  const uiLang = useStudioStore((s) => s.uiLang);
  const toggleUiLang = useStudioStore((s) => s.toggleUiLang);
  const isEn = uiLang === "en";

  const t = useCallback((zh: string, en: string): string => (isEn ? en : zh), [isEn]);

  const genreDisplay = useCallback(
    (genreId: string, fallbackZh: string): string => {
      if (!isEn) return fallbackZh;
      return GENRE_EN_MAP[genreId] ?? fallbackZh;
    },
    [isEn],
  );

  const contentLangBadge = useCallback(
    (code?: string | null): string => {
      const key = code && CONTENT_LANG_SHORT_MAP[code] ? code : "zh-CN";
      const entry = CONTENT_LANG_SHORT_MAP[key] ?? { zh: code ?? "简中", en: (code ?? "ZH").toUpperCase() };
      return isEn ? entry.en : entry.zh;
    },
    [isEn],
  );

  return { uiLang, isEn, toggleUiLang, t, genreDisplay, contentLangBadge };
}
