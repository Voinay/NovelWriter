/** 立项写法与后续改编目标。选择时不换模型、不开技能、不触发请求。 */
import { useI18n } from "../../i18n";
import { goals, validGoal, type AdaptationGoal } from "../../types/adaptation";

interface Props {
  value?: AdaptationGoal;
  change: (goal: AdaptationGoal) => void;
  disabled?: boolean;
  explain?: boolean;
  /** 新短稿立项可直接选择写法，小说和既有作品不自动切换。 */
  context?: "short" | "short_script";
}
const descriptions = {
  original: ["保留小说原有的题材、节奏与改编方式。","Keep the existing novel adaptation."],
  short: ["按这次想法选择表达方式，后续剧本和分镜沿用原稿写法。","Follow this idea’s form through the script and storyboard."],
  story: ["保留动机与因果，用观众看到线索的先后控制揭晓。","Shape the reveal through actions, reactions and clues."],
  diary: ["保留亲历细节和原话，区分回忆与推测。","Distinguish experience from hearsay without invented dialogue."],
  silent: ["用动作、物件和反应讲清变化，不添加对白。","Show the change through objects and reactions without dialogue."],
  experiment: ["建立参照，展示变化条件，再让观众看清结果。","Show the setup, the variable and the observable result."],
  tutorial: ["先定位操作对象，跟到反馈，保留原文的必要警示。","Locate the control and follow the action to its result."],
  tour: ["用地标交代转向和抵达，不猜路线。","Show landmarks at turns and on arrival without inventing directions."],
  comparison: ["对齐条件和单位，保持对照画面的尺度。","Compare under consistent conditions and scale."],
  ad: ["把已有卖点拍成可见的效果，按内容决定何时亮相。","Show a supported benefit and choose when to reveal the product."],
  event: ["保留时间、地点和参与方式。未提供的信息需要补充。","Keep dates, location and how to join. Supply missing facts first."],
  brand: ["用真实选择和行动体现品牌价值。","Show values through documented choices and actions."],
} as const;

export function GoalPicker({ value: raw, change, disabled, explain, context }: Props) {
  const value = validGoal(raw) ? raw : context === "short" ? "short" : "original";
  const choices = Object.entries(goals).filter(([key]) =>
    (key !== "short" || context || value === "short") && (key !== "original" || context !== "short" || value === "original"));
  const { t } = useI18n();
  return <div className="flex gap-2 items-center flex-wrap text-xs">
    <label className="inline-flex gap-2 items-center">{context === "short" ? t("这次怎么写","How to write it") : t("改编目标","Adaptation")}
      <select className="ui-select text-xs w-auto" disabled={disabled} value={value}
        onChange={e => { if (validGoal(e.target.value)) change(e.target.value); }}>
        {choices.map(([id, name]) => <option key={id} value={id}>
          {context === "short" && id === "story" ? t("人物与剧情", "Character and story") : t(name[0],name[1])}
        </option>)}
      </select>
    </label>
    {explain && <span className="text-[var(--studio-text-secondary)]">{t(descriptions[value][0], descriptions[value][1])}</span>}
  </div>;
}
