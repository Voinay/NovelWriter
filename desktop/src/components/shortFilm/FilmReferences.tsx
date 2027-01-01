/** 单镜独立的用图与音色意图。场记完整保留，旧稿可自动推断或显式覆盖。 */
import { useI18n } from "../../i18n";
import type { FilmCoreAsset, FilmShotReferenceIntent, FilmShotVisualRef, FilmStoryboardShot } from "../../types/filmProduction";

type Props = {
  shot: FilmStoryboardShot;
  core: FilmCoreAsset[];
  change: (patch: Partial<FilmStoryboardShot>) => void;
};

const toggle = (list: string[], item: string) => list.includes(item) ? list.filter(k=>k!==item) : [...list,item];

// 只计算界面选项标识。选中后仍使用原始引用，交付前由 Rust 统一校验。
function referenceOptions(core: FilmCoreAsset[]) {
  const state = (v: FilmShotVisualRef | FilmCoreAsset) => v.stateLabel?.trim() || "";
  function resolve(v: FilmShotVisualRef) {
    const key = v.assetKey.trim();
    if (!key || key.startsWith("@drama{")) return;
    const exact = core.filter(a=>a.assetKey.trim() === key);
    const matches = exact.length ? exact : core.filter(a=>a.name.trim() === key || a.existingAssetRef?.trim() === key);
    if (matches.length === 1) return matches[0];
    if (!state(v)) return;
    const selected = matches.filter(a=>state(a) === state(v));
    return selected.length === 1 ? selected[0] : undefined;
  }
  function id(v: FilmShotVisualRef) {
    const card = resolve(v);
    return card ? String(core.indexOf(card)) : JSON.stringify([v.assetKey.trim(), state(v)]);
  }
  function label(v: FilmShotVisualRef) {
    const card = resolve(v);
    return card ? [card.name.trim(), state(card)].filter(Boolean).join(" · ") : v.assetKey;
  }
  return {resolve, id, label};
}

export function FilmReferences({shot,core,change}: Props) {
  const {t} = useI18n();
  const intent = shot.referenceIntent;
  const refs = intent?.visualRefs ?? [];
  const speakers = [...new Set(shot.dialogue.filter(d=>d.line.trim()).map(d=>d.speaker.trim()).filter(Boolean))];
  const defaultVoices = speakers.filter(n=>shot.dialogue.some(d=>d.speaker.trim()===n && !["voice_over","phone_or_speaker"].includes(d.delivery ?? "")));
  const voices = intent?.voiceRefSpeakers ?? defaultVoices;
  const update = (patch: Partial<FilmShotReferenceIntent>) => change({referenceIntent:{
    visualRefs:refs,voiceOnlySpeakers:[],voiceRefSpeakers:voices,setDressing:[],...intent,...patch,
  }});
  const {resolve,id,label} = referenceOptions(core);
  const chosenIds = new Set(refs.map(id));
  const candidates = new Map<string,FilmShotVisualRef>();
  const add = (v: FilmShotVisualRef) => candidates.set(id(v),v);
  for (const a of core) add({
    assetKey:a.assetKey, stateLabel:a.stateLabel, required:true,
    role:a.stateLabel?.trim()?"state_anchor":a.kind==="location"?"location":a.kind==="prop"?"key_prop":"subject",
  });
  for (const [items,role] of [[shot.characters,"subject"],[shot.locations,"location"],[shot.props,"key_prop"]] as const) {
    for (const k of items.map(v=>v.trim()).filter(Boolean)) {
      if (core.some(c=>c.name.trim()===k || c.assetKey.trim()===k) || intent?.voiceOnlySpeakers?.includes(k)) continue;
      const item = {assetKey:k,role,required:true};
      if (!candidates.has(id(item))) add(item);
    }
  }
  for (const v of refs) add(v);
  const mode = refs.length ? t("按清单","Selected") : intent?.noVisualRefsNeeded ? t("不用附图","No images") : t("自动判断","Automatic");
  return <details className="mt-3">
    <summary className="cursor-pointer">{t("本镜参考图","Shot references")} · {mode}
      {refs.length>0 && " · "+refs.map(label).join("、")}</summary>
    <div className="mt-2 space-y-3">
      <p>{t("默认自动安排。勾选后只使用所选图。单独填写的素材 ID 始终保留。","Automatic by default. Selecting images replaces automatic choices. Explicit asset IDs are always kept.")}</p>
      <div className="flex flex-wrap gap-2">
        <button type="button" className="ui-btn" onClick={()=>update({visualRefs:[],noVisualRefsNeeded:false})}>{t("恢复自动用图","Use automatic images")}</button>
        <button type="button" className="ui-btn" onClick={()=>update({visualRefs:[],noVisualRefsNeeded:true})}>{t("不额外附图","No additional images")}</button>
      </div>
      <div className="flex flex-wrap gap-3">
        {Array.from(candidates,([option,v])=>{
          const chosen=chosenIds.has(option);
          const name=label(v);
          const card=resolve(v);
          const protectedRef = card?.importance?.trim() === "single_shot_key" || card?.importance?.trim() === "explicit_binding";
          const different = chosen && v.stateLabel?.trim() && v.stateLabel.trim() !== card?.stateLabel?.trim();
          return <div key={option} className="flex flex-wrap gap-2 items-center">
            <label title={v.reason ?? name}>
            <input type="checkbox" checked={chosen} onChange={()=>{
              const next=chosen?refs.filter(x=>id(x)!==option):[...refs,{...v,required:true}];
              update({visualRefs:next,noVisualRefsNeeded:!next.length});
            }}/> {name}
            </label>
            {chosen && (protectedRef ? <span>{t("关键参考","Key reference")}</span> :
              <select aria-label={t("用图优先级","Priority")+" · "+name} className="ui-select w-auto" value={v.required?"required":"optional"}
                onChange={e=>update({visualRefs:refs.map(x=>id(x)===option?{...x,required:e.target.value==="required"}:x)})}>
                <option value="required">{t("必选","Required")}</option>
                <option value="optional">{t("可选","Optional")}</option>
              </select>)}
            {different && <span className="text-[var(--studio-warn)]">{t("本镜状态","Shot state")} · {v.stateLabel}</span>}
            {different && card && <button type="button" className="ui-btn" onClick={()=>{
              const detail=card.name+"（"+v.stateLabel+"）";
              const prior=intent?.stateTransition?.trim() ?? "";
              update({visualRefs:refs.map(x=>id(x)===option?{...x,stateLabel:card.stateLabel}:x),
                stateTransition:prior.includes(detail)?prior:[prior,detail].filter(Boolean).join("，")});
            }}>{t("保留此卡，状态写进动作","Keep card and describe action")}</button>}
          </div>;
        })}
      </div>
      {!!speakers.length && <div className="flex flex-wrap gap-3">
        <span>{t("如交付已有音色，附带以下声纹","If voice samples are included, use")}</span>
        {speakers.map(n=><label key={n}><input type="checkbox" checked={voices.includes(n)}
          onChange={()=>update({voiceRefSpeakers:toggle(voices,n)})}/> {n}</label>)}
      </div>}
      {intent && <label className="block">{t("画面中的状态变化","State transition")}
        <input className="ui-input w-full mt-1" value={intent.stateTransition ?? ""} onChange={e=>update({stateTransition:e.target.value})}/></label>}
    </div>
  </details>;
}
