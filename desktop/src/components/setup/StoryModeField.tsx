/** 短篇故事创作档位，仅影响本次直接写稿。调用次数是创作步骤数，不包含网络重试。 */
import { useI18n } from "../../i18n";
import type { LaunchIpStoryInput } from "../../types";

type Mode = NonNullable<LaunchIpStoryInput["creativeMode"]>;
type Props = { value: Mode; change: (value: Mode) => void; disabled: boolean };

export function StoryModeField({ value, change, disabled }: Props) {
  const { t } = useI18n();
  const options = [
    ["quick", t("直接写", "Quick"), t("构思后由一位作者写稿，2 步", "One idea and one writer, 2 steps")],
    ["standard", t("写后试读", "Cold read"), t("独立试读，过关即停，必要时修订或另写一稿，3–6 步", "Stop on acceptance. Revise or try a new idea if needed, 3–6 steps")],
    ["deep", t("双稿比选", "Compare drafts"), t("同一作者写两稿，虚构时一稿参考策划、一稿从原委托出发。匿名择优，可全弃，5 步", "One writer, two drafts. For fiction, one uses a plan and one starts from the brief. Blind review can reject both. 5 steps")],
  ] as const;
  return <fieldset className="space-y-1.5" disabled={disabled}>
    <legend className="text-xs font-semibold">{t("直接成稿方式", "Writing process")}</legend>
    <div className="grid gap-2 sm:grid-cols-3">
      {options.map(([id, name, detail]) => <label key={id} className="ui-card cursor-pointer p-2.5 text-xs">
        <span className="flex items-center gap-1.5 font-semibold">
          <input type="radio" name="story-creation-mode" checked={id === value} onChange={() => change(id)} />{name}
        </span>
        <span className="mt-1 block leading-relaxed text-[var(--studio-muted)]">{detail}</span>
      </label>)}
    </div>
    <p className="text-[11px] text-[var(--studio-muted)]">{t(
      "虚构作品按需匹配写作手法，不额外调用模型。每一步可能计费。试读或比选缺少明确结论时，每次最多补问一次，重试另计。比选未通过时只保留工作记录。活动草稿不调用写作模型。",
      "Fiction can use automatic writing guidance without an extra call. Each step may be billed. Each unclear verdict allows one clarification. Retries are extra. Rejected work stays in drafts. Creating a campaign brief is free.",
    )}</p>
  </fieldset>;
}
