/** 书架和角色卡共用快捷收录操作。作品与演员各自独立，可重复点击。 */
import { useState } from "react";
import { ipVaultService } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";

type Props = {
  slug: string; name: string; roleId?: string; disabled?: boolean;
  done?: (ipId: string, actorId?: string) => Promise<void>;
};

/** 原作收录只保存背景。演员签约复用已锁定素材，不要求补齐档案。 */
export function CollectButton({ slug, name, roleId, disabled, done }: Props) {
  const [pending, wait] = useState(false);
  const toast = useStudioStore(s => s.pushToast);
  const busy = useStudioStore(s => s.busyLabel);
  const collect = async () => {
    if (pending) return;
    wait(true);
    try {
      const list = roleId ? await ipVaultService.promoteCharacter(slug, roleId)
        : await ipVaultService.collectWork(slug, name);
      const match = (m: { sourceSlug?: string; sourceRoleId?: string }) =>
        m.sourceSlug === slug && m.sourceRoleId === roleId;
      const profile = list.find(p => roleId ? p.members.some(match) : p.sourceProject === slug);
      if (!profile) throw new Error("请刷新 IP 资产库核对档案");
      await done?.(profile.id, roleId ? profile.members.find(match)?.actorId : undefined);
      toast("success", roleId ? name + " 已在演员库，可直接邀请" : "《" + name + "》已在作品 IP 中，演员可单独添加");
    } catch (e) { toast("error", String(e)); } finally { wait(false); }
  };
  return <button type="button" className="ui-btn ui-btn--sm px-2 py-1 text-xs shrink-0"
    aria-label={name + (roleId ? " 加入演员库" : " 收录为作品 IP")}
    disabled={!!busy || pending || disabled} onKeyDown={e => e.stopPropagation()}
    title={roleId ? "沿用角色名和已有的锁定素材，档案可后补" : "只收录当前作品，重复点击不新建"}
    onClick={e => { e.stopPropagation(); void collect(); }}>{pending ? "收录中…" : roleId ? "＋ 演员库" : "＋ 作品 IP"}</button>;
}
