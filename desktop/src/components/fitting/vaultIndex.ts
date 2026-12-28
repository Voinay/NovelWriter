/** 只派生可浏览索引。已收录、签约来源、确认选角分开，不通过姓名推断演员关系。 */
import type { CastShow, IpMember, IpProfile, LaunchCast, OriginalRole } from "../../types";
import type { GalleryItem } from "./VaultGallery";

export type Show = CastShow & { title: string };
export type Person = IpMember & { actorId: string; ip: IpProfile; title: string };
export type Entry = GalleryItem & {
  actor?: Person; ip?: IpProfile; origin?: OriginalRole; show?: Show;
  card?: CastShow["roles"][number]; workKey?: string; tags: string[]; hidden?: boolean;
};
export const match = (q: string, ...parts: (string | undefined)[]) =>
  parts.some(v => v?.toLocaleLowerCase().includes(q.trim().toLocaleLowerCase()));
export const label = (a: LaunchCast) => a.originalRole ? a.originalRole.name + " · 本人" : a.stageName + " · 演员";
export const actorKey = (id: string) => "actor:" + id;
export const workKey = (id: string) => "work:" + id;

/** 由档案、角色卡及真实选角计算。未收录作品仅可从履历查看已确认的角色。 */
export function vaultIndex(profiles: IpProfile[], shows: Show[], images: Record<string, string>) {
  const actors = profiles.flatMap(ip => ip.members.filter(m => m.actorId).map(m => ({
    ...m, ip, actorId: m.actorId!, title: m.stageName?.trim() || m.name,
  })));
  const works = profiles.filter(ip => !ip.actorOnly);
  const from = (slug?: string) => slug && works.find(ip => ip.sourceProject === slug) || undefined;
  const showFor = (slug?: string) => shows.find(s => s.slug === slug);
  const roles: Entry[] = [];
  for (const actor of actors) {
    const ip = actor.ip.actorOnly ? from(actor.sourceSlug) : actor.ip;
    if (!ip && !actor.sourceSlug) continue;
    const show = showFor(actor.sourceSlug);
    const card = show?.roles.find(r => r.asset_id === actor.sourceRoleId);
    if (card?.actorId === actor.actorId && !card.review && !card.missing) continue;
    const source = ip?.name || show?.title || actor.sourceSlug;
    const stale = !!actor.sourceSlug && (!card || card.name !== actor.name || !!card.actorId);
    roles.push({ key: "member:" + actor.actorId, kind: "role", title: actor.name, actor, ip, show, card,
      subtitle: "《" + source + "》" + (stale ? " · 待复核" : "设定 · " + actor.title),
      tags: [actor.title, source ?? "", actor.englishName], image: images[actor.refImageRel ?? ""],
      origin: stale ? undefined : { ipId: actor.ip.id, memberId: actor.id, name: actor.name },
      workKey: ip && workKey(ip.id) });
  }
  for (const show of shows) {
    const ip = from(show.slug);
    for (const card of show.roles) {
      const actor = actors.find(a => a.actorId === card.actorId);
      if (!ip && !actor) continue;
      if (!card.actorId && roles.some(r => r.show === show && r.card === card)) continue;
      const valid = !!actor && !card.review && !card.missing;
      roles.push({ key: "credit:" + show.slug + ":" + card.asset_id, kind: "role", title: card.name, actor, ip,
        subtitle: "《" + show.title + "》 · " + (valid ? actor.title + " 饰" : card.actorId ? "待复核" : "待选角"),
        tags: [show.title, actor?.title ?? ""], image: images[actor?.refImageRel ?? ""], show, card,
        origin: valid ? { slug: show.slug, assetId: card.asset_id, name: card.name } : undefined,
        workKey: ip && workKey(ip.id), hidden: !ip });
    }
  }
  const people: Entry[] = actors.map(actor => {
    const credits = roles.filter(r => r.actor === actor && r.origin && "slug" in r.origin);
    const source = actor.ip.actorOnly ? showFor(actor.sourceSlug)?.title : actor.ip.name;
    const representative = credits[0];
    const subtitle = representative ? "饰 " + representative.title + " · " + representative.show?.title :
      source ? source + (actor.title === actor.name ? "" : " · " + actor.name) : "独立演员";
    return { key: actorKey(actor.actorId), kind: "actor", title: actor.title, subtitle,
      tags: [actor.name, actor.englishName, actor.ip.name, ...credits.flatMap(r => [r.title, r.show!.title])],
      image: images[actor.refImageRel ?? ""], actor };
  });
  const books: Entry[] = works.map(ip => {
    const key = workKey(ip.id);
    const cast = roles.filter(r => r.workKey === key);
    const show = showFor(ip.sourceProject);
    return { key, ip, kind: "work", title: ip.name, subtitle: cast.length + " 个角色" + (ip.tagline ? " · " + ip.tagline : ""),
      tags: [ip.englishName, show?.title ?? "", ...cast.flatMap(r => [r.title, r.actor?.title ?? ""])],
      image: images[ip.signatureScenes?.[0]?.refImageRel ?? ""] || cast.find(r => r.image)?.image, show };
  });
  return [...roles, ...people, ...books];
}

/** 姓名重复并不代表同一演员，重复出演或冲突按固定编号和角色来源检查。 */
export function addCast(current: LaunchCast[], entries: Entry[]): LaunchCast[] {
  const result = [...current];
  for (const { actor, origin, kind } of entries) {
    if (!actor || (kind === "role" && !origin)) throw new Error("请先核对这位角色的选角");
    const old = result.find(a => a.actorId === actor.actorId);
    if (old) {
      if (sameRole(old.originalRole, origin)) continue;
      throw new Error(actor.title + " 已作为" + label(old) + "加入，请先移除原选择");
    }
    if (origin && result.some(a => a.originalRole &&
      a.originalRole.name.replace(/\s/g,"").toLowerCase() === origin.name.replace(/\s/g,"").toLowerCase())) {
      throw new Error("已选择同名角色「" + origin.name + "」，请核对来源");
    }
    result.push({ actorId: actor.actorId, stageName: actor.title, writeForActor: false, direction: "", originalRole: origin });
  }
  return result;
}

export function sameRole(a?: OriginalRole, b?: OriginalRole) {
  if (!a || !b) return !a && !b;
  return a.name === b.name && ("ipId" in a ? "ipId" in b && a.ipId === b.ipId && a.memberId === b.memberId :
    "slug" in b && a.slug === b.slug && a.assetId === b.assetId);
}
