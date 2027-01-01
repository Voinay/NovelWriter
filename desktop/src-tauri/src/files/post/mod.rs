//! 后期方案仅由本地分镜与音频库导出。短片保留文字轨，仅显式连接后读取成片。
pub(super) mod film;
mod bridge;
mod cues;
mod preview;
pub use preview::{preview_story_sound,SoundPreview};
mod session;
mod story;
#[cfg(test)]
mod story_tests;
#[cfg(test)]
pub(super) mod tests;
mod timeline;
mod timing;
mod tails;
mod watch;

use super::archive_media::MediaSource;
use super::archive_nodes::AiCanvasExportOptions;
use crate::response::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) use watch::control;
pub use watch::Status;

/// 声音策略不改变拍摄节点的原有无配乐锁。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Off,
    Director,
    Score,
    Effects,
}

/// 导出回执只含可读摘要，不包含目录、令牌或可执行参数。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    episode: u32,
    shots: usize,
    seconds: f64,
    music: Option<String>,
    sounds: Vec<String>,
    notes: Vec<String>,
    #[serde(default)]
    media_consumption_only: bool,
    #[serde(default)]
    generation_permitted: bool,
}

#[derive(Clone)]
struct Shot {
    id: String,
    start: f64,
    length: f64,
    requested: f64,
    keep_tail: bool,
    dialogue: bool,
    relay: bool,
    quiet: bool,
}

#[derive(Clone)]
struct Cue {
    id: String,
    name: String,
    at: f64,
    length: f64,
    ambience: bool,
    detail: bool,
    offset: f64,
    after_action: bool,
    tail: Option<tails::Tail>,
}

#[derive(Clone)]
pub(crate) struct Plan {
    episode: u32,
    signature: String,
    film: Option<film::Film>,
    shots: Vec<Shot>,
    cues: Vec<Cue>,
    music: Option<(String, String)>,
    window: Option<story::Window>,
    summary: Summary,
}

pub(super) struct Prepared {
    pub(super) plan: Plan,
    pub(super) media: Vec<(String, String, MediaSource)>,
}

impl Prepared {
    pub(super) fn summary(&self) -> Summary {
        self.plan.summary.clone()
    }

    pub(super) fn attach(&self, ep: u32, nodes: &mut Vec<Value>) -> Option<Value> {
        if self.plan.episode != ep {
            return None;
        }
        let canvas = format!("canvas-ep-{ep:03}");
        let anchor = &self.plan.shots[0].id;
        let display = nodes.iter().filter_map(|n| n["data"]["displayId"].as_u64()).max().unwrap_or(0) + 1;
        let top = nodes.iter().filter_map(|n| n["position"]["y"].as_i64()).max().unwrap_or(0) + 850;
        for (i, (id, rel, _)) in self.media.iter().enumerate() {
            let name = if let Some((_, title)) = self.plan.music.as_ref().filter(|m| m.0 == *id) {
                title
            } else {
                &self.plan.cues.iter().find(|c| c.id == *id)?.name
            };
            nodes.push(
                json!({"id":id,"type":"source-audio","position":{"x":80+(i%5)*420,"y":top+(i/5*240) as i64},
                "data":{"type":"source-audio","role":"source","status":"success","displayId":display+i as u64,
                "label":name,"fileName":rel.rsplit('/').next(),"relativePath":rel,"audioUrl":rel,
                "nodeWidth":360,"nodeHeight":180}}),
            );
        }
        if let Some(f) = &self.plan.film {
            for n in nodes.iter_mut().filter(|n| n["type"] == "ai-video") {
                n["data"]["seedanceResolution"] = json!(f.input.resolution().ok()?);
            }
            nodes.push(json!({"id":format!("node-ep-{ep:03}-film-edit"),"type":"source-text",
                "position":{"x":80,"y":top + self.media.len().div_ceil(5) as i64 * 240},
                "data":{"type":"source-text","role":"source","status":"success","displayId":display+self.media.len() as u64,
                "label":"导演方案 · 剪辑与声画提示","output":f.notes,"nodeWidth":680,"nodeHeight":500}}));
        }
        let mut tracks=self.plan.empty();
        for clip in tracks.as_array_mut()?.iter_mut().flat_map(|t|t["clips"].as_array_mut().into_iter().flatten()){
            clip["fileName"]=json!("文字");
        }
        Some(json!({"records":[{"id":format!("{canvas}::{anchor}"),"projectId":canvas,"nodeId":anchor,
            "name":self.plan.name(),"schemaVersion":1,"nodeIds":[anchor],"tracks":tracks,
            "output":self.plan.output(),"createdAt":1,"updatedAt":1}]}))
    }
}

fn initial_output() -> Value {
    json!({"width":1080,"height":1920,"frameRate":24})
}

impl Plan {
    fn name(&self) -> String {
        format!("第{}集 · 自动剪辑 · {}", self.episode, self.signature)
    }
    fn output(&self)->Value {
        self.film.as_ref().map_or_else(initial_output,film::Film::output)
    }
    fn empty(&self) -> Value {
        let mut tracks = vec![json!({"id":format!("nw-{}",self.signature),"kind":"video","name":"等待本集成片","clips":[]})];
        if let Some(overlay)=self.film.as_ref().and_then(|f| f.overlay(true)){tracks.push(overlay)}
        Value::Array(tracks)
    }
    fn ids(&self) -> Vec<String> {
        let mut all = self.shots.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        for k in self.music.iter().map(|m| &m.0).chain(self.cues.iter().map(|c| &c.id)) {
            if !all.contains(k) {
                all.push(k.clone())
            }
        }
        all
    }
}

pub(super) fn prepare(root: &Path, proj: &Path, drama: &Value, opts: &AiCanvasExportOptions) -> AppResult<Option<Prepared>> {
    if opts.post_mode == Mode::Off {
        return Ok(None);
    }
    let ep_num = opts.post_episode.max(1);
    let ep = drama["episodes"]
        .as_array()
        .and_then(|eps| {
            eps.iter()
                .enumerate()
                .find(|(i, e)| e["episode_num"].as_u64().unwrap_or((i + 1) as u64) == ep_num as u64)
        })
        .map(|(_, e)| e)
        .ok_or_else(|| AppError::invalid("未找到指定分集，无法启用自动后期"))?;
    let blocks = ep["video_15s_blocks"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| AppError::invalid("自动后期需要有效的视频分段"))?;
    if ep["compile_status"].as_str().is_some_and(|s| s != "completed") || ep["quality_gate_status"] == "blocked"
    {
        return Err(AppError::invalid("该分集尚未通过制作检查，不能自动剪辑"));
    }
    let mut shots = vec![];
    let mut seconds = 0.;
    for (i, b) in blocks.iter().enumerate() {
        let requested = b["generation_duration_sec"].as_f64().or_else(|| b["duration_sec"].as_f64()).unwrap_or(0.);
        if !(0.1..=15.).contains(&requested) {
            return Err(AppError::invalid("视频分段时长须在 0.1 到 15 秒之间"));
        }
        let row = &ep["shotlist_rows"][i];
        let dialogue = b["dialogue_lines"].as_array().is_some_and(|v| !v.is_empty())
            || row["dialogue"].as_str().is_some_and(|s| !s.trim().is_empty())
            || b["camera_shots"]
                .as_array()
                .is_some_and(|v| v.iter().any(|c| c["voices"].as_array().is_some_and(|s| !s.is_empty())));
        let policy = b.pointer("/trim_hint/policy").and_then(Value::as_str);
        let length = if !dialogue && matches!(policy, Some("keep_head" | "keep_tail")) {
            crate::drama::kept_task_ms(b) as f64 / 1000.
        } else { requested };
        if !(0.1..=requested).contains(&length) {
            return Err(AppError::invalid("成片保留时长与视频任务不一致，请检查裁剪建议"));
        }
        shots.push(Shot {
            requested,
            keep_tail: length < requested && policy == Some("keep_tail"),
            id: format!("node-ep-{ep_num:03}-video-{:02}", i + 1),
            start: seconds,
            length,
            dialogue,
            relay: b["continuity_mode"] == "continue_tail" || b["opening_frame_mode"] == "relay_tail",
            quiet: cues::quiet(ep, b, i),
        });
        seconds = ((seconds + length) * 1000.).round() / 1000.;
    }
    if seconds > 300. || shots.len() > 100 {
        return Err(AppError::invalid("自动剪辑单集限 300 秒和 100 个分段，请关闭自动后期或拆集"));
    }
    let review_needs = ep["quality_gate_status"] == "needs_review";
    let tech_not_ready = ep["technical_render_ready"] == false;
    let mut summary = Summary {
        episode: ep_num, seconds, shots: shots.len(), music: None, sounds: vec![], notes: vec![],
        media_consumption_only: tech_not_ready || review_needs,
        generation_permitted: false,
    };
    if shots.windows(2).any(|s| s[1].relay && s[0].requested > s[0].length && !s[0].keep_tail) {
        summary.notes.push("按分镜从片尾去掉生成余量，接力处请复核动作和交接帧。".into());
    }
    if tech_not_ready {
        summary.notes.push("该分集未标记为技术可开拍，仅允许消费已完成素材，不授予新生成权限。".into());
    }
    if review_needs {
        summary.notes.push("该分集仍处待复核状态（needs_review），仅允许消费已有成片素材。".into());
    }
    // Each explicit handoff owns only its own untouched blank editor, including repeat exports.
    let signature = uuid::Uuid::new_v4().simple().to_string();
    let plan = Plan { episode: ep_num, signature, film:None, shots, cues: vec![], music: None, window: None, summary };
    cues::design(root, proj, ep, opts.post_mode, plan).map(Some)
}

pub(super) fn publish(root: &Path, slug: &str, digest: &str, post: Option<&Prepared>) {
    watch::publish(root, slug, digest, post.map(|p| p.plan.clone()))
}
