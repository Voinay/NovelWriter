/** 立项和履历共用同一份草案。尚未生成方案时只保留在新书表单。 */
import { useStudioStore } from "../../store/useStudioStore";
import { ipVaultService } from "../../services/ipVaultService";
import type { CastPlan, LaunchCast } from "../../types";

/** 为同日的新作分配未占用的编号。 */
export function availableSlug() {
  const base = "series_" + new Date().toISOString().slice(5, 10).replace("-", "");
  const used = new Set(useStudioStore.getState().projects.map(p => p.slug));
  let id = base;
  for (let i = 2; used.has(id); i++) id = base + "_" + i;
  return id;
}

/** 单独保存演员名单，不覆盖原试读或改变原始创意。 */
export async function saveCast(next: CastPlan | null) {
  const { activeSlug, activeDetail, invitation } = useStudioStore.getState();
  if (activeSlug && (!activeDetail || activeDetail.chapterIndex.length)) throw new Error("请先打开要修改的立项草案");
  if (next && new Set(next.actors.map(a => a.actorId)).size !== next.actors.length) {
    throw new Error("同一演员只能加入一次，请核对班底");
  }
  if (next) next = { ...next, actors: next.actors.map(a => ({
    ...a, direction: a.writeForActor ? a.direction.trim() : "",
  })) };
  const kind = activeDetail?.draftSession;
  const saved = activeSlug && kind ? await ipVaultService.saveDraftCast(activeSlug, kind, invitation, next) : next;
  const now = useStudioStore.getState();
  if (activeSlug !== now.activeSlug || activeDetail !== now.activeDetail || now.invitation !== invitation) throw new Error("已切换作品，请核对当前班底");
  now.setInvitation(saved);
}

/** 多人一次性带入新作或追加至当前草案，不覆盖用户写好的戏路。 */
export async function inviteCast(actors: LaunchCast[]) {
  const state = useStudioStore.getState();
  if (state.activeDetail?.chapterIndex.length) {
    const ok = await state.startNewProjectDraft();
    if (!ok) return;
  }
  const old = useStudioStore.getState().invitation;
  await saveCast({ ...old, actors: [...(old?.actors ?? []), ...actors] });
  useStudioStore.getState().setActiveStage("setup");
  useStudioStore.getState().setIpVaultModalOpen(false);
}
