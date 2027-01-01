/** Read-only comparison of curated scripts and shots. Only the selected technique may be borrowed. */
import { useState } from "react";
import { Feather } from "lucide-react";
import { useI18n } from "../../i18n";
import type { InspirationCard } from "./catalog";

type Props = { card: InspirationCard; borrow: (cue: string, goal: InspirationCard["versions"][number]["goal"]) => void };

export function ExampleReader({ card, borrow }: Props) {
  const { t, isEn } = useI18n();
  const [index, select] = useState(0);
  const version = card.versions[index];
  return <section className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.65fr)]">
    <div>
      <img src={card.art} alt="" className="rounded-lg w-full" />
      <h2 className="serif-heading text-xl mt-4 font-bold">{card.title}</h2>
      <p className="my-2 text-xs text-[var(--studio-text-secondary)]">{t("原文 · 精选样稿","Source · Chinese example")}</p>
      <p className="text-sm leading-7 whitespace-pre-line">{card.source}</p>
    </div>
    <div className="space-y-4">
      <div className="flex gap-2 flex-wrap">
        {card.versions.map(({name}, i) => <button type="button" key={name} aria-pressed={index === i}
          onClick={() => select(i)} className={index === i ? "ui-btn ui-btn--primary" : "ui-btn"}>{name}</button>)}
      </div>
      <div className="bg-[var(--studio-accent-soft)] rounded-lg p-3 space-y-2">
        <p className="text-sm leading-relaxed">{version.cue}</p>
        <button type="button" className="ui-btn ui-btn--sm" onClick={() => borrow(version.cue, version.goal)}>
          <Feather size={14} />{t("只借写法，写自己的","Borrow the technique")}
        </button>
      </div>
      <p className="text-xs text-[var(--studio-text-secondary)]">
        {t("剧本与分镜示例","Script & shot examples")} · {version.beats.reduce((n, beat) => n + beat.seconds, 0)}s
        {isEn && " · Original Chinese text"}
      </p>
      {version.beats.map(({script,seconds,image,sound},i) => <div key={i} className="grid grid-cols-[2rem_1fr] border-t border-[var(--studio-border)] pt-3 gap-2">
        <span className="text-xs font-mono text-[var(--studio-accent)] pt-1">{seconds}s</span>
        <div className="space-y-1.5">
          <p className="text-sm leading-relaxed">{script}</p>
          <p className="text-xs leading-relaxed text-[var(--studio-text-secondary)]">{t("画面","Picture")} · {image}</p>
          <p className="text-xs leading-relaxed text-[var(--studio-text-secondary)]">{t("声音","Sound")} · {sound}</p>
        </div>
      </div>)}
    </div>
  </section>;
}
