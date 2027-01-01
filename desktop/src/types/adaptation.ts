/** Stable screen adaptation choices, independent of language, medium, genre or actor. */
export const goals = {
  original: ["沿用小说流程","Original novel workflow"],
  short: ["自由短稿","Short work"],
  story: ["剧情改编","Story"],
  diary: ["日常纪实","Personal account"],
  silent: ["无对白短片","Silent short"],
  experiment: ["科普实验","Experiment"],
  tutorial: ["操作教程","Tutorial"],
  tour: ["实地导览","Guided tour"],
  comparison: ["对比评测","Comparison"],
  ad: ["创意广告","Product ad"],
  event: ["活动预告","Event"],
  brand: ["品牌故事","Brand story"],
} as const;
export type AdaptationGoal = keyof typeof goals;
/** 在灵感广场跨入口带入草稿时，只沿用用户选的具体目的。两处缺省值互不覆盖。 */
export function destinationGoal(raw: AdaptationGoal | undefined, short: boolean): AdaptationGoal {
  if (!raw || raw === "original" || raw === "short") return short ? "short" : "original";
  return raw;
}
export function validGoal(value: unknown): value is AdaptationGoal {
  return typeof value === "string" && Object.hasOwn(goals, value);
}
