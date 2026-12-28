/** 单集客串使用选定的演员或角色来源。提交前显示目标，撤回不改常驻选角。 */
import { useState } from "react";
import type { GuestCast } from "../../types";
import { ipVaultService } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";
import type { Entry, Show } from "./vaultIndex";

type Props = {
  entry: Entry; shows: Show[]; pinned: boolean; refresh: () => void; cancel: () => void;
};
const btn = "ui-btn text-xs px-3 py-1.5";
const note = "text-xs text-[var(--studio-text-muted)] leading-relaxed";

/** 下一集固定从续写栏带入，独立浏览时也可以选择其他作品。 */
export function GuestInvite({ entry, shows, pinned, refresh, cancel }: Props) {
  const actor = entry.actor!;
  const active = useStudioStore(s => s.activeSlug);
  const busy = useStudioStore(s => s.busyLabel);
  const toast = useStudioStore(s => s.pushToast);
  const [slug, choose] = useState(active ?? "");
  const [role, name] = useState("");
  const [idea, describe] = useState("");
  const [saving, wait] = useState(false);
  const [error, fail] = useState("");
  const options = shows.filter(s => s.nextEpisode && !s.error);
  const target = options.find(s => s.slug === slug);
  const originalRole = entry.origin;
  const normalize = (s:string) => s.replace(/\s/g,"").toLowerCase();
  const roleName = originalRole?.name || role.trim();
  const reason = !target ? "请选择已有正文的作品" :
    actor.sourceSlug === slug || (originalRole && entry.show?.slug === slug) ? "这是原作，请直接安排原角色出场。" :
    target.roles.some(r => r.actorId === actor.actorId) || target.pending?.actors.some(a => a.actorId === actor.actorId)
      ? "已有常驻选角或邀约，请先核对本剧演员。" :
    target.guests?.some(g => g.actorId === actor.actorId && g.episode === target.nextEpisode) ? "本集已预约" :
    !originalRole && normalize(roleName) === normalize(actor.name) ? "沿用原名请从角色档案邀请本人。" :
    [...target.roles.map(r => r.name), ...target.guests?.map(g => g.role) ?? []]
      .some(n => normalize(n) === normalize(roleName)) ? "本剧已有同名角色，请先核对身份。" : "";
  const submit = async () => {
    if (!target?.nextEpisode || saving || reason || !roleName) return;
    wait(true);
    try {
      await ipVaultService.guestCast(slug, {
        episode: target.nextEpisode, actorId: actor.actorId, original: !!originalRole, originalRole,
        note: idea.trim(), role: roleName, cancel: false,
      });
      toast("success", "已预约「" + roleName + "」客串《" + target.title + "》第 " + target.nextEpisode + " 集");
      refresh();
      cancel();
    } catch (e) { fail(String(e)); } finally { wait(false); }
  };
  return <fieldset className="max-w-lg mx-auto space-y-4 text-sm" disabled={saving || !!busy}>
    <legend className="serif-heading text-xl font-semibold">{originalRole ? roleName + "本人出场" : actor.title + " 饰演新角色"}</legend>
    <p>{originalRole ? entry.subtitle + " · 保留原作身份" : "只邀请演员，不沿用其他作品的人物经历。"}</p>
    {pinned ? <strong>{target ? "《" + target.title + "》第 " + target.nextEpisode + " 集" : "尚无可续写的章节，请先开篇。"}</strong> :
      <label className="block">客串作品
        <select className="ui-input w-full mt-1" value={target?.slug ?? ""} onChange={e => { choose(e.target.value); fail(""); }}>
          <option value="">从书架选作品</option>
          {options.map(s => <option key={s.slug} value={s.slug}>{s.title} · 第 {s.nextEpisode} 集
            {options.some(o => o !== s && o.title === s.title) && " · " + s.slug}</option>)}
        </select>
      </label>}
    {!originalRole && <input className="ui-input w-full" aria-label="客串角色名" placeholder="在本剧叫什么？"
      value={role} maxLength={60} onChange={e => name(e.target.value)}/>}
    <input className="ui-input w-full" aria-label="客串情节" maxLength={240} value={idea}
      onChange={e => describe(e.target.value)} placeholder="来做什么、怎样离开？选填"/>
    <p className={note}>{reason || "仅安排下一章与对应剧集。图像和声音需在制作时确认。 "}</p>
    <div className="flex gap-2">
      <button className={btn} onClick={cancel}>取消</button>
      <button className={btn + " ui-btn--primary"} disabled={!!reason || !roleName} onClick={() => void submit()}>预约客串</button>
    </div>
    {error && <p role="alert">{error}</p>}
  </fieldset>;
}

/** 历史出场由后端复核，已写入正文的角色不能撤回。 */
export function GuestRecord({ show, guest, refresh }: { show: Show; guest: GuestCast; refresh: () => void }) {
  const [saving, wait] = useState(false);
  const busy = useStudioStore(s => s.busyLabel);
  const toast = useStudioStore(s => s.pushToast);
  const remove = async () => {
    wait(true);
    try {
      await ipVaultService.guestCast(show.slug, { actorId: guest.actorId, episode: guest.episode, role: guest.role,
        original: guest.original, note: "", cancel: true });
      refresh();
    } catch (e) { toast("error", String(e)); } finally { wait(false); }
  };
  return <div className="flex flex-wrap gap-2 items-center text-xs">
    《{show.title}》第 {guest.episode} 集 · {guest.stageName} 饰 {guest.role}{guest.original && "（本人）"}
    <button className={btn} disabled={saving || !!busy} onClick={() => void remove()}>
      {show.nextEpisode === guest.episode ? "撤回预约" : "撤回未出场安排"}</button>
  </div>;
}
