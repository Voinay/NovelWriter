/** 独立短片草稿立项。等存盘后再选中项目，切至其他作品的用户不被带回。 */
import { initialCommission, shortFilm } from "../../services/shortFilmService";
import { useStudioStore } from "../../store/useStudioStore";
import type { LaunchIpStoryInput } from "../../types";

export async function createFilmDraft(input: LaunchIpStoryInput, label: string) {
  const { activeSlug, activeDetail, busyLabel, setBusyLabel, refreshProjects, selectProject, pushToast } = useStudioStore.getState();
  if (busyLabel || activeDetail || input.storyType === "copy_only") return;
  setBusyLabel(label);
  try {
    const { data } = await shortFilm.create(initialCommission(input));
    if (!data.enabled || data.slug !== input.slug) throw new Error("短片草稿未能正确建立。");
    await refreshProjects();
    const now = useStudioStore.getState();
    if (now.activeSlug === activeSlug && !now.activeDetail && now.activeStage === "setup") {
      await selectProject(input.slug, true);
    }
  } catch (err) {
    pushToast("error", err instanceof Error ? err.message : String(err));
  } finally {
    setBusyLabel(null);
  }
}
