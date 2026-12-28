/** 全局演员和本剧资产共享的定妆室。候选、垫图、正式发布分别确认。 */
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowLeft, Check, ImagePlus, RefreshCw, Sparkles } from "lucide-react";
import { callIpc } from "../../services/ipcService";
import { revealOrOpenExport } from "../../services/studioService";
import { readFileAsDataUrl } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";

type Props = { initialKey?: string; invitedId?: string; invitedIds?: string[]; slug?: string; ipId?: string; title: string; onClose: (changed: boolean) => void };
type Photo = { id: string; src: string };
type View = {
  key: string; version: string; images: Photo[];
  cards: { key: string; name: string; kind: string; prompt: string }[];
  candidates: { id: string; label: string }[];
  providers: { id: string; name: string }[];
  actors: { id: string; name: string; ip: string; role: string; source?: string; sourceRole?: string; booked?: string; voice: boolean; nonHuman: boolean }[];
  booking?: { stageName: string; actorId: string; roleName: string; performance: string; voice: string };
};
const names: Record<string, string> = {
  locked: "当前定妆", actor: "演员参考", parent: "基础形象", member: "演员", member_alt: "第二形态",
  variant: "造型 / 状态", scene: "场景", prop: "道具", product: "商品", character: "角色",
};
const btn = "ui-btn px-3 py-2 text-xs justify-center";
const primary = btn + " ui-btn--primary";
const input = "ui-input text-xs w-full";
const muted = "text-[var(--studio-text-muted)] text-xs leading-relaxed";
const err = (e: unknown) => e instanceof Error ? e.message : String(e);

/** 全屏覆盖原有工作区，保留来源页；离开时不会取消已提交的单次生成。 */
export function FittingRoom({ slug, ipId, title, onClose, initialKey, invitedId, invitedIds }: Props) {
  const toast = useStudioStore(s => s.pushToast);
  const [room, setRoom] = useState<View>();
  const [busy, setBusy] = useState(false);
  const [notice, notify] = useState("");
  const [prompt, edit] = useState("");
  const [filter, search] = useState("");
  const [actor, chooseActor] = useState("");
  const [confirmed, setConfirmed] = useState<string[]>([]);
  const pending = invitedIds?.filter(id => !confirmed.includes(id));
  const [voice, chooseVoice] = useState("");
  const [photo, choose] = useState<Photo>();
  const [refs, setRefs] = useState<string[]>([]);
  const [size, setSize] = useState("1024x1024");
  const [model, setModel] = useState("gpt-image-2.5-sunburst");
  const [provider, setProvider] = useState("");
  const [confirm, ask] = useState("");
  const changed = useRef(false);
  const seq = useRef(0);
  const card = room?.cards.find(c => c.key === room.key);
  const selected = room?.actors.find(m => m.id === actor);
  const doubleRole = !!selected?.booked && selected.booked !== room?.key;
  const invoke = useCallback(async <T,>(op: string, args: object) =>
    (await callIpc<T>(op === "generate" ? "fitting_generate_cmd" : "fitting_cmd", { action: { slug, ipId, op, ...args } })).data,
  [slug, ipId]);
  const load = useCallback(async (key = "", preview = "", keep = false) => {
    const turn = ++seq.current;
    try {
      const view = await invoke<View>("view", { key });
      if (turn !== seq.current) return;
      view.actors = view.actors.filter(m =>
        (!m.source || m.source !== slug || m.sourceRole === view.key));
      setRoom(view);
      const c = view.cards.find(item => item.key === view.key);
      if (!keep) edit(c?.prompt ?? "");
      search("");
      chooseActor((!initialKey || view.key === initialKey) && !changed.current && !view.booking && view.actors.some(a => a.id === invitedId) ? invitedId ?? "" : "");
      chooseVoice("");
      setProvider(old => view.providers.find(p => p.id === old)?.id ?? view.providers.find(p => p.id.startsWith("studio-"))?.id ?? "");
      const first = view.images.find(i => i.id === "actor") ?? view.images.find(i => i.id === "parent") ?? view.images[0];
      setRefs(first ? [first.id] : []);
      choose(view.images[0]);
      ask("");
      if (preview) {
        const src = await invoke<string>("preview", { key, version: view.version, candidate: preview });
        if (turn === seq.current) choose({ id: preview, src });
      }
    } catch (e) { if (turn === seq.current) notify(err(e)); }
  }, [invoke, invitedId, slug, initialKey]);
  useEffect(() => {
    void load(initialKey);
    const active = seq; return () => { active.current++; };
  }, [load, initialKey]);
  const refresh = async () => {
    notify("");
    await load(room?.key, "", true);
  };
  const act = async (op: string, file?: File, candidate = photo?.id) => {
    if (!room || busy) return;
    const ticket = seq.current;
    const label = card?.name;
    setBusy(true);
    ask("");
    notify(op === "generate" ? "生成中，可返回继续创作。结果只进入候选区。" : "");
    try {
      const data = file ? (await readFileAsDataUrl(file)).split(",")[1] : undefined;
      const result = await invoke<string>(op, { key: room.key, version: room.version, actor, voice, doubleRole, candidate, data, prompt, size, model, provider, refs });
      if (ticket !== seq.current) {
        if (op === "generate") toast("success", `${label} 的候选图已就绪`);
        return;
      }
      if (op === "export") {
        notify(`已导出至 ${result}`);
        await revealOrOpenExport(result, true);
      } else if (op === "preview") choose({ id: candidate!, src: result });
      else {
        const added = op === "upload" || op === "generate";
        if (op === "cast") setConfirmed(ids => [...ids, actor]);
        changed.current ||= !added;
        notify(added ? "已存为候选，确认定妆后才生效" : op === "release" ? "已解除选角，保留本剧素材" : op === "cast" ? "选角已确认。旧分镜和已生成视频保留，请复核造型与声音。" : "已锁定，原图可从历史中找回");
        await load(room.key, added ? result : "", true);
      }
    } catch (e) {
      if (ticket === seq.current) notify(err(e));
      else toast("error", err(e));
    } finally { setBusy(false); }
  };
  const toggle = (id: string) => {
    ask("");
    setRefs(old => old.includes(id) ? old.filter(r => r !== id) : [...old, id]);
  };
  const options = [...(room?.images.map(p => ({ id: p.id, label: names[p.id] })) ?? []), ...(room?.candidates ?? [])];
  const line = confirm === "generate" ? `将向 CCCAPI 提交 1 次，包含 ${refs.length} 张参考图，可能产生费用。失败不重试。`
    : confirm === "release" ? "移除该角色的演员署名和表演提示？已定妆的本剧形象、声音与成片保留。"
    : confirm === "cast" ? `${doubleRole ? "这位演员已在本剧出演其他角色。要保留原角色并一人分饰多角吗？" : ""}确认由 ${selected?.name} 饰 ${card?.name}？保留本剧已锁定的形象和服装，${voice === "actor" ? "替换本角色的参考声纹" : "沿用当前声音"}。演员图将用于后续定妆参考。`
    : ipId ? "更新全局形象，仅影响今后引用。已创建的项目保持不变。" : "仅更新本剧的这一张图。关联镜头需要复核。";
  return createPortal(<section role="dialog" aria-modal="true" aria-label="定妆室"
    className="fixed inset-0 z-[70] flex flex-col bg-[var(--studio-bg)] text-[var(--studio-text)]">
    <header className="px-5 py-3 flex gap-4 items-center border-b border-[var(--studio-border)]">
      <button className={btn} disabled={busy && !notice.startsWith("生成中")} onClick={() => onClose(changed.current)}><ArrowLeft size={14}/>返回</button>
      <h1 className="serif-heading font-semibold text-lg">定妆室</h1>
      <span className="text-xs px-3 py-1 rounded-full bg-[var(--studio-accent-soft)]">{ipId ? "全局 IP · 只影响新引用" : "本剧造型 · 不改演员档案"} · {title}</span>
      <button className={btn + " ml-auto"} disabled={busy} onClick={() => void refresh()}><RefreshCw size={14}/>同步素材</button>
      {ipId && card?.kind.startsWith("member") && <button className={btn} disabled={busy} onClick={() => void act("export")}>导出演员素材</button>}
    </header>
    {notice && <div className="text-xs px-6 py-2 break-all bg-[var(--studio-accent-soft)]" role="status">{notice}</div>}
    {room && card && <div className="grid flex-1 min-h-0 grid-cols-[minmax(145px,18%)_1fr_minmax(290px,27%)]">
      <nav className="ui-scroll overflow-auto px-3 py-5 space-y-1 border-r border-[var(--studio-border)]">
        <p className={muted + " px-2 pb-2"}>资产 · {room.cards.length}</p>
        {room.cards.map(c => <button key={c.key} disabled={busy} aria-pressed={c.key === room.key} onClick={() => { notify(""); void load(c.key); }}
          className={`block text-left w-full p-2 rounded-lg text-sm hover:bg-[var(--studio-elevated)] ${c.key === room.key ? "bg-[var(--studio-accent-soft)] font-semibold" : ""}`}>
          <span className={muted + " block"}>{names[c.kind]}</span>{c.name}
        </button>)}
      </nav>
      <main className="min-w-0 flex flex-col p-5 gap-3">
        <div className="flex items-center justify-between"><h2 className="serif-heading text-xl">{card.name}</h2>
          <span className={muted}>{room.booking && `${room.booking.stageName} 饰 ${room.booking.roleName} · `}{photo ? names[photo.id] ?? "候选图" : "未定妆"}</span></div>
        <div className="flex-1 min-h-0 flex items-center justify-center rounded-xl bg-[var(--studio-elevated)]">
          {photo ? <img className="object-contain w-full h-full" src={photo.src} alt={card.name}/> : <p className={muted}>上传参考图、从演员库选角，或生成首张候选图</p>}
        </div>
        <div className="flex flex-wrap gap-2 overflow-auto max-h-32">
          {options.map((item, i) => <button key={item.id} disabled={busy}
            className={btn + (photo?.id === item.id ? " bg-[var(--studio-accent-soft)]" : "")}
            onClick={() => { ask(""); const existing = room.images.find(p => p.id === item.id); if (existing) choose(existing); else void act("preview", undefined, item.id); }}>
            {room.images.find(p => p.id === item.id) && <img alt="" className="size-8 object-cover" src={room.images.find(p => p.id === item.id)?.src}/>}
            {item.label}{i >= room.images.length && ` · ${room.candidates.length - i + room.images.length}`}
          </button>)}
        </div>
        <div className="flex flex-wrap gap-2">
          <label className={btn + " cursor-pointer"}><ImagePlus size={14}/>上传候选
            <input hidden type="file" accept="image/png,image/jpeg,image/webp" disabled={busy} onChange={e => {
              const file = e.target.files?.[0]; e.target.value = "";
              if (file && file.size <= 16 * 1024 * 1024) void act("upload", file);
              else if (file) notify("请选择 16 MB 以内的图片");
            }}/>
          </label>
          {photo && <button className={btn} disabled={busy || (!refs.includes(photo.id) && refs.length >= 4)} onClick={() => toggle(photo.id)}>{refs.includes(photo.id) ? "移出参考" : "加入参考"}</button>}
          <button className={primary + " ml-auto"} disabled={busy || !photo || photo.id === "locked"} onClick={() => ask("lock")}><Check size={14}/>{ipId ? "设为全局形象" : "锁定本剧造型"}</button>
        </div>
      </main>
      <aside className="ui-scroll overflow-auto border-l border-[var(--studio-border)] p-4 bg-[var(--studio-surface)]">
        <fieldset disabled={busy || !!confirm} className="space-y-3 text-xs">
          {card.kind === "character" && <>
            <label className="block font-semibold">本剧选角 · {card.name}</label>
            <input type="search" aria-label="查找演员" className={input} placeholder="搜艺名、作品或来源角色"
              value={filter} onChange={e => { search(e.target.value); chooseActor(""); chooseVoice(""); }}/>
            <select aria-label="演员" className={input} value={actor} onChange={e => { chooseActor(e.target.value); chooseVoice(""); }}>
              <option value="">{room.booking?.stageName ?? "可选，沿用普通短剧角色"}</option>
              {room.actors.filter(a => [a.name,a.ip,a.role].some(v => v?.toLowerCase().includes(filter.trim().toLowerCase()))).sort((a, b) => Number(!!pending?.includes(b.id)) - Number(!!pending?.includes(a.id)))
                .map(m => <option key={m.id} value={m.id}>{pending?.includes(m.id) ? "拟邀 · " : ""}{m.name} · {m.ip}
                  {room.actors.some(other => other.id !== m.id && other.name === m.name) ? " · " + m.id.slice(-6) : ""}
                  {m.nonHuman ? " · 非人" : ""}</option>)}
            </select>
            {selected && <>
              {doubleRole && <p className={muted}>已出演本剧其他角色，继续将一人分饰多角。</p>}
              <select aria-label="声纹选择" className={input} value={voice} onChange={e => chooseVoice(e.target.value)}>
                <option value="">请选择本剧声音</option><option value="keep">保留本剧现有声音</option>
                <option value="actor" disabled={!selected.voice}>{selected.voice ? "使用演员锁定声纹" : "演员未锁声纹"}</option>
              </select>
              <button className={btn + " w-full"} disabled={!voice} onClick={() => ask("cast")}>确认选角与保留当前造型</button>
            </>}
            {room.booking && <button className={btn} onClick={() => ask("release")}>解除选角并保留本剧素材</button>}
            {room.booking?.performance && <p className={muted}>{room.booking.performance}</p>}
            <hr className="border-[var(--studio-border)]"/>
          </>}
          <label className="font-semibold block">CCCAPI · 单次生图</label>
          {room.providers.length ? <select aria-label="渠道" className={input} value={provider} onChange={e => setProvider(e.target.value)}>
            <option value="">请选择 CCCAPI 接入源</option>{room.providers.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select> : <p className={muted}>在模型中心添加 https://api.cccapi.cn/v1 并配置密钥。上传和定妆无需密钥。</p>}
          <input aria-label="模型" className={input} value={model} onChange={e => setModel(e.target.value)}/>
          <select className={input} aria-label="尺寸" value={size} onChange={e => setSize(e.target.value)}>
            {["1024x1024", "1024x1536", "1536x1024"].map(s => <option key={s}>{s}</option>)}
          </select>
          <p className={muted}>按选取顺序发送 {refs.length}/4 张参考图</p>
          {refs.map((id, i) => <button className={btn} key={id} onClick={() => toggle(id)}>{i + 1} · {options.find(x => x.id === id)?.label} ×</button>)}
          <textarea aria-label="定妆提示词" className={input + " leading-relaxed"} rows={8} value={prompt} onChange={e => edit(e.target.value)}/>
          <button disabled={!provider || !model.trim() || !prompt.trim()} className={primary + " w-full"} onClick={() => ask("generate")}><Sparkles size={14}/>生成 1 张候选图</button>
        </fieldset>
      </aside>
    </div>}
    {confirm && <div className="absolute inset-0 flex items-center justify-center bg-black/30">
      <div className="ui-card max-w-md p-6 space-y-4"><p className="text-sm leading-relaxed">{line}</p>
        <div className="flex justify-end gap-2"><button className={btn} onClick={() => ask("")}>取消</button><button className={primary} onClick={() => void act(confirm)}>确认</button></div>
      </div>
    </div>}
  </section>, document.body);
}
