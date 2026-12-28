/** 从剧集或资产台退出定妆室时只刷新当前剧，保留正在阅读的章节。 */
import { fetchProjectDetail } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

/** 不切回刷新期间已离开的作品。 */
export async function refreshAfterCasting(slug: string) {
  try {
    const { data, timestamp } = await fetchProjectDetail(slug);
    const state = useStudioStore.getState();
    if (state.activeSlug === slug) state.applyUpdatedDetail(data, timestamp);
  } catch (e) { useStudioStore.getState().pushToast("error", String(e)); }
}
