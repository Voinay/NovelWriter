/** 短片工作区的独立 IPC 门面。所有写操作返回后端重新校验过的完整视图。 */
import type { LaunchIpStoryInput } from "../types";
import type { ShortFilmWorkspaceState } from "../types/shortFilm";
import type { RefineShortFilmCandidateInput, SwitchShortFilmDirectionInput } from "../types/filmProduction";
import type * as Input from "../types/shortFilmInput";
import { callIpc } from "./ipcService";

const request = (command: string, args: Record<string, unknown>) =>
  callIpc<ShortFilmWorkspaceState>(command, args);

export const shortFilm = {
  read: (slug: string) => request("short_film_get_workspace_cmd", { slug }),
  create: (input: Input.InitShortFilmProjectInput) => request("short_film_init_project_cmd", { input }),
  open: (input: Input.OpenShortFilmProjectInput) => request("short_film_open_project_cmd", { input }),
  save: (input: Input.SaveShortFilmCommissionInput) => request("short_film_save_commission_cmd", { input }),
  useOriginal: (input: Input.ImportShortFilmSourceInput) => request("short_film_import_source_cmd", { input }),
  generate: (input: Input.GenerateShortFilmPitchesInput) => request("short_film_generate_pitches_cmd", { input }),
  refine: (input: RefineShortFilmCandidateInput) => request("short_film_refine_candidate_cmd", { input }),
  rethink: (input: SwitchShortFilmDirectionInput) => request("short_film_switch_direction_cmd", { input }),
  recommend: (input: Input.RecommendShortFilmPitchesInput) => request("short_film_recommend_pitches_cmd", { input }),
  update: (input: Input.UpdateShortFilmCandidateInput) => request("short_film_update_candidate_cmd", { input }),
  choose: (input: Input.SelectShortFilmSourceInput) => request("short_film_select_source_cmd", { input }),
  revoke: (slug: string, expectedSelectionId: string) =>
    request("short_film_revoke_selection_cmd", { slug, expectedSelectionId, reason: "producer_revoked" }),
  restore: (input: Input.RestoreShortFilmVersionInput) => request("short_film_restore_version_cmd", { input }),
};

/** 明确保留原话、物料和声音要求。正文长度与小说写作档位不决定短片的改编授权。 */
export function initialCommission(input: LaunchIpStoryInput): Input.InitShortFilmProjectInput {
  const { slug, storyType, ipId, episodeIdea, adaptationGoal, targetDurationSec, durationMode, sound,
    selectedMemberIds, selectedSceneIds, selectedProductIds, selectedPropIds, roleNames, enabledSkillIds,
    contentLanguage, visualStyleMode, styleSwitchTrigger } = input;
  return {
    slug, storyType, ipId: ipId || null, rawRequest: episodeIdea, authScope: "fidelity",
    deliveryGoal: adaptationGoal, targetDurationSec, durationMode: targetDurationSec ? durationMode : null,
    sound, selectedMemberIds, selectedSceneIds, selectedProductIds, selectedPropIds, roleNames,
    enabledSkillIds, contentLanguage, visualStyleMode, styleSwitchTrigger,
  };
}
