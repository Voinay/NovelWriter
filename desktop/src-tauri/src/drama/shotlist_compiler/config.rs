//! Desktop and batch configuration. Unset adaptation follows the source project.
use serde::{Deserialize, Serialize};
fn default_video_model() -> String {
    "minimax_h3".into()
}

/// 剧本与分镜转制可调参数配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptCompileConfig {
    /// User-selected adaptation. Absent for legacy projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptation_goal: Option<crate::novel::adaptation_goal::AdaptationGoal>,
    pub chapter_nums: Vec<u32>,
    pub target_episode_sec: u32,
    /// 仅在用户明确要求上限时，将超出成片计划标为需复核。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub duration_ceiling: bool,
    /// 精确时长与上限互斥。未指定两者时保持旧项目参考语义。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub duration_exact: bool,
    pub block_duration_sec: u32,
    pub aspect_ratio: String,
    pub max_line_chars: u32,
    pub no_sub_no_bgm_lock: bool,
    pub silence_lock: bool,
    pub dialogue_mode: String,
    pub screenplay_first: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub action_timing: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub screenplay_v2: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disable_auto_repair: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force_full_recompile: bool,
    #[serde(default = "default_video_model")]
    pub target_video_model: String,
}

impl Default for ScriptCompileConfig {
    fn default() -> Self {
        Self {
            adaptation_goal: None,
            chapter_nums: Vec::new(),
            target_episode_sec: 0,
            duration_ceiling: false,
            duration_exact: false,
            block_duration_sec: 15,
            aspect_ratio: "9:16".into(),
            max_line_chars: 18,
            no_sub_no_bgm_lock: true,
            silence_lock: true,
            dialogue_mode: "audio_video_sync".into(),
            target_video_model: default_video_model(),
            screenplay_first: false,
            action_timing: false,
            screenplay_v2: false,
            disable_auto_repair: false,
            force_full_recompile: false,
        }
    }
}

impl ScriptCompileConfig {
    /// 两种编导顺序均以同一成片目标安排取舍，不按字数估任务数。
    pub(in crate::drama) fn timing(&self) -> String {
        use crate::novel::cut_length::{CutLength, DurationMode};
        let mode = if self.duration_exact {
            DurationMode::Exact
        } else if self.duration_ceiling {
            DurationMode::Ceiling
        } else {
            DurationMode::Reference
        };
        CutLength {
            seconds: self.target_episode_sec,
            mode,
        }
        .brief()
    }

    /// 编剧先试演再锁词。取舍说明仅用于工作台，不进入转写提示词。
    pub(in crate::drama) fn writer_timing(&self) -> String {
        let mut note = self.timing();
        if self.target_episode_sec > 0 {
            note.push_str("成片时长以本次规格为准，旧版片长仅作背景。先在心中按自然语速和独立动作试演。时间紧时合并重复信息，保住观众理解结果所需的前提、关系或操作条件，勿靠快念塞词。时间宽裕可展开有依据的反应或演示，不编造事实。请在顶层 timing_note 用一句话说清具体保留、压缩或展开了什么及原因，勿报估算秒数。");
        }
        note
    }

    /// 导演在分组前核算可保留的画面时长，声画并行只计一次。
    pub(in crate::drama) fn director_timing(&self) -> String {
        let mut note = self.timing();
        if self.duration_exact || self.duration_ceiling {
            note.push_str("先给关键动作、反应或可读的演示留时间。对白可跨机位延续，声画重叠只计一次。按各任务实际保留时长复算总和，含对白或不能安全裁剪的任务按整段生成秒数计入，先按整秒预算有原声的组，再用其余组分配剩余时间。收紧重复过场或展开有意义的细节，不能截词、切断动作或用静帧填空。");
        }
        note
    }

    /// 无显式编译配置的快捷入口只继承时长，不重启上次可选调用，首次编译才读取立项意图。
    pub(super) fn resolve(
        config: Option<Self>,
        project: &std::path::Path,
        profile: &crate::novel::presets::CreationProfile,
    ) -> Self {
        use crate::novel::cut_length::DurationMode;
        if let Some(explicit) = config {
            return explicit;
        }
        if let Some(saved) = super::read_json_opt(&project.join("drama/drama_pack.json"))
            .and_then(|v| v.get("compile_config").cloned())
            .and_then(|v| serde_json::from_value::<Self>(v).ok())
        {
            return Self {
                target_episode_sec: saved.target_episode_sec,
                duration_ceiling: saved.duration_ceiling,
                duration_exact: saved.duration_exact,
                ..Self::default()
            };
        }
        let goal = profile.episode_length.unwrap_or_default();
        Self {
            target_episode_sec: goal.seconds,
            duration_exact: goal.seconds > 0 && goal.mode == DurationMode::Exact,
            duration_ceiling: goal.seconds > 0 && goal.mode == DurationMode::Ceiling,
            ..Self::default()
        }
    }

    /// 时长越界交还导演，避免静默裁掉表演或物理事件。
    pub(in crate::drama) fn bind_timing(
        &self,
        ep: &mut serde_json::Value,
        max: u32,
    ) -> crate::response::AppResult<()> {
        for (i, b) in ep["video_15s_blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let target = b["target_duration_sec"]
                .as_f64()
                .or_else(|| b["duration_sec"].as_f64());
            let request = b["generation_duration_sec"].as_f64();
            if [target, request]
                .into_iter()
                .flatten()
                .any(|n| n > max as f64 || n <= 0.)
            {
                return Err(crate::response::AppError::invalid(format!(
                    "任务 {} 时长越界，单次生成最多 {max} 秒，请按自然停顿重新分组。",
                    i + 1
                )));
            }
        }
        ep["duration_exact"] = self.duration_exact.into();
        ep["director_target_sec"] = self.target_episode_sec.into();
        ep["duration_ceiling"] = (self.target_episode_sec > 0 && self.duration_ceiling).into();
        Ok(())
    }

    /// Check explicit speech including H3 dialogue tags, without treating ambient sound as dialogue.
    pub(in crate::drama) fn check_silence(
        &self,
        doc: &serde_json::Value,
    ) -> crate::response::AppResult<()> {
        if self.adaptation_goal != Some(crate::novel::adaptation_goal::AdaptationGoal::Silent) {
            return Ok(());
        }
        for (rows, lines, label) in [
            ("beats", "lines", "剧本拍"),
            ("video_15s_blocks", "dialogue_lines", "分镜任务"),
        ] {
            if let Some(i) = doc[rows].as_array().into_iter().flatten().position(|b| {
                b[lines].as_array().is_some_and(|a| !a.is_empty())
                    || (rows == "video_15s_blocks"
                        && b["prompt"]
                            .as_str()
                            .is_some_and(crate::drama::h3_sections::has_spoken_line))
                    || b["camera_shots"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|s| s["voices"].as_array().is_some_and(|a| !a.is_empty()))
            }) {
                return Err(crate::response::AppError::invalid(format!(
                    "无对白短片第 {} 个{label}包含发声台词。请核对原稿和改编目标，未改写原声。",
                    i + 1
                )));
            }
        }
        Ok(())
    }
}
