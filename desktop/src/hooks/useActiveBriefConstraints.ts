/**
 * useActiveBriefConstraints.ts —— 按当前激活的 IP/活动项目加载局部精修所需的 Brief 约束。
 */

import { useEffect, useState } from "react";

import { fetchCampaignWorkspace } from "../services/campaignService";

import type { CampaignBrief, ProjectDetail } from "../types";

export function useActiveBriefConstraints(activeDetail: ProjectDetail | null) {
  const [activeBrief, setActiveBrief] = useState<CampaignBrief | null>(null);
  const ws = activeDetail?.workspace;
  const isIpTrack = ws?.projectMode === "ip_story" || ws?.projectMode === "commercial_campaign";
  const slug = activeDetail?.overview.slug;
  const rev = ws?.currentBriefRev;
  const draftOnly = ws?.shortFilmEnabled && !rev && !activeDetail?.chapterIndex.length;

  useEffect(() => {
    if (!slug || !isIpTrack || draftOnly) {
      setActiveBrief(null);
      return;
    }
    let cancelled = false;
    void fetchCampaignWorkspace(slug)
      .then((res) => { if (!cancelled) setActiveBrief(res.data.latestBrief?.brief ?? null); })
      .catch(() => { if (!cancelled) setActiveBrief(null); });
    return () => { cancelled = true; };
  }, [slug, rev, isIpTrack, draftOnly]);

  return {
    isIpTrack,
    isCommercial: ws?.projectMode === "commercial_campaign" || Boolean(activeBrief?.commercial),
    briefNoDialogue: Boolean(activeBrief?.sound?.noDialogue),
    briefProtectedTerms: (activeBrief?.commercial?.mandatoryClaims ?? [])
      .filter((c) => c.verbatim && c.text.trim().length > 0)
      .map((c) => c.text.trim()),
  };
}
