/** 新书表单就地选择班底，和管理演员档案、编辑世界素材分开。 */
import { useEffect, useState } from "react";
import { useStudioStore } from "../../store/useStudioStore";
import { createPortal } from "react-dom";
import { CastDirectory } from "../fitting/CastDirectory";
import { ipVaultService } from "../../services/ipVaultService";
import { plan, sameInvite } from "../../services/castPlan";
import { saveCast } from "./invitation";
import { CastPicker } from "./CastPicker";
import type { CastPlan, IpProfile } from "../../types";

const button = "ui-btn px-3 py-1.5 text-xs";
const muted = "text-xs text-[var(--studio-text-muted)] leading-relaxed";

/** 确认修改前只编辑本地副本，即使取消也不丢失原班底。 */
export function LaunchInvitation({ editing, edit }: { editing: boolean; edit: (b: boolean) => void }) {
  const cast = useStudioStore(s => s.invitation);
  const detail = useStudioStore(s => s.activeDetail);
  const open = useStudioStore(s => s.setIpVaultModalOpen);
  const vaultOpen = useStudioStore(s => s.ipVaultModalOpen);
  const busy = useStudioStore(s => s.busyLabel);
  const [picking, pick] = useState(false);
  const [profiles, setProfiles] = useState<IpProfile[]>();
  const [draft, update] = useState<CastPlan>({ actors: [] });
  const [error, fail] = useState("");
  const [saving, save] = useState(false);
  const session = detail?.draftSession === "greenlight_session.json" ? detail.greenlightSession : detail?.premiseSession;
  const original = plan(session?.launchCast);
  const changed = session && !sameInvite(original, cast);
  const actors = cast?.actors ?? [];
  const locked = !!busy || saving;
  useEffect(() => {
    if (editing) update(cast ?? { actors: [] });
  }, [editing, cast]);
  useEffect(() => {
    if (!editing || vaultOpen) { pick(false); return; }
    let live = true;
    setProfiles(undefined);
    fail("");
    void ipVaultService.listProfiles().then(v => {
      if (live) { setProfiles(v); if (!v.some(p => p.members.length)) pick(false); }
    })
      .catch(e => { if (live) fail(String(e)); });
    return () => { live = false; };
  }, [editing, vaultOpen]);
  const commit = async (value: CastPlan | null) => {
    save(true);
    fail("");
    try {
      await saveCast(value && (value.actors.length || value.world) ? value : null);
      edit(false);
    } catch (e) { fail(String(e)); } finally { save(false); }
  };
  const worlds = profiles?.filter(p => p.worldHook?.trim()) ?? [];
  const invalid = !profiles || draft.actors.some(a => a.writeForActor && !a.direction.trim());
  return <div className="space-y-3 text-xs">
    <div className="flex items-center gap-2 flex-wrap">
      <strong>{editing ? "选择本剧演员" : "本剧演员" + (actors.length ? " · " + actors.length : "")}</strong>
      {!editing && actors.slice(0, 4).map(a => <span key={a.actorId} className="ui-badge">
        {a.originalRole ? a.originalRole.name + " · 本人" : a.stageName}{a.writeForActor ? " · 写戏" : ""}</span>)}
      {!editing && actors.length > 4 && <span>另 {actors.length - 4} 人</span>}
      {!editing && <button className={button} disabled={locked} onClick={() => { edit(true);pick(!actors.length); }}>
        {actors.length ? "调整班底" : "＋ 邀请演员或角色"}</button>}
      {!actors.length && !editing && <span className={muted}>可跳过，也能跨 IP 邀请多人</span>}
      {!!actors.length && !editing && <span className={muted}>开篇后到「④ 资产 → 选角与定妆」分配角色</span>}
      {!editing && cast?.world && <span className={muted}>背景 · {cast.world.name}</span>}
    </div>
    {editing && <div className="rounded-lg border border-[var(--studio-border)] p-3 space-y-3">
      {!profiles && !error && <p>正在读取演员…</p>}
      {profiles?.some(p => p.members.length) && <>
        <button className={button} disabled={locked} onClick={() => pick(true)}>从 IP 库选演员或角色</button>
        {picking && createPortal(<CastDirectory profiles={profiles} reload={async () => setProfiles(await ipVaultService.listProfiles())}
          picker={{initial:draft.actors,finish:actors => {
            pick(false);
            if (actors) update(p => ({...p,actors}));
            else if (!draft.actors.length && !cast) edit(false);
          }}}/>, document.body)}
      </>}
      {profiles && <CastPicker profiles={profiles} value={draft.actors} disabled={locked}
        onChange={actors => update(p => ({ ...p, actors }))}/>}
      {profiles && !profiles.some(p => p.members.length) &&
        <button className={button} onClick={() => open(true, "actors")}>打开演员库建档</button>}
      {(worlds.length > 0 || draft.world) && <div className="space-y-2">
        <label className="flex items-center gap-3">故事背景
          <select className="ui-input text-xs max-w-xs" disabled={locked} value={draft.world?.ipId ?? ""}
            onChange={e => {
              const p = worlds.find(w => w.id === e.target.value);
              update({ ...draft, world: p ? { ipId: p.id, name: p.name, hook: p.worldHook } : null });
            }}>
            <option value="">用新故事的背景</option>
            {worlds.map(p => <option key={p.id} value={p.id}>沿用《{p.name}》的背景</option>)}
          </select>
        </label>
        {draft.world && <p className={muted + " max-h-24 overflow-auto"}>{draft.world.hook}</p>}
      </div>}
      <div className="flex gap-2 flex-wrap items-center">
        <span className={muted}>只选角不改故事。原作角色、写戏要求与选中的背景会交给作者。</span>
        <button className={button + " ml-auto"} disabled={saving} onClick={() => { edit(false); fail(""); }}>取消</button>
        <button className={button + " ui-btn--primary"} disabled={locked || invalid}
          onClick={() => void commit(draft)}>完成选择</button>
      </div>
    </div>}
    {!editing && changed && <div className={muted}>戏路或背景已变化，请更新方案或问答。
      <button className={button} disabled={locked} onClick={() => void commit(original)}>恢复原方案的班底和背景</button>
    </div>}
    {error && <p role="alert">{error}</p>}
  </div>;
}
