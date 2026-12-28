/** 作品、角色、演员分别浏览。定妆修改仍走原有确认流程，签约来源不计作演出。 */
import { useState } from "react";
import type { IpProfile } from "../../types";
import { VaultArt } from "./VaultArt";
import { GuestRecord } from "./GuestInvite";
import { CollectButton } from "./CollectButton";
import { actorKey, type Entry, type Show } from "./vaultIndex";

export type Room = { slug?: string; ipId?: string; title: string; initialKey: string; invitedId?: string; invitedIds?: string[] };
type Props = {
  entry: Entry; all: Entry[]; shows: Show[]; images: Record<string, string>;
  go: (key: string) => void; enter: (slug: string) => void; edit: (ip: IpProfile) => void;
  fit: (options: Room) => void; act: (e: Entry, actorsOnly?: boolean) => void; guest: (e: Entry) => void;
  refresh: () => void; done: (id: string, actor?: string) => Promise<void>; mode: "browse" | "guest" | "pick";
};
const btn = "ui-btn text-xs px-3 py-2";
const primary = btn + " ui-btn--primary";
const muted = "text-xs leading-relaxed text-[var(--studio-text-muted)]";
const row = "flex items-center flex-wrap gap-3 py-3 border-b border-[var(--studio-border)]";
const link = "text-sm text-[var(--studio-accent)] hover:underline text-left";

/** 角色页可直达对应演员，履历每行独立关联角色，而不是用艺名代替角色。 */
export function VaultDetail({entry: e, all, shows, images, go, enter, edit, fit, act, guest, refresh, done, mode}: Props) {
  const [tab, change] = useState("角色阵容");
  const { actor, ip, show } = e;
  const work = e.kind === "work";
  const family = all.filter(r => r.kind === "role" && r.workKey === e.key);
  const roles = all.filter(r => r.kind === "role" && r.actor === actor);
  const records = roles.filter(r => r.card?.actorId === actor?.actorId && r.card?.actorId);
  const others = roles.filter(r => !records.includes(r));
  const select = (r: Entry) => r.action && <button className={r === e ? primary : btn} onClick={() => act(r)}>{r.action}</button>;
  const fitRole = (r: Entry) => {
    if (!r.show || !r.card || r.card.missing) return null;
    const {show: s, card: c} = r;
    const invited = s.pending?.actors ?? [];
    const candidate = invited.find(a => a.originalRole?.name === c.name) ??
      (invited.length === 1 && !invited[0].originalRole ? invited[0] : undefined);
    return <button className={btn} onClick={() => fit({slug:s.slug,title:s.title,initialKey:c.asset_id,
      invitedId:candidate?.actorId,invitedIds:invited.map(a => a.actorId)})}>{c.actorId ? "本剧定妆" : "为角色选角"}</button>;
  };
  const rowFor = (r: Entry) => <div key={r.key} className={row}>
    <button className="flex gap-3 items-center text-left flex-1 min-w-40" onClick={() => go(r.key)}>
      <VaultArt kind="role" title={r.title} image={r.image} variant="thumb" className="w-11 h-12 rounded-lg shrink-0"/>
      <span><strong className="text-sm">{r.title}</strong><span className={"block " + muted}>{r.subtitle}</span></span>
    </button>
    {work && r.actor && <button className={link} onClick={() => go(actorKey(r.actor!.actorId))}>演员 · {r.actor.title}</button>}
    {mode === "browse" && !r.actor && r.show && r.card && !r.card.actorId && !r.card.missing &&
      <CollectButton slug={r.show.slug} roleId={r.card.asset_id} name={r.title} done={done}/>}
    {work && mode === "browse" && fitRole(r)}
    {select(r)}
  </div>;
  const schedule = (s: Show) => s.guests?.filter(g => work || g.actorId === actor?.actorId)
    .map(g => <GuestRecord key={[s.slug,g.episode,g.actorId].join("/")} guest={g} show={s} refresh={refresh}/>);
  return <div className="space-y-5">
    <div className="flex gap-6 items-start">
      <VaultArt kind={e.kind} title={e.title} image={e.image} className="rounded-xl w-32 aspect-[4/5] shrink-0"/>
      <div className="space-y-3 min-w-0">
        <div className={muted}>{work ? "作品 IP" : e.kind === "actor" ? "演员履历" : "角色档案"}</div>
        <h2 className="serif-heading font-semibold text-2xl break-words">{e.title}</h2>
        <p className={muted}>{e.subtitle}</p>
        {actor && <p className={muted}>{actor.refImageRel ? "已存形象" : "暂无形象"} · {actor.voiceAudioRel ? "已存声纹" : "暂无声纹"}
          {actor.performance && " · " + actor.performance}</p>}
        <div className="flex gap-2 flex-wrap">
          {select(e)}
          {work && e.action && <button className={btn} onClick={() => act(e,true)}>只邀演员演新角色</button>}
          {work && show && mode === "browse" && <button className={btn} onClick={() => enter(show.slug)}>打开作品</button>}
          {work && ip && mode === "browse" && <button className={btn} onClick={() => edit(ip)}>编辑设定与素材</button>}
          {!work && (e.origin || e.kind === "actor") && mode === "browse" && <button className={btn} onClick={() => guest(e)}>邀请客串下一集</button>}
          {e.kind === "role" && mode === "browse" && fitRole(e)}
          {e.kind === "actor" && actor && mode === "browse" && <>
            <button className={btn} onClick={() => fit({ipId:actor.ip.id,title:e.title,initialKey:"member-" + actor.id})}>演员定妆</button>
            <button className={btn} onClick={() => edit(actor.ip)}>编辑演员档案</button>
          </>}
        </div>
      </div>
    </div>
    {work && ip && <>
      {ip.worldHook && <p className={muted + " line-clamp-3"}>{ip.worldHook}</p>}
      {show?.pending?.actors.map(a => <button key={a.actorId} className={link} onClick={() => go(actorKey(a.actorId))}>
        待选角 · {a.stageName}{a.originalRole && " 饰 " + a.originalRole.name}</button>)}
      {show && schedule(show)}
      {ip.sourceProject && !show && <p className={muted}>原作不在当前书架。</p>}
      <div className="ui-tabs">{["角色阵容","场景与道具","作品设定"].map(t =>
        <button key={t} className="ui-tab" aria-pressed={tab === t} aria-selected={tab === t} onClick={() => change(t)}>{t}</button>)}</div>
      {tab === "角色阵容" && <section>{family.map(rowFor)}
        {!family.length && <p className={muted}>暂无角色卡，可在作品中完善角色，或编辑设定。</p>}</section>}
      {tab === "场景与道具" && <section>
        {!(ip.signatureScenes?.length || ip.signatureProps?.length || ip.heroProducts.length) && <p className={muted}>尚未收录场景与道具。</p>}
        {[...ip.signatureScenes ?? [], ...ip.signatureProps ?? [], ...ip.heroProducts].map((a,i) =>
          <div className={row} key={i}><VaultArt kind="work" image={images[a.refImageRel ?? ""]} title={a.name}
            variant="thumb" className="w-14 h-14 rounded-lg"/>{a.name}
            <span className={muted}>{"placeType" in a ? a.spatialNotes : a.description}</span></div>)}
      </section>}
      {tab === "作品设定" && <div className="space-y-3 text-sm">{[ip.worldHook,ip.personalityContrast,ip.visualStyle,ip.catchphrase,ip.redLines]
        .map((v,i) => v && <p key={i}><strong>{["世界观","人物关系","风格","口头禅","创作边界"][i]} </strong>{v}</p>)}</div>}
    </>}
    {e.kind === "role" && <>
      <div className="flex gap-4">
        {e.workKey && <button className={link} onClick={() => go(e.workKey!)}>查看《{ip?.name}》</button>}
        {actor && <button className={link} onClick={() => go(actorKey(actor.actorId))}>查看演员履历 · {actor.title}</button>}
        {mode === "browse" && !actor && show && e.card && !e.card.actorId && <CollectButton slug={show.slug} roleId={e.card.asset_id} name={e.title} done={done}/>}
      </div>
      {e.origin && "ipId" in e.origin && actor && <div className="space-y-3 text-sm">
        {[actor.role,actor.personality,actor.appearance,actor.catchphrase,actor.abilityOrTrait].map((v,i) =>
          v && <p key={i}><strong>{["身份","性格","外形","口头禅","能力与特点"][i]} </strong>{v}</p>)}</div>}
      {e.card?.description && <p className="text-sm">{e.card.description}</p>}
      {!e.origin && <p className={muted}>先完成签约或核对角色卡，即可邀请本人。</p>}
    </>}
    {e.kind === "actor" && actor && <>
      {shows.filter(s => s.pending?.actors.some(a => a.actorId === actor.actorId)).map(s =>
        <div key={s.slug} className={muted}>待定邀约 · {s.title}</div>)}
      {shows.map(schedule)}
      {!!others.length && <section><h3 className="font-semibold">关联角色与签约来源</h3>{others.map(rowFor)}</section>}
      <section><h3 className="font-semibold">出演履历</h3>{records.map(rowFor)}
        {!records.length && <p className={muted}>暂无确认选角记录。签约和拟邀不计入履历。</p>}</section>
    </>}
  </div>;
}
