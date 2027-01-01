/** 短片选稿视图只认项目、委托、批次与稿件版本，绝不靠排序或文案相似度还原选票。 */
import type { ShortFilmBatch, ShortFilmCandidate, ShortFilmWorkspaceState as Film } from "../../types/shortFilm";
import type { SaveShortFilmCommissionInput } from "../../types/shortFilmInput";

export function candidateRef(slug: string, batch: ShortFilmBatch, card: ShortFilmCandidate) {
  return {
    slug, batchId: batch.batchId, candidateId: card.candidateId,
    guard: { expectedBatchId: batch.batchId, expectedCandidateRev: card.candidateRev, expectedContentSha256: card.contentSha256 },
  };
}

export function commissionForm(view: Film): SaveShortFilmCommissionInput {
  const c = view.latestCommission!;
  return {
    slug: view.slug, expectedRev: c.revision, title: c.title, rawRequest: c.rawRequest,
    authScope: c.authScope, deliveryGoal: c.deliveryGoal, targetDurationSec: c.targetDurationSec,
    durationMode: c.durationMode, sound: c.sound, contentLanguage: c.contentLanguage,
    materials: c.materials.map(({ label, content, kind }) => ({label, content, kind})),
    constraints: c.constraints, enabledSkillIds: c.enabledSkillIds,
  };
}

export function filmView(view: Film) {
  const { activeBatch: batch, latestCommission: c, workspace: ws, briefSync } = view;
  const granted = (action: string) => !ws.metadataConflict && ws.deliveryKind !== "copy_only" &&
    ["ip_story", "commercial_campaign"].includes(ws.projectMode) && ws.allowedActions.includes("short_film_" + action);
  const editable = !!c && view.enabled && granted("edit");
  const synced = !briefSync.outdated && (!briefSync.linked || briefSync.latestBriefValid);
  const current = view.enabled && granted("open") && !!batch && !!c && !batch.staleBranch && synced &&
    batch.commissionRev === c.revision && batch.commissionHash === c.commissionHash;
  const votes = current ? view.recommendations.filter(r =>
    r.batchId === batch.batchId && r.commissionRev === c.revision && !r.staleAfterEdit) : [];
  const verdict = votes.sort((a,b) => b.createdAt.localeCompare(a.createdAt))[0];
  const pick = verdict?.verdict === "pick" && verdict.topPickId && !verdict.excludedIds.includes(verdict.topPickId)
    ? batch?.candidates.find(x => x.candidateId === verdict.topPickId) : undefined;
  const selection = view.currentSelection?.revoked ? null : view.currentSelection;
  return {
    editable, synced, current, verdict, pick, selection,
    canOpen: granted("open"), canSelect: current && granted("select"),
    canGenerate: editable && synced && granted("generate"),
    selected: (card: ShortFilmCandidate) => !!selection && !view.selectionOutdated && current &&
      selection.batchId === batch.batchId && selection.candidateId === card.candidateId &&
      selection.candidateRev === card.candidateRev && selection.contentSha256 === card.contentSha256,
  };
}

export function displayStamp(value: string) {
  const time = new Date(value);
  return Number.isNaN(time.getTime()) ? value : time.toLocaleString();
}

export const scopes = {
  fidelity: ["保留原事，只整理讲法", "Keep events intact"],
  limited: ["沿已有方向补全", "Develop the existing idea"],
  open: ["允许另想故事", "Explore original stories"],
} as const;
