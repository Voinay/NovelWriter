/** 先建演员时仅建立个人档案，不创建书架项目。 */
import { useState } from "react";
import { ipVaultService } from "../../services/ipVaultService";

type Props = { done: (id: string, actorId?: string) => Promise<void>; cancel: () => void };

/** 从艺名开始，形象、声纹和班底都可稍后补充。 */
export function CreateActor({ done, cancel }: Props) {
  const [name, rename] = useState("");
  const [appearance, describe] = useState("");
  const [isNonHuman, change] = useState(false);
  const [saving, busy] = useState(false);
  const [error, fail] = useState("");
  const save = async () => {
    const stageName = name.trim();
    if (!stageName || saving) return;
    busy(true);
    try {
      const [ip] = await ipVaultService.saveProfile({
        id: "", actorOnly: true, name: stageName, englishName: "", tagline: "", visualStyle: "", worldHook: "",
        personalityContrast: "", catchphrase: "", redLines: "", heroProducts: [], createdAt: "", updatedAt: "",
        members: [{ id: "", name: stageName, stageName, englishName: "", role: "", appearance,
          personality: "", catchphrase: "", abilityOrTrait: "", voicePrompt: "", isNonHuman }],
      });
      await done(ip.id, ip.members[0].actorId);
    } catch (e) { fail(String(e)); busy(false); }
  };
  return <fieldset className="space-y-4 text-sm max-w-lg" disabled={saving}>
    <legend className="serif-heading text-xl font-semibold">新建演员</legend>
    <p className="text-xs">先存入个人 IP 档案。可稍后定妆，角色名在每部剧里单独决定。</p>
    <input aria-label="艺名" className="ui-input w-full" value={name} onChange={e => rename(e.target.value)} placeholder="艺名"/>
    <textarea aria-label="形象描述" className="ui-textarea" placeholder="用自己的话描述形象（选填）"
      value={appearance} onChange={e => describe(e.target.value)}/>
    <label className="block"><input type="checkbox" checked={isNonHuman} onChange={e => change(e.target.checked)}/> 非人类形象</label>
    <div className="flex gap-3">
      <button className="ui-btn px-4 py-2" onClick={cancel}>取消</button>
      <button className="ui-btn ui-btn--primary px-4 py-2" disabled={!name.trim()} onClick={() => void save()}>保存演员</button>
    </div>
    {error && <p role="alert">{error}</p>}
  </fieldset>;
}
