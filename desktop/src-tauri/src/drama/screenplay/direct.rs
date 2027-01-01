//! 新排演、断点恢复与本地时长候选均走相同的场景、引用预算和时间轴检查。
use super::*;
use crate::drama::video_prompt_adapter::VideoModelSpec;

/// 导演排演所依赖的原始预算和素材。
pub(super) struct Stage<'a> {
    pub(super) cfg: &'a ScriptCompileConfig,
    pub(super) restored_voice: Option<usize>,
    pub(super) min: u32,
    pub(super) max: u32,
    pub(super) spec: VideoModelSpec,
    pub(super) styled: &'a Value,
    pub(super) cast: &'a Value,
    pub(super) drama_dir: &'a std::path::Path,
}
impl Stage<'_> {
    /// 共享正式投影和硬性预算检查。
    pub(super) fn project(&self, doc: &Value, plan: &Value) -> Result<(Value, Value), String> {
        let (mut ep, mut bp) = self.project_once(doc, plan)?;
        if let Some((candidate, change)) = rehearse_length::candidate(self.cfg, plan, &ep, self.min, self.max)
            .or_else(|| rehearse_length::restore_speech(self.cfg, plan, &ep, self.restored_voice?))
        {
            if let Ok((mut trial, blueprint)) = self.project_once(doc, &candidate) {
                if boundaries::meets_duration(&trial) && rehearse_length::consistent(&ep, &trial) {
                    trial["timing_adjustment"] = change;
                    ep = trial;
                    bp = blueprint;
                }
            }
        }
        rehearse_length::check(&ep)?;
        Ok((ep, bp))
    }
    fn project_once(&self, doc: &Value, plan: &Value) -> Result<(Value, Value), String> {
        let (mut ep, mut bp) = projection::project(doc, plan.clone(), self.cfg, self.min, self.max)?;
        scenes::select(&mut ep, &mut bp, self.styled, self.drama_dir);
        contract::check_budget(
            &ep,
            self.spec,
            &crate::drama::voice_requirements::VoiceRoster::new(self.styled, self.cast),
        )?;
        self.cfg.bind_timing(&mut ep, self.max).map_err(|e| e.message)?;
        timeline::align(&mut ep)?;
        Ok((ep, bp))
    }
    /// 仅返回复验通过的候选及制片人应当看到的差异。
    pub(super) fn proposal(&self, doc: &Value, plan: &Value) -> Option<(Value, String)> {
        let (p, mut preview) = schedule_review::offer(plan, self.max)?;
        let (ep, _) = self.project(doc, &p).ok()?;
        for t in ep["video_15s_blocks"].as_array()? {
            for s in t["camera_shots"].as_array()? {
                if s["shows_source"] == "next_shot_explicit" {
                    preview.push_str(&format!(
                        "\n镜 {} 的重复证据 {} 按相邻两镜各自的拍号登记。",
                        s["shot_id"], s["shows_normalized_from"]
                    ));
                }
            }
            for note in t["event_timing_notes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                preview.push_str(&format!("\n{note}"));
            }
        }
        Some((p, preview))
    }
}
