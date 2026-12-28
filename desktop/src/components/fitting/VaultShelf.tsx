/** 书架仅按需打开，收录作品和签约单人都是独立操作。 */
import { CollectButton } from "./CollectButton";
import { actorKey, match, workKey, type Entry, type Show } from "./vaultIndex";

type Props = {
  shows: Show[]; entries: Entry[]; query: string; sign: boolean;
  go: (key: string) => void; done: (id: string, actor?: string) => Promise<void>;
};

/** 同名书籍附来源编号，查找角色时保留其所属作品。 */
export function VaultShelf({ shows, entries, query, sign, go, done }: Props) {
  const list = shows.filter(s => !s.draft && !s.error && match(query, s.title, s.slug, ...s.roles.map(r => r.name)));
  return <section className="space-y-4 text-sm">
    <h2 className="font-semibold">{sign ? "从作品签约演员" : "从书架收录作品"}</h2>
    <p className="text-xs text-[var(--studio-text-muted)]">收录作品保留背景与角色表。签约只添加选中的演员。</p>
    {!list.length && <p>没有匹配的作品或角色。</p>}
    {list.map(s => {
      const ip = entries.find(e => e.kind === "work" && e.show === s)?.ip;
      const all = match(query, s.title, s.slug);
      return <details key={s.slug} open={sign || !all} className="rounded-xl border border-[var(--studio-border)] p-3">
        <summary className="cursor-pointer"><strong>{s.title}</strong> · {s.roles.length} 个角色
          {list.some(o => o !== s && o.title === s.title) && " · " + s.slug}
          <span className="float-right">{ip ? <button onClick={e => {e.preventDefault();go(workKey(ip.id));}}>已收录 · 查看</button> :
            <CollectButton slug={s.slug} name={s.title} done={done}/>}</span>
        </summary>
        {!s.roles.length && <p className="mt-4 text-xs">暂无角色卡，生成角色卡后可单独签约。</p>}
        {s.roles.filter(r => !r.missing && (all || match(query,r.name))).map(r => {
          const actor = entries.find(e => e.kind === "actor" && e.actor?.sourceSlug === s.slug && e.actor.sourceRoleId === r.asset_id)?.actor;
          return <div key={r.asset_id} className="flex justify-between items-center pt-3">
            <span>{r.name}</span>
            {actor || r.actorId ? <button onClick={() => go(actorKey(actor?.actorId || r.actorId!))}>
              查看演员 · {actor?.title ?? r.stageName}</button> : <CollectButton slug={s.slug} name={r.name} roleId={r.asset_id} done={done}/>}
          </div>;
        })}
      </details>;
    })}
  </section>;
}
