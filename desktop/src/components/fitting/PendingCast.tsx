/** 仅在本剧资产台展示邀约，选角成功后只移除对应演员。 */
import { useState } from "react";
import { ipVaultService } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";
import type { CastPlan } from "../../types";

/** 取消未确认的邀约不改动本剧选角表。 */
export function PendingCast({ slug, invite }: { slug: string; invite: CastPlan }) {
  const [busy, setBusy] = useState(false);
  const dismissPending = useStudioStore(s => s.dismissPending);
  const dismiss = async (id: string) => {
    setBusy(true);
    try {
      await ipVaultService.dismiss(slug, id);
      dismissPending(slug, id);
    } catch (e) { useStudioStore.getState().pushToast("error", String(e)); }
    finally { setBusy(false); }
  };
  return <div className="flex flex-wrap items-center gap-2 text-xs">
    <span>拟邀演员 · 在「选角与定妆」中分配角色</span>
    {invite.actors.map(a => <span className="ui-badge" key={a.actorId}>{a.stageName}{a.originalRole && " 饰 " + a.originalRole.name}
      <button className="ml-1" disabled={busy} aria-label={"取消邀约 " + a.stageName}
        title="取消邀约" onClick={() => void dismiss(a.actorId)}>×</button>
    </span>)}
  </div>;
}
