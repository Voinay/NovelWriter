/**
 * studioService.ts —— 五工作区业务 RPC 门面（100% 映射 `IpcResponse<T>` 固定信封）。
 */

import { callIpc } from "./ipcService";

import type {
  AiCanvasExportOptions,
  ChapterFull,
  ChapterRevision,
  ContentLanguageOption,
  CreationProfile,
  CustomVoiceEntry,
  DeAiPolishMode,
  DeAiPolishResult,
  DramaPack,
  ExportBundleReceipt,
  FlavorMenuItem,
  GeneralExportOptions,
  GeneralExportReceipt,
  GenrePreset,
  MaskedSettingsView,
  MusicPack,
  ProjectDetail,
  ProjectOverview,
  ProofreadPlatform,
  ProofreadReport,
  ReferenceCheckResult,
  RollingLedger,
  SaveCustomVoiceInput,
  ScriptCompileConfig,
  StoryBible,
  StudioSettingsInput,
  StyledAssetsPack,
  VoiceCastPack,
  VoiceCatalogBundle,
  VoicePreviewResult,
} from "../types";
import type { AiCanvasSyncReceipt, AiCanvasSyncTarget } from "../types/novel";

export function fetchStudioSettings() {
  return callIpc<MaskedSettingsView>("get_studio_settings");
}

export function saveStudioSettings(settings: StudioSettingsInput) {
  return callIpc<MaskedSettingsView>("save_studio_settings_cmd", { settings });
}

export function fetchProviderModels(baseUrl: string, apiKeyOverride?: string) {
  return callIpc<string[]>("fetch_provider_models_cmd", {
    baseUrl,
    apiKeyOverride: apiKeyOverride?.trim() || null,
  });
}

export function fetchGenrePresets() {
  return callIpc<GenrePreset[]>("get_genre_presets_cmd");
}

export function fetchContentLanguages() {
  return callIpc<ContentLanguageOption[]>("get_content_languages_cmd");
}

export function fetchVoiceCatalogs() {
  return callIpc<VoiceCatalogBundle>("get_voice_catalogs_cmd");
}

export function fetchProjectList() {
  return callIpc<ProjectOverview[]>("list_projects_cmd");
}

export function fetchProjectDetail(slug: string) {
  return callIpc<ProjectDetail>("get_project_detail_cmd", { slug });
}

export function deleteProjectBySlug(slug: string) {
  return callIpc<string>("delete_project_cmd", { slug });
}

export function importExternalNovel(params: {
  slug: string;
  seriesTitle: string;
  rawManuscript: string;
  singleText?: boolean;
  profile: CreationProfile;
}) {
  return callIpc<ProjectOverview>("import_external_novel_cmd", params);
}

export function saveStoryBibleAndSettings(params: {
  slug: string;
  storyBible: StoryBible;
  creationProfile?: CreationProfile;
  ledgerOverride?: RollingLedger | null;
}) {
  return callIpc<ProjectDetail>("save_story_bible_cmd", params);
}

export function forkProjectBranch(params: {
  sourceSlug: string;
  upToChapter: number;
  newSlug: string;
  branchNote: string;
}) {
  return callIpc<ProjectOverview>("fork_branch_cmd", params);
}

type Invitation = import("../types").CastPlan | null;
export function runIdeaDiagnosis(slug: string, rawIdea: string, profile: CreationProfile, launchCast?: Invitation) {
  return callIpc<ProjectDetail>("diagnose_idea_cmd", { slug, rawIdea, profile, launchCast });
}

export function submitGreenlightAnswer(slug: string, choice: string, chaptersToWrite: number) {
  return callIpc<ProjectDetail>("answer_greenlight_cmd", { slug, choice, chaptersToWrite });
}

export function runExpressCreate(
  slug: string,
  rawIdea: string,
  numChapters: number,
  profile: CreationProfile,
  launchCast?: Invitation,
) {
  return callIpc<ProjectDetail>("express_create_cmd", { slug, rawIdea, numChapters, profile, launchCast });
}

export function runContinueOrPivot(params: {
  slug: string;
  mode: "continue" | "pivot";
  numNewChapters: number;
  userBrief: string;
  targetWordsOverride?: number;
}) {
  return callIpc<ProjectDetail>("continue_or_pivot_cmd", params);
}

export function saveOrPolishChapter(params: {
  slug: string;
  chapterNum: number;
  newText: string;
  instruction?: string;
}) {
  return callIpc<ProjectDetail>("save_or_polish_chapter_cmd", params);
}

export function deAiPolishChapter(slug: string, chapterNum: number, mode: DeAiPolishMode) {
  return callIpc<DeAiPolishResult>("de_ai_polish_chapter_cmd", { slug, chapterNum, mode });
}

export function proofreadChapter(slug: string, chapterNum: number, platform: ProofreadPlatform) {
  return callIpc<ProofreadReport>("proofread_chapter_cmd", { slug, chapterNum, platform });
}

export function compileDramaPack(slug: string, config?: ScriptCompileConfig) {
  return callIpc<ProjectDetail>("compile_drama_pack_cmd", { slug, config });
}

/** 仅显示经校验的剧本断点。恢复令牌与本地断点内容绑定。 */
export interface PendingDirector {
  ep: number; beats: number;
  config: ScriptCompileConfig;
  token: string;
  preview: string;
  replace: boolean; low: boolean;
}

export function listPendingDirectors(slug: string) {
  return callIpc<PendingDirector[]>("director_pending_cmd", { slug });
}

export function recompileSingleEpisode(
  slug: string,
  episodeNum: number,
  config?: ScriptCompileConfig,
  resume?: { token: string; accept: boolean; low: boolean },
) {
  return callIpc<ProjectDetail>("recompile_episode_cmd", { slug, episodeNum, config, resume });
}

export function adaptEpisodePromptDialects(
  slug: string,
  episodeNum: number,
  targetDialects?: string[],
  forceAll = false,
) {
  return callIpc<ProjectDetail>("adapt_episode_prompt_dialects_cmd", { slug, episodeNum, targetDialects, forceAll });
}

export function saveDramaPack(slug: string, dramaPack: DramaPack) {
  return callIpc<ProjectDetail>("save_drama_pack_cmd", { slug, dramaPack });
}

export function saveStyledAssets(slug: string, styledAssets: StyledAssetsPack) {
  return callIpc<ProjectDetail>("save_styled_assets_cmd", { slug, styledAssets });
}

export function saveMusicPack(slug: string, musicPack: MusicPack) {
  return callIpc<ProjectDetail>("save_music_pack_cmd", { slug, musicPack });
}

export function saveVoiceCast(slug: string, voiceCast: VoiceCastPack) {
  return callIpc<ProjectDetail>("save_voice_cast_cmd", { slug, voiceCast });
}

export function designCharacterVoice(params: {
  slug: string;
  characterName: string;
  designPrompt: string;
  previewText: string;
}) {
  return callIpc<VoicePreviewResult>("design_character_voice_cmd", params);
}

export function uploadReferenceAudio(params: {
  slug: string;
  characterName: string;
  fileName: string;
  base64Audio: string;
}) {
  return callIpc<ProjectDetail>("upload_reference_audio_cmd", params);
}

export function previewCharacterVoice(params: {
  slug: string;
  characterName: string;
  playLocalRef: boolean;
  customLine?: string;
}) {
  return callIpc<VoicePreviewResult>("preview_character_voice_cmd", params);
}

export function exportGeneralPack(slug: string, options: GeneralExportOptions) {
  return callIpc<GeneralExportReceipt>("export_general_pack_cmd", { slug, options });
}

export function exportAiCanvasBundle(slug: string, options?: AiCanvasExportOptions) {
  return callIpc<ExportBundleReceipt>("export_bundle_cmd", { slug, options });
}

export function getAiCanvasSyncTarget(slug: string) {
  return callIpc<AiCanvasSyncTarget | null>("ai_canvas_sync_target_cmd", { slug });
}

export function syncToAiCanvas(slug: string, options: AiCanvasExportOptions, target: AiCanvasSyncTarget) {
  return callIpc<{ requestId: string }>("ai_canvas_sync_start_cmd", {
    slug, options, projectId: target.projectId, lineageId: target.lineageId,
  });
}

export function getAiCanvasSyncReceipt(requestId: string) {
  return callIpc<AiCanvasSyncReceipt | null>("ai_canvas_sync_receipt_cmd", { requestId });
}

export function revealOrOpenExport(targetPath: string, openDirectly: boolean) {
  return callIpc<string>("reveal_export_cmd", { targetPath, openDirectly });
}

export function launchAiCanvas() {
  return callIpc<string>("launch_ai_canvas_cmd");
}

export function fetchChapterFull(slug: string, chapterNum: number) {
  return callIpc<ChapterFull>("get_chapter_full_cmd", { slug, chapterNum });
}

export function saveChapterSynopsis(params: {
  slug: string;
  chapterNum: number;
  synopsis: string;
  hookNote: string;
}) {
  return callIpc<ProjectDetail>("save_chapter_synopsis_cmd", params);
}

export function runSyncArchivist(slug: string, forceRescan = false) {
  return callIpc<ProjectDetail>("sync_archivist_cmd", { slug, forceRescan });
}

export function fetchCustomVoices() {
  return callIpc<CustomVoiceEntry[]>("list_custom_voices_cmd");
}

export function saveCustomVoiceEntry(input: SaveCustomVoiceInput) {
  return callIpc<CustomVoiceEntry[]>("save_custom_voice_cmd", { input });
}

export function deleteCustomVoiceEntry(customId: string) {
  return callIpc<CustomVoiceEntry[]>("delete_custom_voice_cmd", { customId });
}

export function previewCustomVoiceEntry(customId: string) {
  return callIpc<VoicePreviewResult>("preview_custom_voice_cmd", { customId });
}

export function fetchFlavorMenu() {
  return callIpc<FlavorMenuItem[]>("get_flavor_menu_cmd");
}

export function checkReferenceIp(refTitle: string) {
  return callIpc<ReferenceCheckResult>("check_reference_ip_cmd", { refTitle });
}

export function diagnosePremiseCards(params: {
  launchCast?: Invitation;
  slug: string;
  rawIdea: string;
  profile: CreationProfile;
  flavorIds: string[];
  refTitle: string;
  refreshCards: boolean;
  refreshFeedback?: string;
  batchNote?: string;
}) {
  return callIpc<ProjectDetail>("diagnose_premise_cards_cmd", params);
}

export function confirmPremiseAndWrite(params: {
  slug: string;
  selectedTier: string;
  mixNote: string;
  creativeBrief?: string;
  numChapters: number;
}) {
  return callIpc<ProjectDetail>("confirm_premise_and_write_cmd", params);
}

export function listChapterRevisions(slug: string, chapterNum: number) {
  return callIpc<ChapterRevision[]>("list_chapter_revisions_cmd", { slug, chapterNum });
}

export function restoreChapterRevision(slug: string, chapterNum: number, fileName: string) {
  return callIpc<ProjectDetail>("restore_chapter_revision_cmd", { slug, chapterNum, fileName });
}

export function rewriteChapters(params: {
  slug: string;
  fromChapter: number;
  brief: string;
  cascade: boolean;
}) {
  return callIpc<ProjectDetail>("rewrite_chapters_cmd", params);
}

export function quickFixChapterBugs(slug: string, chapterNum: number) {
  return callIpc<ProjectDetail>("quick_fix_chapter_bugs_cmd", { slug, chapterNum });
}

export function renameProjectTitle(slug: string, newTitle: string) {
  return callIpc<ProjectDetail>("rename_project_title_cmd", { slug, newTitle });
}
