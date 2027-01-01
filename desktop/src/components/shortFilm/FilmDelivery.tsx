/** 仅导出所选版本和材料，不生成图、音、视频，不触发商业批准。 */
import { PostDelivery } from "../export/PostDelivery";
import { confirmFilm } from "./filmConfirm";
import { useMemo, useState } from "react";
import { FilmPreflight, ReferenceList } from "./FilmPreflight";
import { useFilmPreflight } from "./useFilmPreflight";
import { useI18n } from "../../i18n";
import type {FilmProductionState} from "../../types/filmProduction";
import {filmProduction as api, type DeliveryFormat} from "../../services/filmProductionService";
import {revealOrOpenExport} from "../../services/studioService";
import type {useProduction} from "./useProduction";

const targets = [["minimax_h3","MiniMax H3"],["happywan","HappyWan"],["seedance_2_0","Seedance 2.0"],["seedance_2_5","Seedance 2.5"]];
export function FilmDelivery({state,production,rev,commercial}:{
  state:FilmProductionState; production:ReturnType<typeof useProduction>; rev:number; commercial:boolean;
}) {
  const {t} = useI18n();
  const script = state.activeScript!;
  const board = state.activeStoryboard;
  const ready = !!board && !state.staleness.storyboardStaleForScript;
  const [format, choose] = useState<DeliveryFormat>(ready ? "canvas" : "script");
  const [aspect, frame] = useState("9:16");
  const [dialect, model] = useState("minimax_h3");
  const [resolution, chooseResolution] = useState("");
  const [visualStyle, setStyle] = useState("");
  const [localSound, setLocalSound] = useState(false);
  const [assets, cast] = useState(true);
  const [voices, voice] = useState(false);
  const [music, score] = useState(false);
  const [adapt, convert] = useState(false);
  const [error, explain] = useState("");
  const {receipt} = production;
  const full = format !== "script";
  const request = useMemo(() => ({slug:state.slug,commissionRev:rev,scriptRev:script.scriptRev,scriptSha:script.contentSha256,
      storyboardRev:full?board?.storyboardRev:undefined,storyboardSha:full?board?.contentSha256:undefined,format,aspect,
      options:{visualStyle:full ? visualStyle.trim() : "",resolution:full ? resolution : "",
        localSound:format==="canvas" && localSound},
      dialect,assets:full && assets,voices:full && assets && voices,music:full && music,adapt:full && adapt}),
    [state.slug,rev,script.scriptRev,script.contentSha256,full,board?.storyboardRev,board?.contentSha256,
      format,aspect,dialect,assets,voices,music,adapt,visualStyle,resolution,localSound]);
  const stale = state.staleness.scriptStaleForSelection || state.staleness.briefOutdated;
  const preview = useFilmPreflight(request, full && ready && !stale);
  const disabled = stale || (full && (!ready || !preview.plan)) || !!production.busy;
  const send = async () => {
    if (disabled) return;
    if (request.adapt && !await confirmFilm(t, t("将分镜与引用标签发给已配置的文本模型转写，可能计费。继续吗？","Send shots and references to your text model? Charges may apply."))) return;
    explain("");
    void production.submit(()=>api.export(request), t("正在核对版本并打包…","Verifying revisions and packaging…"));
  };
  return <section className="ui-card p-5 space-y-4 text-sm">
    <h3 className="font-semibold">{script.title} · {t("剧本","Script")} v{script.scriptRev}
      {full && board && " · " + t("分镜","Shots") + " v" + board.storyboardRev + " · " + board.totalDurationSec + "s"}</h3>
    {commercial && <p>{t("短片工作稿独立导出，不改变商业审批。","Working copy only. Campaign approval remains separate.")}</p>}
    <div className="flex flex-wrap gap-2">
      {(["script","standard","canvas"] as const).map(id=><button key={id}
        className={"ui-btn " + (format===id ? "ui-btn--primary":"")} disabled={id!=="script"&&!ready} onClick={()=>choose(id)}>
        {id==="script"?t("只交剧本","Script only"):id==="standard"?t("通用交付包","Standard pack"):"AI-Canvas"}</button>)}
    </div>
    {full && <>
      <div className="flex flex-wrap gap-3">
        <label>{t("画幅","Frame")} <select className="ui-select w-auto" value={aspect} onChange={e=>frame(e.target.value)}>
          {["9:16","16:9","3:4","4:3","1:1"].map(a=><option key={a}>{a}</option>)}</select></label>
        <label>{t("目标模型","Video model")} <select className="ui-select w-auto" value={dialect} onChange={e=>{model(e.target.value);chooseResolution("");}}>
          {targets.map(([k,n])=><option key={k} value={k}>{n}</option>)}</select></label>
        <label>{t("分辨率","Resolution")} <select className="ui-select w-auto" value={resolution}
          onChange={e=>chooseResolution(e.target.value)}>
          <option value="">{t("默认","Default")} · {dialect==="minimax_h3" ? "768P" : "1080p"}</option>
          {(dialect==="minimax_h3" ? ["480p","512p","768P","1080p","2K"] : ["480p","720p","1080p"])
            .map(r=><option key={r} value={r}>{r}</option>)}
        </select></label>
      </div>
      <label className="flex items-center gap-2">
        <span className="shrink-0">{t("交付画风","Visual style")}</span>
        <input className="ui-input flex-1 min-w-0" value={visualStyle} onChange={e=>setStyle(e.target.value)}
          placeholder={t("可选，留空沿用项目或委托中的画风","Optional, inherit from project or brief")}/>
      </label>
      <div className="flex flex-wrap gap-4">
        <label><input type="checkbox" checked={assets} onChange={e=>cast(e.target.checked)}/> {t("本项目定妆与道具","Project assets")}</label>
        <label><input type="checkbox" checked={assets && voices} disabled={!assets} onChange={e=>voice(e.target.checked)}/> {t("已有角色音色","Existing voices")}</label>
        <label><input type="checkbox" checked={music} onChange={e=>score(e.target.checked)}/> {t("已有配乐","Existing music")}</label>
      </div>
      {format==="canvas" && <div className="space-y-1">
        <label><input type="checkbox" checked={localSound} onChange={e=>setLocalSound(e.target.checked)}/> {t("按导演稿从本地库补配乐与拟音","Match local music and effects to the director’s cues")}</label>
        <p className="text-xs">{t("字幕与落版随包交付。视频生成后可连接本机剪辑器回填素材，保留同期声。","Timed text is included. Connect locally after generation to assemble clips with production sound.")}</p>
      </div>}
      <p className="text-xs">{t("按时长和参考素材用量合并相邻镜头，保留导演切点。音效和配乐不占角色音色位置。","Shots are grouped by duration and reference limits. Cuts are preserved. Sound effects and music do not use voice slots.")}</p>
      <label className="block"><input type="checkbox" checked={adapt} onChange={e=>convert(e.target.checked)}/> {t("另请文本模型转写提示词 · 可能计费","Adapt prompts with a text model · May incur fees")}</label>
      {ready && !stale && <FilmPreflight {...preview}/>}
    </>}
    <button className="ui-btn ui-btn--primary" disabled={disabled}
      onClick={send}>{full && adapt?t("转写并导出","Adapt and export"):t("本地导出 · 免费","Export locally · Free")}</button>
    <p className="text-xs">{t("每次导出单独保存，不会生成媒体。","Each export is separate. No media generation.")}</p>
    {receipt && <div className="space-y-2 text-xs break-all" role="status">
      <b>{t("上次交付","Last delivery")} {receipt.path}</b>
      {receipt.tasks>0 && <p>{receipt.tasks} {t("段","clips")} · {t("剪辑目标","Target")} {receipt.targetSec}s · {t("模型申请","Requested")} {receipt.requestedSec}s</p>}
      {receipt.post && <PostDelivery key={receipt.archiveSha256} receipt={receipt} film/>}
      {!!receipt.references?.length && <ReferenceList refs={receipt.references}/>}
      {receipt.warnings.map((w,i)=><p key={i} className="text-[var(--studio-warn)]">{w}</p>)}
      <button className="ui-btn" onClick={()=>void revealOrOpenExport(receipt.path,false).catch(e=>explain(String(e)))}>{t("在文件夹中显示","Reveal in folder")}</button>
    </div>}
    {error && <p role="alert">{error}</p>}
  </section>;
}
