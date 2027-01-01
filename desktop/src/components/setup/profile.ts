/** Default for a new work. No adaptation override until the author chooses one. */
import type { CreationProfile } from "../../types";
export const DEFAULT_PROFILE: CreationProfile = {
  genreId: "auto",
  genreLabel: "✨ 智能匹配（推荐）",
  orientation: "human_novel",
  perspective: "third",
  targetChapterWords: 3000,
  pacingDensity: "balanced",
  humorWeight: "witty",
  sceneConvergence: true,
  contentLanguage: "zh-CN",
};
