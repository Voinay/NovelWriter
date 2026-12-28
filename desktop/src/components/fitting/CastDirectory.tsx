/** 资产库浏览与邀请。入口决定目标，演员与人物分开，预选不落盘。 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowLeft, Plus, Search, X } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";
import { refreshAfterCasting } from "./refreshAfterCasting";
import { ipVaultService } from "../../services/ipVaultService";
import type { CastShow, IpProfile, LaunchCast } from "../../types";
import { FittingRoom } from "./FittingRoom";
import { inviteCast } from "../setup/invitation";
import { GuestInvite, GuestRecord } from "./GuestInvite";
import { CreateActor } from "./CreateActor";
import { VaultGallery, type GalleryItem } from "./VaultGallery";
import { VaultShelf } from "./VaultShelf";
import { VaultDetail, type Room } from "./VaultDetail";
import { actorKey, addCast, label, match, sameRole, vaultIndex, workKey, type Entry } from "./vaultIndex";

type Props = {
  profiles: IpProfile[];
  onEdit?: (profile?: IpProfile, memberId?: string) => void;
  reload: (id?: string) => Promise<void>;
  picker?: { initial: LaunchCast[]; finish: (selection?: LaunchCast[]) => void };
};
const btn = "ui-btn px-3 py-1.5 text-xs justify-center";
const primary = btn + " ui-btn--primary";
const note = "text-xs text-[var(--studio-text-muted)] leading-relaxed";
type Tab = "shows" | "actors";
type Page = { key: string; query: string; tab: Tab; top: number };
const recentKey = "novelwriter.vault.recent.v1";
function loadRecent(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(recentKey) || "[]");
    return Array.isArray(v) ? v.filter(k => typeof k === "string").slice(0,8) : [];
  } catch { return []; }
}

/** 只读取画廊或详情用到的图，缺图时保留字封。 */
function useImages(profiles: IpProfile[], details?: IpProfile) {
  const [images, set] = useState<Record<string,string>>({});
  useEffect(() => {
    let live = true;
    const paths = new Set(profiles.flatMap(p => [p.signatureScenes?.[0]?.refImageRel,
      ...p.members.map(m => m.refImageRel)]));
    if (details) for (const a of [...details.signatureScenes ?? [], ...details.signatureProps ?? [], ...details.heroProducts]) {
      paths.add(a.refImageRel);
    }
    const jobs = [...paths].filter((p): p is string => !!p);
    void (async () => {
      const loaded: Record<string,string> = {};
      for (let i = 0; live && i < jobs.length; i+=4) {
        await Promise.all(jobs.slice(i,i+4).map(async p => {
          try { loaded[p] = await ipVaultService.readMediaDataUrl(p); } catch { /* 字封 */ }
        }));
        if (live) set({...loaded});
      }
      if (live && !jobs.length) set({});
    })();
    return () => { live = false; };
  }, [profiles, details]);
  return images;
}

/** 搜索同时覆盖角色、演员和作品，书架须明确进入，返回保留查询和位置。 */
export function CastDirectory({ profiles, onEdit, reload, picker }: Props) {
  const projects = useStudioStore(s => s.projects);
  const entry = useStudioStore(s => s.vaultEntry);
  const open = useStudioStore(s => s.setIpVaultModalOpen);
  const active = useStudioStore(s => s.activeSlug);
  const select = useStudioStore(s => s.selectProject);
  const existing = useStudioStore(s => !!s.activeDetail?.chapterIndex.length);
  const plan = useStudioStore(s => s.invitation);
  const busy = useStudioStore(s => s.busyLabel);
  const mode = picker ? "pick" : entry === "guest" ? "guest" : "browse";
  const pinned = mode === "guest";
  const [destination] = useState(active);
  const [page, setPage] = useState<Page>({key:"",query:"",tab:picker || entry === "actors" || pinned ? "actors" : "shows",top:0});
  const {key,query,tab} = page;
  const stack = useRef<Page[]>([]);
  const scroll = useRef<HTMLDivElement>(null);
  const [recent, remember] = useState(loadRecent);
  const [menu, toggle] = useState(false);
  const [room, fit] = useState<Room>();
  const [saving, wait] = useState(false);
  const [data, setData] = useState<CastShow[]>();
  const [error, fail] = useState("");
  const [tick, bump] = useState(0);
  const [cart, change] = useState<LaunchCast[]>(picker?.initial ?? []);
  const refresh = () => bump(t => t+1);
  const close = () => picker ? picker.finish() : open(false);
  const go = (next: string) => {
    if (key === next) return;
    stack.current.push({...page,top:scroll.current?.scrollTop ?? 0});
    setPage({...page,key:next,top:0});
    toggle(false);
    fail("");
    if (all.some(e => e.key === next && !e.hidden)) {
      const ids = [next,...recent.filter(k => k !== next && all.some(e => !e.hidden && e.key === k))].slice(0,8);
      remember(ids);
      try { localStorage.setItem(recentKey,JSON.stringify(ids)); } catch { /* 本次会话仍可返回 */ }
    }
  };
  const back = () => {
    setPage(stack.current.pop() ?? {...page,key:"",top:0});
    toggle(false);
    fail("");
  };
  useLayoutEffect(() => { if (scroll.current) scroll.current.scrollTop = page.top; }, [page]);
  useEffect(() => {
    let live = true;
    const slugs = projects.map(p => p.slug);
    if (!slugs.length) { setData([]); return; }
    void ipVaultService.directory(slugs).then(rows => {
      if (live) setData(rows);
    }).catch(e => { if (live) fail(String(e)); });
    return () => { live = false; };
  }, [projects,tick,profiles]);
  const shows = (data ?? []).map(s => ({ ...s,title:projects.find(p => p.slug === s.slug)?.seriesTitle || s.slug }));
  const current = shows.find(s => s.slug === destination);
  const images = useImages(profiles, profiles.find(p => workKey(p.id) === key));
  const all: Entry[] = vaultIndex(profiles,shows,images);
  const base = picker || existing ? [] : plan?.actors ?? [];
  const family = (e: Entry) => all.filter(r => r.workKey === e.key && r.origin);
  for (const e of all) {
    if (e.kind === "work") {
      if (!pinned && family(e).length) e.action = "加入原班人马";
    } else if (e.actor && (e.kind === "actor" || e.origin)) {
      const selected = (a: LaunchCast) => a.actorId === e.actor?.actorId && sameRole(a.originalRole,e.origin);
      e.selected = !pinned && (cart.some(selected) || base.some(selected));
      if (base.some(selected) && !pinned) { e.subtitle += " · 已在草案"; continue; }
      e.action = pinned ? e.origin ? "邀请本人客串" : "出演新角色" :
        e.selected ? "移出班底" : e.origin ? "邀请本人" : "邀请演员";
    }
  }
  const find = (id:string) => all.find(e => e.key === id);
  const guest = key.startsWith("guest:");
  const item = find(guest ? key.slice(6) : key);
  const shelf = key === "shelf" || key === "sign";
  const searching = !!query.trim();
  const items = all.filter(e => !e.hidden && (searching ? match(query,e.title,...e.tags) :
    tab === "shows" ? e.kind === "work" : e.kind === "actor"));
  const confirmed = async (ipId: string, id?: string) => {
    await reload(ipId);
    if (key === "new") {
      setPage({...page,key:id ? actorKey(id) : workKey(ipId),top:0});
      return;
    }
    go(id ? actorKey(id) : workKey(ipId));
  };
  const bookGuest = (e: Entry) => go("guest:" + e.key);
  const act = (clicked: GalleryItem, actorsOnly = false) => {
    const e = find(clicked.key);
    if (!e || !e.action) return;
    if (pinned) return bookGuest(e);
    fail("");
    if (e.selected) return change(cart.filter(a => a.actorId !== e.actor?.actorId));
    try {
      const entries = e.kind === "work" ? family(e) : [e];
      const next = addCast([...base,...cart], actorsOnly ? entries.map(r => find(actorKey(r.actor!.actorId))!) : entries);
      if (next.length === base.length + cart.length) fail("已在班底中，无需重复添加。");
      else change(next.slice(base.length));
    } catch (err) { fail(String(err)); }
  };
  const selectedEntry = (a: LaunchCast) => all.find(e => e.actor?.actorId === a.actorId &&
    (a.originalRole ? sameRole(a.originalRole,e.origin) : e.kind === "actor"));
  const solo = mode === "browse" && cart.length === 1 ? selectedEntry(cart[0]) : undefined;
  const commit = async () => {
    if (destination !== active) return fail("作品已切换，请返回重新选择。");
    if (picker) return picker.finish(cart);
    wait(true);
    try {
      const additions = cart.map(selectedEntry);
      if (additions.some(e => !e)) throw new Error("档案已变更，请重新选人");
      const next = addCast(base,additions as Entry[]);
      if (next.length !== base.length + cart.length) throw new Error("班底已变化，请核对已选演员");
      await inviteCast(next.slice(base.length));
    }
    catch (e) { fail(String(e)); } finally { wait(false); }
  };
  if (pinned && destination !== active) return <div role="alert" className="ui-card fixed inset-16 z-50 p-6">
    作品已切换，请回到对应作品重新邀请。<button className={btn} onClick={close}>返回</button></div>;
  const caption = pinned ? (current?.nextEpisode ? "《" + current.title + "》第 " + current.nextEpisode + " 集客串" : "下集客串") :
    picker ? "为新书选择演员与角色" : "IP 资产库";
  return <section role="dialog" aria-label={caption} aria-modal="true"
    className="fixed inset-0 z-50 bg-black/50 flex items-center justify-center p-5">
    <div className="ui-card w-full max-w-5xl h-[86vh] flex flex-col shadow-2xl">
      <header className="flex flex-wrap items-center gap-3 px-5 py-3 border-b border-[var(--studio-border)]">
        {!!key && <button className={btn} onClick={back} disabled={saving}><ArrowLeft size={15}/>返回</button>}
        <strong className="text-sm">{caption}</strong>
        {(!key || shelf) && <div className="flex-1 relative min-w-48">
          <Search size={15} className="absolute top-1/2 -translate-y-1/2 left-3 opacity-60 pointer-events-none"/>
          <input type="search" className="ui-input w-full pl-9 text-sm" aria-label="搜索作品、角色、演员"
            placeholder={shelf ? "在书架搜索作品、角色" : "搜索作品、角色、演员…"} value={query}
            onChange={e => setPage({...page,query:e.target.value,top:0})}/>
        </div>}
        <div className="ml-auto relative">
          {mode === "browse" && !!onEdit && !key && <button className={btn} aria-expanded={menu} onClick={() => toggle(!menu)}><Plus size={14}/>添加</button>}
          {menu && <div className="ui-card absolute top-full mt-2 right-0 z-10 shadow-lg w-48 p-2 flex flex-col gap-1">
            <button className={btn} onClick={() => go("shelf")}>从书架收录作品</button>
            <button className={btn} onClick={() => go("sign")}>从已有作品签约演员</button>
            <button className={btn} onClick={() => go("new")}>创建新演员</button>
            <button className={btn} onClick={() => {toggle(false); onEdit?.();}}>创建新 IP</button>
          </div>}
        </div>
        <button className={btn} disabled={saving} aria-label="关闭资产库" onClick={close}><X size={15}/></button>
      </header>
      {error && <div role="alert" className="text-xs px-6 py-2 text-[var(--studio-warn)]">{error}
        <button className={btn} onClick={() => {fail("");refresh();}}>重新读取</button></div>}
      <div ref={scroll} className="ui-scroll flex-1 min-h-0 px-6 py-5 space-y-5" onClick={() => menu && toggle(false)}>
        {!data ? <p className={note}>正在读取选角记录…</p> : !key ? <>
          {pinned && current?.guests?.filter(g => g.episode === current.nextEpisode).map(g =>
            <GuestRecord key={g.actorId} guest={g} show={current} refresh={refresh}/>)}
          {!searching && <div className="ui-tabs">{(["shows","actors"] as const).map(t =>
            <button className="ui-tab" key={t} aria-pressed={tab === t} aria-selected={tab === t}
              onClick={() => setPage({...page,tab:t,top:0})}>{t === "shows" ? "作品 IP" : "演员"}</button>)}</div>}
          <VaultGallery items={items} searching={searching} tab={tab} recent={recent.flatMap(k => {
            const r=find(k);return r && !r.hidden ? [r] : [];
          })} onOpen={e => go(e.key)} onAction={act}/>
          {mode === "browse" && (searching || !items.length) && <button className={btn}
            onClick={() => go("shelf")}>{searching ? "去书架找「" + query.trim() + "」" : "从书架添加"}</button>}
          {shows.some(s => s.error) && <p className={note}>部分作品暂时无法读取，履历可能不完整。</p>}
        </> : shelf ? <VaultShelf shows={shows} entries={all} query={query} sign={key === "sign"} go={go} done={confirmed}/> :
          key === "new" ? <CreateActor done={confirmed} cancel={back}/> :
          !item ? <p>档案已变化，请返回重新选择。</p> :
          guest ? <GuestInvite entry={item} shows={shows} pinned={pinned} refresh={() => {
            refresh();
            change(old => old.filter(a => a.actorId !== item.actor?.actorId || !sameRole(a.originalRole,item.origin)));
          }} cancel={back}/> :
          <VaultDetail key={key} entry={item} all={all} shows={shows} images={images} go={go}
            enter={slug => {close(); void select(slug,true);}} edit={ip => onEdit?.(ip,item.actor?.id)}
            fit={fit} act={act} guest={bookGuest} refresh={refresh} done={confirmed} mode={mode}/>}
      </div>
      {!guest && (!!cart.length || picker) && <footer className="flex gap-3 items-center border-t border-[var(--studio-border)] p-3 text-xs">
        <strong>已选 {cart.length} 人</strong>
        <div className="flex flex-1 min-w-0 gap-2 overflow-x-auto">
          {cart.map(a => <button className={btn+" shrink-0"} key={a.actorId} disabled={saving}
            onClick={() => change(cart.filter(c => c !== a))}>{label(a)}<X size={12}/></button>)}
        </div>
        {solo && <button className={btn} disabled={saving || !!busy} onClick={() => bookGuest(solo)}>客串已有作品</button>}
        <button className={primary} disabled={saving || !!busy} onClick={() => void commit()}>
          {picker ? "带回立项" : !existing && (active || plan) ? "加入当前草案" : "带入新书"}</button>
      </footer>}
    </div>
    {room && <FittingRoom {...room} onClose={changed => {
      fit(undefined);
      if (changed) {
        refresh();
        if (room.ipId) void reload(room.ipId);
        if (room.slug && room.slug === active) void refreshAfterCasting(room.slug);
      }
    }}/>}
  </section>;
}
