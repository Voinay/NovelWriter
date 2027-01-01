/** Optional inspiration browser for setup. Creating a project or replacing input always requires explicit action. */
import { useEffect, useRef, useState } from "react";
import { ArrowLeft, BookOpen, PenLine, Trash2, X } from "lucide-react";
import { useI18n } from "../../i18n";
import { inspirationCatalog, type InspirationCard } from "./catalog";
import { readNotes, removeNote, saveNote, type Note } from "./drafts";
import { ExampleReader } from "./ExampleReader";

import { GoalPicker } from "./GoalPicker";
import { SingleText } from "./SingleText";
import { destinationGoal, type AdaptationGoal } from "../../types/adaptation";
import type { InspirationProps } from "./InspirationButton";

export default function InspirationDialog({ target, value, otherInput, onUse, disabled, close, goal: inherited, profile }: InspirationProps & { close: () => void }) {
  const { t } = useI18n();
  const { topics, cards } = inspirationCatalog(t);
  const ref = useRef<HTMLDialogElement>(null);
  const [topic, filter] = useState("");
  const [example, preview] = useState<InspirationCard>();
  const [shelf, showShelf] = useState(false);
  const [notes, list] = useState<Note[]>([]);
  const [error, warn] = useState("");
  const [initial, setInitial] = useState<Note>();
  const fallback = target === "ip_story" ? "short" : "original";
  const [goal, choose] = useState<AdaptationGoal>(fallback);
  const [pending, lock] = useState(false);
  const [text, edit] = useState("");
  const [include, setInclude] = useState(false);
  const [confirm, ask] = useState<"leave" | "replace" | Note>();
  const active = topics.find(item => item.id === topic);
  const dirty = initial && (initial.text !== text || (initial.goal ?? fallback) !== goal);
  const canInclude = target !== "import" && initial?.cue;
  const output = include && canInclude ? [text, t("写法参考","Writing approach") + " · " + initial.cue].filter(Boolean).join("\n\n") : text;
  const destination = target === "spark" ? t("故事灵感","story idea") : target === "import" ? t("导入原稿","manuscript") : t("本集主题","episode idea");

  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  useEffect(() => {
    ref.current?.querySelector("[data-scroll]")?.scrollTo(0, 0);
  }, [initial?.id, example, shelf]);

  function leave() {
    warn("");
    ask(undefined);
    if (initial) setInitial(undefined);
    else if (example) preview(undefined);
    else if (shelf) showShelf(false);
    else close();
  }
  function requestExit(back = false) {
    if (pending) return;
    if (confirm) ask(undefined);
    else if (dirty) ask("leave");
    else if (back) leave();
    else close();
  }
  function write(cue = "", note?: Note, suggested = inherited) {
    const source = note ?? { id: "", text: value, cue, updated: 0, goal: suggested };
    const base = { ...source, goal: destinationGoal(source.goal, target === "ip_story") };
    setInitial(base);
    edit(base.text);
    choose(base.goal ?? fallback);
    setInclude(false);
    warn("");
  }
  function storage(action: () => void) {
    try { action(); warn(""); }
    catch { warn(t("无法读写本机草稿。请保留当前文字，检查存储空间。","Local drafts unavailable. Keep a copy of your text and check storage.")); }
  }
  function apply() {
    if (disabled || !output.trim()) return;
    onUse(output, goal === "original" ? undefined : goal);
    close();
  }
  const label = initial ? t("写一段","Write") : example ? example.title : shelf ? t("本机草稿","Local drafts") : t("灵感广场","Inspiration");
  const back = Boolean(initial || example || shelf);
  return <dialog aria-label={label} ref={ref} onCancel={e => { e.preventDefault(); requestExit(); }}
    onKeyDown={e => e.stopPropagation()}
    className="m-auto w-[min(940px,94vw)] max-h-[90vh] bg-[var(--studio-surface)] text-[var(--studio-text)] rounded-2xl border border-[var(--studio-border)] shadow-2xl backdrop:bg-black/40">
    <div className="flex flex-col max-h-[88vh]">
      <header className="flex items-center gap-3 px-5 py-3 border-b border-[var(--studio-border)]">
        {back && <button type="button" className="ui-btn ui-btn--ghost" onClick={() => requestExit(true)} aria-label={t("返回","Back")}><ArrowLeft size={17} /></button>}
        <h2 className="serif-heading text-lg font-bold mr-auto">{label}</h2>
        {!back && <button type="button" className="ui-btn ui-btn--sm" onClick={() => storage(() => { list(readNotes()); showShelf(true); })}>
          <BookOpen size={14} />{t("本机草稿","Local drafts")}</button>}
        <button type="button" className="ui-btn ui-btn--ghost" aria-label={t("关闭","Close")} onClick={() => requestExit()}><X size={17} /></button>
      </header>
      {!!error && <p role="alert" className="text-sm text-[var(--studio-danger)] px-6 py-2">{error}</p>}
      {confirm && <div role="alert" className="p-5 flex flex-wrap items-center gap-3 bg-[var(--studio-warn-soft)] text-sm">
        <span className="mr-auto">{confirm === "leave" ? t("这段修改还没有保存。","Edits have not been saved.")
          : confirm === "replace" ? t("目标已有文字，确定替换？","Replace the existing text?")
          : t("确定删除这份本机草稿？","Delete this local draft?")}</span>
        <button type="button" className="ui-btn" onClick={() => ask(undefined)}>{t("取消","Cancel")}</button>
        <button type="button" className="ui-btn ui-btn--danger" onClick={() => {
          if (confirm === "leave") leave();
          else if (confirm === "replace") apply();
          else storage(() => { removeNote(confirm); list(notes.filter(n => n.id !== confirm.id)); ask(undefined); });
        }}>{confirm === "leave" ? t("放弃修改","Discard edits") : confirm === "replace" ? t("确认替换","Replace") : t("确认删除","Delete")}</button>
      </div>}
      <div data-scroll className="ui-scroll p-5 sm:p-6" inert={!!confirm || pending}>
        {initial ? <div className="space-y-4 max-w-2xl mx-auto">
          {initial.cue && <div className="p-4 rounded-xl bg-[var(--studio-accent-soft)] text-sm leading-relaxed">
            {initial.cue}
            {canInclude && <label className="mt-3 flex gap-2 items-center text-xs cursor-pointer">
              <input type="checkbox" checked={include} onChange={e => setInclude(e.target.checked)} />
              {t("把这条写法也带入创作要求","Include this approach in the brief")}
            </label>}
          </div>}
          <GoalPicker context={target === "ip_story" ? "short" : undefined} value={goal} change={choose} explain />
          <textarea className="ui-textarea min-h-52" aria-label={t("我的文字","My text")} value={text}
            placeholder={t("从一句话开始，或粘贴你写好的内容…","Start with a sentence or paste your text…")}
            onChange={e => edit(e.target.value)} />
          <div className="flex gap-2 flex-wrap items-center">
            <span className="text-xs mr-auto text-[var(--studio-text-secondary)]" role="status">
              {dirty ? t("尚未保存","Unsaved") : initial.id ? t("已存到本机","Saved locally") : t("可单独存稿，无需立项","Save without creating a project")}
            </span>
            <button type="button" className="ui-btn" disabled={!text.trim() || (!!initial.id && !dirty)}
              onClick={() => storage(() => {
                const saved = saveNote({...initial, text, goal});
                setInitial(saved);
                list([saved, ...notes.filter(n => n.id !== saved.id)]);
              })}>{t("保存草稿","Save draft")}</button>
            <button type="button" className="ui-btn ui-btn--primary" disabled={disabled || !text.trim() || (value === output && goal === (inherited ?? fallback))}
              onClick={() => value.trim() && text !== value ? ask("replace") : apply()}>
              {t("填入","Use in ")}{destination}
            </button>
          </div>
          <p className="text-xs text-[var(--studio-text-secondary)]">{profile && target === "spark" && goal !== "original"
            ? t("填入故事灵感会继续小说立项。教程、日常或广告等已有成稿，可直接用下方入口。","Sending an idea starts novel setup. For a finished guide, journal or ad, use the option below.")
            : target === "import" ? t("只填入正文，不带写法或示例。确认导入后才会创建作品。","Only the text is copied. Confirm import separately.")
            : t("仅填入当前输入框。你可以继续编辑，再决定是否生成。","You'll be able to edit the result before generating.")}</p>
          {profile && <SingleText otherText={[value, otherInput].some(v => !!v?.trim() && v !== text)} profile={profile} text={text} goal={goal} pending={pending} lock={lock} close={close} />}
        </div> : example ? <ExampleReader card={example} borrow={(cue, suggested) => write(cue, undefined, suggested)} /> : shelf ? <div className="space-y-3">
          {!notes.length && <p className="text-sm text-center py-10">{t("还没有草稿。写一段，再点「保存草稿」。","No drafts yet. Write something and choose Save draft.")}</p>}
          {notes.map(n => <div key={n.id} className="ui-card p-3 flex items-center gap-4">
            <button type="button" className="cursor-pointer flex-1 min-w-0 text-left" onClick={() => write("", n)}>
              <div className="truncate text-sm font-semibold">{n.text.trim().split("\n")[0]}</div>
              <div className="text-xs text-[var(--studio-text-secondary)] mt-1">{new Date(n.updated).toLocaleString()}</div>
            </button>
            <button type="button" className="ui-btn ui-btn--ghost" aria-label={t("删除草稿","Delete draft")} onClick={() => ask(n)}><Trash2 size={15}/></button>
          </div>)}
        </div> : <div className="space-y-5">
          <div className="flex items-center flex-wrap gap-2">
            {[{ id: "", name: t("全部","All") }, ...topics].map(item => <button type="button" key={item.id} aria-pressed={topic === item.id}
              onClick={() => filter(item.id)} className={topic === item.id ? "ui-btn ui-btn--primary" : "ui-btn ui-btn--ghost"}>{item.name}</button>)}
            <button type="button" className="ui-btn ml-auto" onClick={() => write()}><PenLine size={14}/>{t("先写一段","Just write")}</button>
          </div>
          {active && <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-[var(--studio-text-secondary)]">{t("从这里开始","Start with")}</span>
            {active.prompts.map(([name,cue,suggested]) => <button type="button" key={name} className="ui-btn ui-btn--sm" onClick={() => write(cue, undefined, suggested)}>{name}</button>)}
          </div>}
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
            {cards.filter(card => !topic || card.topics.includes(topic)).map(card => <button key={card.id} type="button"
              className="ui-card ui-card--interactive overflow-hidden flex flex-col text-left cursor-pointer group" onClick={() => preview(card)}>
              <img src={card.art} alt="" className="w-full aspect-[400/142] object-cover" />
              <div className="p-4 space-y-1.5">
                <p className="text-xs font-semibold text-[var(--studio-accent)]">{card.tag}</p>
                <h3 className="serif-heading text-lg font-bold group-hover:underline underline-offset-4">{card.title}</h3>
                <p className="text-sm leading-relaxed text-[var(--studio-text-secondary)]">{card.hook}</p>
              </div>
            </button>)}
          </div>
        </div>}
      </div>
    </div>
  </dialog>;
}
