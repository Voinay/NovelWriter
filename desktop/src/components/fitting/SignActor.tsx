/** 从当前作品签约，艺名与原著名分离，重复签约直接定位。 */
import { useState } from "react";
import type { IpProfile } from "../../types";
import { callIpc } from "../../services/ipcService";

interface Props {
  slug: string;
  roles: { asset_id: string; name: string }[];
  profiles: IpProfile[];
  disabled: boolean;
  textOnly?: boolean;
  onSigned: (id: string, actorId?: string) => void;
}

/** 只收录明确选中的素材，不改动原项目。 */
export function SignActor({ slug, roles, profiles, disabled, onSigned, textOnly }: Props) {
  const [role, choose] = useState("");
  const [stage, setStage] = useState("");
  const [performance, setPerformance] = useState("");
  const [image, setImage] = useState(true);
  const [voice, setVoice] = useState(true);
  const [target, setTarget] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const locate = (list: IpProfile[]) => list.find(p => p.members.some(m => m.sourceSlug === slug && m.sourceRoleId === role));
  const sign = async () => {
    setBusy(true);
    setError("");
    try {
      const found = locate(profiles) ?? locate((await callIpc<IpProfile[]>("sign_actor_cmd", {
        slug, assetId: role, stage, performance, image, voice, target: target || null,
      })).data);
      if (!found) throw new Error("签约后未找到演员，请重新打开资产库");
      onSigned(found.id, found.members.find(m => m.sourceSlug === slug && m.sourceRoleId === role)?.actorId);
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  return <fieldset className="space-y-2 text-xs" disabled={busy || disabled}>
    <legend className="font-semibold mb-1">签约为常驻演员</legend>
    <select aria-label="原剧角色" className="ui-input text-xs" value={role} onChange={e => { choose(e.target.value); setStage(""); setPerformance(""); }}>
      <option value="">选择本剧角色</option>
      {roles.map(r => <option key={r.asset_id} value={r.asset_id}>{r.name}</option>)}
    </select>
    {role && !locate(profiles) && <>
      <input className="ui-input text-xs" aria-label="艺名" value={stage} onChange={e => setStage(e.target.value)} placeholder="艺名，留空沿用角色名" />
      <textarea className="ui-input text-xs" value={performance} onChange={e => setPerformance(e.target.value)} placeholder="只填写可跨剧的表演习惯" />
      <select aria-label="签约班底" className="ui-input text-xs" value={target} onChange={e => setTarget(e.target.value)}>
        <option value="">新建个人 IP</option>
        {profiles.map(p => <option value={p.id} key={p.id}>{p.name}</option>)}
      </select>
      {!textOnly && <><label><input type="checkbox" checked={image} onChange={e => setImage(e.target.checked)} /> 已锁形象</label>
      <label><input type="checkbox" checked={voice} onChange={e => setVoice(e.target.checked)} /> 可用声纹</label></>}
      <p className="text-[var(--studio-text-muted)]">缺少的素材可稍后补充。原剧名与原稿保持不变。</p>
    </>}
    {role && <button className="ui-btn w-full justify-center p-2" onClick={() => void sign()}>{locate(profiles) ? "查看已签约演员" : "确认签约"}</button>}
    {error && <p role="alert">{error}</p>}
  </fieldset>;
}
