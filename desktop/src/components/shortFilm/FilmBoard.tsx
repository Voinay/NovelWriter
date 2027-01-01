/** 导演稿按摄影镜头编辑。仅显式执行「衔接时码」才移动后续镜头。 */
import {FilmReferences} from "./FilmReferences";
import {useState} from "react";
import {useI18n} from "../../i18n";
import type {FilmCoreAsset, FilmProductionState, FilmStoryboardShot as Shot, FilmShotDialogueLine} from "../../types/filmProduction";
import {filmProduction as api} from "../../services/filmProductionService";
import {FilmHistory} from "./FilmHistory";
import {useFilmUnsaved} from "./useFilmWorkspace";
import type {Submit} from "./useProduction";

const round = (s:number) => Math.round(s * 1000) / 1000;
function emptyShot(number:number,start:number):Shot {
  return {shotId:"manual-" + crypto.randomUUID(),shotNumber:number,startSec:start,endSec:start,durationSec:0,
    visualAction:"",dialogue:[],characters:[],locations:[],props:[],assetRefs:[],sceneHeading:"",
    cameraMovement:"",shotSize:"",transition:"",subtitleText:"",ambientSfx:"",musicCue:""};
}

function stitchShots(shots:Shot[]) {
  let cursor = 0;
  return shots.map(s => {
    const startSec = cursor;
    const durationSec = Math.max(0, round(s.endSec-s.startSec));
    cursor = round(cursor+durationSec);
    return {...s,startSec,endSec:cursor,durationSec};
  });
}

function ShotEditor({shot:s, core, change}: {shot:Shot;core:FilmCoreAsset[];change:(v:Partial<Shot>)=>void}) {
  const {t} = useI18n();
  const line = (i:number, patch:Partial<FilmShotDialogueLine>) =>
    change({dialogue:s.dialogue.map((v,index) => i === index ? {...v,...patch} : v)});
  const field = (k: "sceneHeading"|"shotSize"|"cameraMovement"|"transition"|"ambientSfx"|"musicCue"|"subtitleText"|"directorNote", label:string) =>
    <label className="min-w-0">{label}<input className="ui-input w-full mt-1" value={s[k] ?? ""} onChange={e=>change({[k]:e.target.value})}/></label>;
  const clock = (k:"startSec"|"endSec", label:string) => <label>{label}
    <input type="number" step="0.001" min={0} className="ui-input w-full mt-1" value={s[k]} onChange={e=> {
      const next = {...s,[k]:Number(e.target.value)};
      change({...next,durationSec:round(next.endSec-next.startSec)});
    }}/></label>;
  const list = (k:"characters"|"locations"|"props"|"assetRefs", label:string) =>
    <label>{label}<input className="ui-input w-full mt-1" value={s[k].join("、")}
      onChange={e=>change({[k]:e.target.value.split(/[、,，\n]/)})}/></label>;
  return <div className="space-y-3 text-xs">
    <div className="grid gap-2 grid-cols-2 lg:grid-cols-4">
      {clock("startSec",t("起点（秒）","Start (s)"))}{clock("endSec",t("终点（秒）","End (s)"))}
      {field("shotSize",t("景别","Shot size"))}{field("cameraMovement",t("摄影","Camera"))}
    </div>
    <textarea className="ui-textarea w-full text-sm leading-6" rows={3} value={s.visualAction} placeholder={t("画面与动作","Visual action")}
      onChange={e=>change({visualAction:e.target.value})}/>
    {s.dialogue.map((d,i)=><div key={i} className="flex gap-2 flex-wrap">
      <input className="ui-input w-24" value={d.speaker} placeholder={t("说话人","Speaker")} onChange={e=>line(i,{speaker:e.target.value})}/>
      <select aria-label={t("发声方式","Delivery")} className="ui-select w-auto" value={d.delivery || "on_screen"} onChange={e=>line(i,{delivery:e.target.value})}>
        <option value="on_screen">{t("画内","On screen")}</option><option value="off_screen">{t("画外","Off screen")}</option>
        <option value="voice_over">{t("旁白","Narration")}</option><option value="phone_or_speaker">{t("设备传声","Device")}</option>
        {d.delivery && !["on_screen","off_screen","voice_over","phone_or_speaker"].includes(d.delivery) && <option>{d.delivery}</option>}
      </select>
      <input className="ui-input w-32" value={d.vocalNote || ""} placeholder={t("语气","Tone")} onChange={e=>line(i,{vocalNote:e.target.value})}/>
      <textarea rows={2} className="ui-textarea min-w-48 flex-1" value={d.line} placeholder={t("台词","Line")} onChange={e=>line(i,{line:e.target.value})}/>
      <button className="ui-btn text-xs" onClick={()=>change({dialogue:s.dialogue.filter((_,n)=>n!==i)})}>{t("移除","Remove")}</button>
    </div>)}
    <button className="ui-btn text-xs" onClick={()=>change({dialogue:[...s.dialogue,{speaker:"",line:"",delivery:"on_screen"}]})}>＋ {t("添加台词","Add line")}</button>
    <div className="grid gap-2 sm:grid-cols-2">
      {field("ambientSfx",t("环境与音效","Ambience and effects"))}{field("musicCue",t("配乐提示","Music cue"))}
    </div>
    <details>
      <summary className="cursor-pointer">{t("场景、转场、字幕与素材","Scene, transition, subtitles and assets")}</summary>
      <div className="mt-3 grid gap-2 sm:grid-cols-2">
        {field("sceneHeading",t("场次","Scene"))}{field("transition",t("转场","Transition"))}
        {field("subtitleText",t("字幕","Subtitle"))}{field("directorNote",t("导演备注","Director’s note"))}
        {list("characters",t("出镜人物","Characters"))}{list("locations",t("场景","Locations"))}
        {list("props",t("道具","Props"))}{list("assetRefs",t("素材 ID（逗号分隔）","Asset IDs, comma separated"))}
      </div>
      <FilmReferences shot={s} core={core} change={change}/>
    </details>
  </div>;
}

export function FilmBoard({state,submit,canGenerate,next}: {
  state: FilmProductionState; submit:Submit; canGenerate:boolean; next:()=>void;
}) {
  const {t} = useI18n();
  const board = state.activeStoryboard!;
  const [shots, set] = useState(board.shots);
  const [title, rename] = useState(board.title);
  const [plan, edit] = useState(board.directorPlan);
  const dirty = plan !== board.directorPlan || title !== board.title || JSON.stringify(shots) !== JSON.stringify(board.shots);
  useFilmUnsaved(dirty);
  const warnings = board.lintWarnings;
  const swap = (a:number, b:number) => {
    const copy = [...shots];
    [copy[a], copy[b]] = [copy[b], copy[a]];
    set(stitchShots(copy));
  };
  const save = () => submit(()=>api.saveShots({slug:state.slug,title,directorPlan:plan,coreAssets:board.coreAssets,
    guard:{expectedRev:board.storyboardRev,expectedContentSha256:board.contentSha256},
    shots:shots.map((s,i)=>({...s,shotNumber:i+1,characters:s.characters.filter(Boolean),props:s.props.filter(Boolean),
      locations:s.locations.filter(Boolean),assetRefs:s.assetRefs.filter(Boolean)}))}),t("保存并检查分镜…","Saving and checking…"));
  return <div className="space-y-3">
    <section className="ui-card p-4 space-y-3 text-sm">
      <div className="flex flex-wrap gap-2 items-center">
        <input className="ui-input flex-1" aria-label={t("分镜标题","Title")} value={title} onChange={e=>rename(e.target.value)}/>
        <b>v{board.storyboardRev} · {shots.length} {t("镜","shots")} · {Math.max(0,...shots.map(s=>s.endSec))}s</b>
        <button className="ui-btn text-xs" disabled={!shots.length} onClick={()=>set(stitchShots(shots))}>{t("保留各镜时长并衔接时码","Close gaps, keep lengths")}</button>
      </div>
      <details><summary className="cursor-pointer">{t("导演取舍与视听安排","Direction notes")}</summary>
        <textarea className="ui-textarea w-full mt-2" rows={4} value={plan} onChange={e=>edit(e.target.value)}/>
      </details>
      <p className="text-xs">{dirty ? t("有未保存修改，保存后重新检查。","Save to refresh checks.") :
        t("检查提示","Checks") + " · " + warnings.length}</p>
      {board.parseWarnings.map((s,i)=><p className="text-xs" key={i}>{s}</p>)}
      {!dirty && warnings.filter(w=>!w.shotId).map((w,i)=><p key={i} className="text-[var(--studio-warn)]">{w.message}</p>)}
    </section>
    {shots.map((s,i)=>{
      const alerts = dirty ? [] : warnings.filter(w=>w.shotId === s.shotId);
      return <article key={s.shotId} className="ui-card p-4 space-y-3">
        <div className="flex gap-2 flex-wrap items-center text-xs">
          <b>{String(i+1).padStart(2,"0")} {s.startSec} – {s.endSec}s</b>
          <span className="flex-1 truncate">{s.sceneHeading}</span>
          <button className="ui-btn" disabled={!i} onClick={()=>swap(i,i-1)}>{t("上移","Up")}</button>
          <button className="ui-btn" disabled={i===shots.length-1} onClick={()=>swap(i,i+1)}>{t("下移","Down")}</button>
          <button className="ui-btn" onClick={()=>set(shots.filter((_,n)=>n!==i))}>{t("移除","Remove")}</button>
        </div>
        {alerts.map((w,k)=><p key={k} className="text-xs font-semibold text-[var(--studio-warn)]">
          {w.severity==="error" && <strong className="text-red-500">{t("请检查 · ","Check · ")}</strong>}{w.message}</p>)}
        <ShotEditor shot={s} core={board.coreAssets ?? []} change={patch=>set(shots.map((old,n)=>n===i?{...old,...patch}:old))}/>
      </article>;
    })}
    <div className="flex flex-wrap gap-2 items-center text-sm">
      <button className="ui-btn" onClick={()=>set([...shots,emptyShot(shots.length+1,shots.at(-1)?.endSec ?? 0)])}>{t("添加镜头","Add shot")}</button>
      {dirty && <button className="ui-btn" onClick={()=>{set(board.shots);edit(board.directorPlan);rename(board.title);}}>{t("撤销修改","Discard edits")}</button>}
      <button className="ui-btn ui-btn--primary" disabled={!dirty || !shots.length || !title.trim()} onClick={()=>void save()}>{t("保存并检查","Save and check")}</button>
      <button className="ui-btn" disabled={dirty || state.staleness.storyboardStaleForScript} onClick={next}>{t("前往交付","Delivery")}</button>
    </div>
    <FilmHistory kind="storyboard" state={state} submit={submit} disabled={dirty} canGenerate={canGenerate}/>
  </div>;
}
