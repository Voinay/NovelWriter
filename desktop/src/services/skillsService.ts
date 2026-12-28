/**
 * skillsService.ts —— 创作者 Skills 系统 Tauri IPC 薄封装。
 */

import { callIpc } from "./ipcService";

import type {
  CreationProfile,
  DirectorRecommendation,
  DistillSkillRequest,
  SaveSkillInput,
  SkillDetail,
  SkillSummary,
} from "../types";

export const skillsService = {
  listSkills: (slug?: string | null) =>
    callIpc<SkillSummary[]>("list_skills_cmd", { slug: slug || null }).then((r) => r.data),

  readSkillDetail: (skillId: string, slug?: string | null) =>
    callIpc<SkillDetail>("read_skill_detail_cmd", { skillId, slug: slug || null }).then((r) => r.data),

  saveUserSkill: (input: SaveSkillInput, slug?: string | null) =>
    callIpc<SkillDetail>("save_user_skill_cmd", { input, slug: slug || null }).then((r) => r.data),

  importSkillMarkdown: (fileName: string, content: string, slug?: string | null) =>
    callIpc<SkillDetail>("import_skill_markdown_cmd", {
      fileName,
      content,
      slug: slug || null,
    }).then((r) => r.data),

  importSkillPath: (path: string, slug?: string | null) =>
    callIpc<SkillDetail>("import_skill_path_cmd", { path, slug: slug || null }).then((r) => r.data),

  deleteUserSkill: (skillId: string) =>
    callIpc<boolean>("delete_user_skill_cmd", { skillId }).then((r) => r.data),

  setProjectEnabledSkills: (slug: string, skillIds: string[]) =>
    callIpc<SkillSummary[]>("set_project_enabled_skills_cmd", { slug, skillIds }).then((r) => r.data),

  setDefaultEnabledSkills: (skillIds: string[], slug?: string | null) =>
    callIpc<SkillSummary[]>("set_default_enabled_skills_cmd", {
      skillIds,
      slug: slug || null,
    }).then((r) => r.data),

  distillSkillFromNovel: (request: DistillSkillRequest) =>
    callIpc<SkillDetail>("distill_skill_from_novel_cmd", { request }).then((r) => r.data),

  recommendDirectorSetup: (rawIdea: string, profile: CreationProfile, flavorIds: string[]) =>
    callIpc<DirectorRecommendation>("recommend_director_setup_cmd", {
      rawIdea,
      profile,
      flavorIds,
    }).then((r) => r.data),
};
