/** 单人旧草案与多人班底的共同读取规则。 */
import type { CastPlan, ProjectDetail, SavedCast } from "../types";

/** 旧字段仅在读取时升级，浏览无需写回。 */
export function plan(value?: SavedCast): CastPlan | null {
  return value ? "actors" in value ? value : { actors: [value] } : null;
}

/** 两种立项方案可并存，沿用最后一次操作的名单。 */
export function draftPlan(detail: ProjectDetail): CastPlan | null {
  if (detail.chapterIndex.length) return null;
  const s = detail.draftSession === "greenlight_session.json" ? detail.greenlightSession
    : detail.premiseSession ?? detail.greenlightSession;
  return plan(s && "draftCast" in s ? s.draftCast : s?.launchCast);
}

/** 只比较作者能看到的内容，不因单纯增减演员而作废试读。 */
export function sameInvite(a?: SavedCast, b?: SavedCast) {
  const inputs = (v: CastPlan | null) => JSON.stringify([v?.world?.hook.trim() || "",
    ...(v?.actors ?? []).filter(m => m.originalRole).map(m => {
      const r = m.originalRole!;
      return [r.name, r.identity ?? "", "ipId" in r ? [r.ipId, r.memberId] : [r.slug, r.assetId]];
    }),
    ...(v?.actors ?? []).filter(m => m.writeForActor).map(m => m.direction.trim())]);
  return inputs(plan(a)) === inputs(plan(b));
}
