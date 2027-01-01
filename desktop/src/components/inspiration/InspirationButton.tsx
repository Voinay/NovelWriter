/** Local inspiration entry. Load gallery data and illustrations only when requested. */
import { lazy, Suspense, useState } from "react";
import { Compass } from "lucide-react";
import { useI18n } from "../../i18n";

const InspirationDialog = lazy(() => import("./InspirationDialog"));

export type InspirationProps = {
  target: "spark" | "ip_story" | "import";
  value: string;
  otherInput?: string;
  disabled: boolean;
  goal?: import("../../types/adaptation").AdaptationGoal;
  profile?: import("../../types").CreationProfile;
  onUse: (text: string, goal?: import("../../types/adaptation").AdaptationGoal) => void;
};

export function InspirationButton(props: InspirationProps) {
  const { t } = useI18n();
  const [opened, open] = useState(false);
  return <>
    <button type="button" className="ui-btn ui-btn--sm" disabled={props.disabled} onClick={() => open(true)} aria-haspopup="dialog">
      <Compass size={15} />{t("灵感广场","Inspiration")}
    </button>
    {opened && <Suspense fallback={<span role="status">{t("加载中…","Loading…")}</span>}>
      <InspirationDialog {...props} close={() => open(false)} />
    </Suspense>}
  </>;
}
