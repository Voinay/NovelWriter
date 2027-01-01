/**
 * drama.ts —— `2.0` 标准视听设定、三通道角色音色、可调分镜与双轨导出领域类型。
 */
import type { GearStateSpec, MotionDesignSpec, OpeningFrameMode, PhysicalEventSpec, PromptLoadAssessment, SpatialInteractionSpec } from "./drama_director";
export type { GearStateSpec, MotionDesignSpec, OpeningFrameMode, PhysicalEventSpec, PromptLoadAssessment, SpatialInteractionSpec };
/** 标准音色库单条预设。 */
export interface VoicePreset {
  id: string;
  label: string;
  gender: string;
  dialect: string;
  group?: "chinese_dialect" | "multilingual" | string;
  persona: string;
}
/** 支持的中文方言与国际多语种选项（英/日/韩/德/西 + 中文各地方言）。 */
export interface LanguageDialectOption {
  tag: string;
  category: string;
  languageBoost: string;
}
/** 字节豆包 2.0（含全方言+外语）+ MiniMax Speech 2.8 双平台音色目录。 */
export interface VoiceCatalogBundle {
  doubaoTts2: VoicePreset[];
  minimaxSpeech28: VoicePreset[];
  supportedLanguages: LanguageDialectOption[];
}
/** 用户全局「★ 我的自建音色库」条目。 */
export interface CustomVoiceEntry {
  id: string;
  label: string;
  provider: "doubao" | "minimax" | "local_ref" | "custom" | string;
  voiceId: string;
  languageOrDialect: string;
  gender: string;
  designPrompt: string;
  previewAudioRel?: string | null;
  createdAt: string;
}
/** 创建或保存自建音色请求体。 */
export interface SaveCustomVoiceInput {
  label: string;
  provider: string;
  voiceId: string;
  languageOrDialect: string;
  gender?: string;
  designPrompt?: string;
  fileName?: string;
  base64Audio?: string;
}
/** 角色音色实时试听或在线捏音色返回载荷。 */
export interface VoicePreviewResult {
  characterName: string;
  voiceId: string;
  sampleLine: string;
  audioDataUrl?: string | null;
  fallbackNotice?: string | null;
}
/** 情绪试音样本条目。 */
export interface VoiceEmotionClip {
  clip_id: string;
  kind?: string;
  label: string;
  minimax_emotion: string;
  vocal_bracket: string;
  transcript: string;
}
/** 单个角色的三通道声音档案（捏音色 Prompt + 双平台 ID + 本地参考音频 + 1+3 试音词）。 */
export interface CharacterVoiceEntry {
  character_id: string;
  name: string;
  is_narrator?: boolean;
  voice_only?: boolean;
  no_dialogue?: boolean;
  source_chapter?: number;
  role?: string;
  gender?: string;
  age_band?: string;
  dialect_tag?: string;
  language_or_dialect?: string;
  voice_notes?: string;
  voice_design_prompt: string;
  singing_vocal_tags?: string;
  doubao_tts_2_0: {
    voice_id: string;
    voice_label?: string;
    speed?: number;
  };
  minimax_speech_2_8: {
    voice_id: string;
    voice_label?: string;
    speed?: number;
    emotion?: string;
  };
  local_reference_audio?: {
    file_name: string;
    rel_path: string;
    mime_type: string;
    size_bytes?: number;
  } | null;
  singing_reference_audio?: {
    file_name: string;
    rel_path: string;
    mime_type: string;
    size_bytes?: number;
    duration_sec?: number;
  } | null;
  voice_samples?: {
    primary_timbre?: VoiceEmotionClip;
    emotion_clips?: VoiceEmotionClip[];
  };
}
/** 归一化后的 `voice_casting.json` 结构。 */
export interface VoiceCastPack {
  schema_version?: string;
  narrator_enabled?: boolean;
  characters: CharacterVoiceEntry[];
}
/** `4:5` 上二下三人物造型定妆卡（含非人器物开关与换装子卡）。 */
export interface CharacterSheet {
  asset_id: string;
  name: string;
  aliases?: string[];
  role?: string;
  is_object_speaker?: boolean;
  /** 仅 `is_object_speaker === true` 时生效：将该固定器物角色锚定到指定场景母版。 */
  anchored_scene_id?: string;
  appearance?: string;
  wardrobe_default?: string;
  aspect_ratio?: string;
  primary_sheet_prompt: string;
  outfit_variants?: Array<{
    variant_name?: string;
    label?: string;
    outfit_prompt?: string;
    wardrobe_desc?: string;
    referenced_prop_ids?: string[];
  }>;
  weapon_ids?: string[];
}
/** 同场景多状态变化（如昼夜/天气/剧情破坏前后，共享母场景空间结构锚点）。 */
export interface SceneStateVariant {
  variant_name: string;
  time_of_day?: string;
  atmosphere?: string;
  state_prompt: string;
  /** 本状态变体额外引入的道具 asset_id 列表（导出「同景变化」时自动 @ 链接）。 */
  referenced_prop_ids?: string[];
}

/** 16:9 四宫格场景设定卡（支持母场景归属、同场景多状态变化；独立 180° 反打按需可选）。 */
export interface SceneSheet {
  asset_id: string; name: string; place_type?: string; time_of_day?: string; spatial_notes?: string;
  four_view_prompt: string; reverse_angle_prompt?: string; reverse_angle_optional?: boolean;
  include_reverse_angle_sheet?: boolean; parent_scene_id?: string;
  parent_scene_relation?: "sub_area" | "adjacent" | string;
  state_variants?: SceneStateVariant[]; aspect_ratio?: string;
}

/** 同道具多状态变化（如未出鞘/激活发光/破损/升级形态，共享母道具主体造型与尺寸）。 */
export interface PropStateVariant {
  variant_name: string;
  condition?: string;
  state_prompt: string;
}

/** 道具与武器设定卡（含 `#808080` 中性灰开关、厘米尺寸参照与多状态变化）。 */
export interface PropSheet {
  asset_id: string;
  name: string;
  is_weapon?: boolean;
  /** 道具空间属性：`portable`（随身便携，不进场景母版）或 `scene_fixture`（大型固定布景，可锚定场景）。 */
  placement?: "portable" | "scene_fixture";
  anchored_scene_id?: string;
  owner_name?: string;
  neutral_gray_808080_required?: boolean;
  scale_cm_note?: string;
  description?: string;
  image_generation_prompt: string;
  state_variants?: PropStateVariant[];
  aspect_ratio?: string;
}
/** 归一化后的 `styled_assets.json` 结构。 */
export interface StyledAssetsPack {
  schema_version?: string;
  from_bible_seed?: boolean;
  visual_style_anchor?: string;
  character_sheets: CharacterSheet[];
  scene_sheets: SceneSheet[];
  prop_sheets: PropSheet[];
}

/** 剧本与分镜转制可调参数。 */
export interface ScriptCompileConfig {
  adaptationGoal?: import("./adaptation").AdaptationGoal;
  chapterNums: number[];
  targetEpisodeSec: number; durationCeiling?: boolean; durationExact?: boolean;
  blockDurationSec: number;
  aspectRatio: string;
  maxLineChars: number;
  noSubNoBgmLock: boolean;
  silenceLock: boolean;
  dialogueMode?: "audio_video_sync" | "silent_post_dub" | string;
  screenplayFirst?: boolean;
  actionTiming?: boolean;
  screenplayV2?: boolean;
  disableAutoRepair?: boolean;
  forceFullRecompile?: boolean;
  targetVideoModel?: "minimax_h3" | "seedance_2_0" | "seedance_2_5" | "happywan" | string;
}

/** 单条后期独立 BGM 卡点建议（预计秒数 + 对应镜头台词双锚点 + 可绑定 ④ 曲库曲目）。 */
export interface BgmCuePoint {
  time_range: string;
  block_id: string;
  block_keys?: string[];
  track_title?: string;
  anchor_quote: string;
  action: string;
  note: string;
}
/** 分集独立后期 BGM 配乐建议单（与视频镜头松耦合，方便剪映/后期随时替换）。 */
export interface BgmCueSheet {
  recommended_mood?: string;
  ducking_db?: number;
  cues?: BgmCuePoint[];
}

/** 单个动态时长视频生成镜头（v3.0 扁平结构，兼容旧 15s 块）。 */
export interface VideoShotBlock {
  block_index?: number; block_id?: string; row_id?: string; duration_sec?: number;
  target_duration_sec?: number; generation_duration_sec?: number; aspect_ratio?: string; time_range?: string;
  continuity_mode?: "independent" | "continue_tail" | string; relay_from_block_key?: string | null;
  narrative_time?: "sequential" | "simultaneous" | "insert" | "flashback" | "time_skip" | string; screen_direction?: string; opening_frame_mode?: OpeningFrameMode;
  physical_events?: PhysicalEventSpec[]; motion_designs?: MotionDesignSpec[]; spatial_interactions?: SpatialInteractionSpec[]; gear_states?: GearStateSpec[]; camera_cut_points?: number[]; load_assessment?: PromptLoadAssessment;
  trim_hint?: { policy?: "keep_full" | "keep_head" | "keep_tail" | string; narrative_anchor?: string };
  action_feasibility?: { risk_level?: string; mitigation?: string };
  beat_summary?: string; summary?: string; referenced_assets?: string[];
  dialogue_lines?: Array<{ speaker: string; vocal_bracket?: string; line: string }>;
  silence_lock?: boolean; prompt?: string; video_prompt_15s?: string; prompt_dialect?: string; prompt_variants?: Record<string, string>;
}
/** 单集脱水剧本与分镜包。 */
export interface DramaEpisode {
  adaptation_goal?: import("./adaptation").AdaptationGoal;
  action_timing_review?: import("./actionTiming").ActionTimingReview;
  episode_num: number;
  source_chapter_num?: number;
  episode_id?: string;
  structural_verification?: { preflight_notes?: string[] };
  title: string;
  target_duration_sec?: number; planned_cut_sec?: number; director_target_sec?: number; duration_ceiling?: boolean; duration_exact?: boolean; duration_report?: import("./cutLength").DurationReport;
  aspect_ratio?: string;
  dialogue_mode?: "audio_video_sync" | "silent_post_dub" | string;
  target_video_model?: string;
  available_prompt_dialects?: string[];
  episode_outline: string;
  episode_script: string;
  quality_gate_status?: string;
  director_review_tasks?: string[];
  script_fingerprint?: string;
  bgm_cue_sheet?: BgmCueSheet | null;
  video_15s_blocks: VideoShotBlock[];
}
/** 归一化后的 `drama_pack.json` 结构。 */
export interface DramaPack {
  schema_version?: string;
  compile_config?: ScriptCompileConfig;
  episodes: DramaEpisode[];
}

/** 单个配乐方向（Direction A / B）。 */
export interface MusicDirection {
  direction_id: string;
  direction_name: string;
  recommended?: boolean;
  musical_dna?: {
    lead_instruments?: string[];
    key_and_mode?: string;
    default_bpm?: number;
    style_anchor_en?: string;
    mixing_notes?: string;
  };
  pure_instrumental_beds?: Array<{
    track_id?: string;
    title: string;
    usage_scenario?: string;
    bpm?: number;
    dialogue_ducking_db?: number;
    suno_api?: { payload?: { style?: string; prompt?: string } };
    minimax_music_api?: { payload?: { prompt?: string; lyrics?: string } };
  }>;
  episode_scene_cues?: Array<{
    episode_num: number;
    cue_title?: string;
    title?: string;
    dialogue_ducking_db?: number;
    hard_mute_points?: string[];
    suno_api?: { payload?: { style?: string; prompt?: string } };
    minimax_music_api?: { payload?: { prompt?: string } };
  }>;
  character_vocal_songs?: Array<{
    title?: string;
    song_title?: string;
    singer_character?: string;
    vocal_character?: string;
    lyrics?: string;
    lyrics_structured?: string;
    suno_api?: { payload?: { style?: string; personaName?: string; prompt?: string } };
    minimax_music_api?: { payload?: { refer_voice?: string; prompt?: string; lyrics?: string } };
  }>;
}
/** 归一化后的 `music_pack.json` 结构。 */
export interface MusicPack {
  story_score?: import("./music").StoryScore;
  schema_version?: string;
  selected_direction_id?: string;
  directions: MusicDirection[];
}
/** 通用创作材料导出选项与回执。 */
export interface GeneralExportOptions {
  includeNovel: boolean;
  includeScripts: boolean;
  includeSettingsAndAudio: boolean;
}

export interface GeneralExportReceipt {
  slug: string;
  outputDir: string;
  exportedFilesCount: number;
  copiedVoiceFilesCount: number;
}

/** AI-Canvas 深度融合专区导出选项与回执。 */
export interface AiCanvasExportOptions {
  nativeProject?: boolean;
  postMode?: "off" | "director" | "score" | "effects";
  postEpisode?: number;
  bgmDirectionChoice: "A" | "B" | "AB";
  videoAspectRatio: "9:16" | "16:9";
  includeLocalVoiceClips: boolean;
  includeIllustratedAudiobook?: boolean;
  targetVideoPromptDialect?: string;
}

export interface ExportBundleReceipt {
  nativeProjectPath?: string;
  post?: { episode: number; shots: number; seconds: number; music?: string | null; sounds: string[]; notes: string[] };
  slug: string; exportDir: string; aicanvasPath: string; aicassetsPath: string;
  aicanvasBytes: number; aicassetsBytes: number; archiveSha256: string;
  assetCount: number; episodeCount: number; packedVoiceClips: number;
}
