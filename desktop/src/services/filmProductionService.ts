/** 短片制作只使用受保护版本。模型转写和本地交付是两个显式选项。 */
import type * as P from "../types/filmProduction";
import { callIpc } from "./ipcService";

export type DeliveryFormat = "script" | "standard" | "canvas";
export interface DeliveryInput {
  slug: string;
  commissionRev: number;
  scriptRev: number;
  scriptSha: string;
  storyboardRev?: number;
  storyboardSha?: string;
  format: DeliveryFormat;
  aspect: string;
  dialect: string;
  assets: boolean;
  voices: boolean;
  music: boolean;
  adapt: boolean;
  options?: { visualStyle: string; resolution: string; localSound: boolean; expectedPlanHash?: string };
}
export interface ReferenceSummary {
  shots: string[]; images: string[]; pendingImages: string[]; audio: string[]; audioMs: number; textOnly: string[];
}
export interface DeliveryPreview {
  resolution: string; visualStyle: string; cardCount: number; captionCount: number; planHash: string;
  references: ReferenceSummary[]; warnings: string[]; requestedSec: number;
  maxSec: number; maxImages: number; maxAudios: number;
}
export interface DeliveryReceipt {
  archiveSha256: string;
  post?: import("../types").ExportBundleReceipt["post"] | null;
  slug: string; outputDir: string; path: string; tasks: number; warnings: string[];
  requestedSec: number; targetSec: number;
  promptStage?: "draft_local" | "adapted_formal" | string;
  references?: ReferenceSummary[];
}

export interface FilmProjectionInput {
  slug: string;
  dialect?: string;
  aspect?: string;
  resolution?: string;
  assets?: boolean;
  voices?: boolean;
  music?: boolean;
  visualStyle?: string;
  includePrompts?: boolean;
}

export interface FilmProjectedAssetCard {
  id: string;
  name: string;
  kind: "character" | "scene" | "prop" | string;
  origin: "project_bound" | "pending_card" | "project_pending" | "derived_variant" | string;
  hasImage: boolean;
  imageRelPath?: string;
  parentAssetId?: string;
  prompt: string;
  usedInShots: string[];
}

export interface FilmProjectedTask {
  blockIndex: number;
  shots: string[];
  timeRange: string;
  targetSec: number;
  requestedSec: number;
  trimPolicy: string;
  images: string[];
  pendingImages: string[];
  audio: string[];
  audioMs: number;
  textOnly: string[];
  promptStage: "draft_local" | "adapted_formal" | string;
  prompt?: string;
}

export interface FilmProjectionView {
  slug: string;
  status: "ready" | "needs_fix" | "no_script" | "no_storyboard" | "not_enabled" | string;
  sourceStamp: {
    commissionRev?: number | null;
    scriptRev?: number | null;
    scriptSha?: string | null;
    storyboardRev?: number | null;
    storyboardSha?: string | null;
    stale: boolean;
    stalenessReasons: string[];
  };
  planHash?: string | null;
  dialect: string;
  aspect: string;
  resolution: string;
  style: { anchor: string; source: string; locked: boolean };
  assetCards: FilmProjectedAssetCard[];
  tasks: FilmProjectedTask[];
  counts: {
    shotCount: number;
    taskCount: number;
    targetSec: number;
    requestedSec: number;
    cardCount: number;
    captionCount: number;
    characterCount: number;
    sceneCount: number;
    propCount: number;
    boundImageCount: number;
    pendingImageCount: number;
    voiceCount: number;
    lockedVoiceCount: number;
  };
  diagnostics: string[];
}
const action = <T,>(cmd: string) => (input: T) => callIpc<P.FilmProductionState>(cmd, { input });

export const filmProduction = {
  read: (slug: string) => callIpc<P.FilmProductionState>("short_film_get_production_cmd", { slug }),
  generate: action<P.GenerateFilmScriptInput>("short_film_generate_script_cmd"),
  import: action<P.ImportFilmScriptInput>("short_film_import_script_cmd"),
  save: action<P.SaveFilmScriptInput>("short_film_save_script_cmd"),
  direct: action<P.GenerateFilmStoryboardInput>("short_film_generate_storyboard_cmd"),
  saveShots: action<P.SaveFilmStoryboardInput>("short_film_save_storyboard_cmd"),
  restore: action<P.RestoreFilmProductionInput>("short_film_restore_production_cmd"),
  review: action<P.ReviewFilmProductionInput>("short_film_review_production_cmd"),
  preflight: (input: DeliveryInput) => callIpc<DeliveryPreview>("preflight_film_delivery_cmd", {input}),
  projection: (input: FilmProjectionInput) => callIpc<FilmProjectionView>("get_film_projection_cmd", {input}),
  export: (input: DeliveryInput) => callIpc<DeliveryReceipt>("export_film_delivery_cmd", {input}),
};
