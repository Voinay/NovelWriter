/**
 * 通用导演规划、物理事件切镜保护、意图驱动运动设计、多维装备状态与本地负载评估类型定义。
 * 全部为可选字段，100% 向后兼容既有 `drama_pack.json` 与 `AI-Canvas` v4 导出结构。
 */

/** 镜头开场构图模式：区分接力尾帧、独立镜运动中段入镜与空场定场。 */
export type OpeningFrameMode = 'relay_tail' | 'in_medias_res' | 'establishing_empty';

/** 单次生成任务内部的连续物理事件切镜保护规则。 */
export interface PhysicalEventSpec {
  event_id: string;
  description?: string;
  start_sec?: number;
  end_sec?: number;
  camera_cut_policy: 'avoid_during_action' | 'allow_match_cut';
  start_state?: string;
  end_state?: string;
  preferred_cut_points?: Array<'before_motion' | 'after_completion'>;
}

/** 意图驱动的动作运动设计（避免模板化统一表演）。 */
export interface MotionDesignSpec {
  subject: string;
  intent?: string;
  agency?: 'active' | 'passive';
  emotional_motivation?: string;
  direction?: string;
  speed_profile?: string;
  contact_or_gap?: string;
  outcome?: string;
  follow_through?: string;
}

/** 空间与动作可达性校核条目。 */
export interface SpatialInteractionSpec {
  actor: string;
  target: string;
  actor_node?: string;
  target_node?: string;
  relative_position?: string;
  interaction_range?: string;
  trajectory?: string;
  elevation_relation?: string;
  contact_possible?: boolean;
}

/** 多维可选装备/道具状态（适用全题材各类道具）。 */
export interface GearStateSpec {
  prop_id?: string;
  name?: string;
  owner?: string;
  holder?: string;
  attachment?: string;
  visibility?: string;
  usage_state?: string;
  physical_state?: string;
  condition?: string;
  quantity?: number;
  transferred_to?: string;
}

/** 本地程序计算的软风险提示词负载评估（仅供参考，非模型硬上限）。 */
export interface PromptLoadAssessment {
  level: 'low' | 'moderate' | 'overloaded';
  whitespace_tokens: number;
  effective_units?: number;
  char_count: number;
  section_tokens: Record<string, number>;
  image_ref_count: number;
  total_timecode_mentions?: number;
  unique_action_segments?: number;
  camera_cut_count?: number;
  time_beats_count?: number;
  factors: string[];
  suggestions: string[];
  advisory_only?: boolean;
}
