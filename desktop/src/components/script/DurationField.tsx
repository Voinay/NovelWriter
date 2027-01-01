/** 立项与转制共用的时长输入。留空自动，旧稿保留软目标。 */
import { useI18n } from "../../i18n";
import type { CutLength } from "../../types/cutLength";

interface Props {
  value?: CutLength;
  change: (value?: CutLength) => void;
  disabled?: boolean;
  single?: boolean;
}

export function DurationField({value, change, disabled, single}: Props) {
  const { t } = useI18n();
  const seconds = value?.seconds || 0;
  const mode = seconds ? value!.mode : "ceiling";
  const duration = seconds >= 60 ? Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0") : "";
  return <div className="flex flex-wrap items-center gap-2 text-xs">
    <label className="flex items-center gap-2">
      {single ? t("成片时长", "Runtime") : t("每集成片时长", "Runtime per episode")}
      <input type="text" inputMode="numeric" className="ui-input w-24 py-1 text-xs"
        disabled={disabled} placeholder={t("自动安排", "Auto")} value={seconds || ""}
        onChange={e => {
          const next = e.target.value.trim();
          if (!/^\d*$/.test(next) || Number(next) > 4294967295) return;
          change(Number(next) ? { seconds: Number(next), mode } : undefined);
        }} />
      {t("秒", "s")}
    </label>
    {seconds > 0 && <>
      <select aria-label={t("时长要求", "Timing rule")} className="ui-select py-1 text-xs" disabled={disabled} value={mode}
        onChange={e => change({seconds, mode: e.target.value as CutLength["mode"]})}>
        <option value="ceiling">{t("以内", "At most")}</option>
        <option value="exact">{t("正好", "Exactly")}</option>
        <option value="reference">{t("仅作参考", "Approximate")}</option>
      </select>
      {duration && <span className="tabular-nums">{duration}</span>}
      <button type="button" className="ui-btn text-xs py-1" disabled={disabled} onClick={() => change()}>{t("恢复自动", "Reset to auto")}</button>
    </>}
  </div>;
}
