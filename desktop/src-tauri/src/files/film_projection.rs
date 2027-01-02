//! 将选定的摄影镜头投影到原生生成任务。保留导演原始切点，模型时长只用于请求。
use super::archive_assets::BuiltDramaAssets;
use super::film_delivery::FilmDeliveryInput;
use crate::drama::{
    normalizer::normalize_drama_pack,
    short_film::{FilmStoryboardShot as Shot, VerifiedFilmDeliverySnapshot as Snapshot},
    shotlist_postprocess::{collect_visual_asset_tokens, sync_episode_derived_fields},
    video_prompt_adapter::{enforce_video_block_limits, resolve_video_model_spec, VideoModelSpec},
};
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};

fn ms(sec: f64) -> i64 {
    (sec * 1000.).round() as i64
}
fn sec(t: i64) -> f64 {
    t as f64 / 1000.0
}

#[path = "film_grouping.rs"]
mod grouping;
#[path = "film_reference_plan.rs"]
mod reference_plan;
#[path = "film_voice_plan.rs"]
mod voice_plan;
use grouping::{groups, FramePlan};
/// 引用与单镜时长可以独立诊断。引用未通过也给出所有需要调整的切点。
pub(super) fn plan(
    snapshot: &Snapshot,
    input: &FilmDeliveryInput,
    styled: &mut Value,
    warnings: &mut Vec<String>,
) -> AppResult<Vec<FramePlan>> {
    reference_plan::plan(snapshot, input.assets, styled, warnings).map_err(|mut err| {
        if let Some(b) = &snapshot.storyboard {
            for issue in grouping::timing_issues(
                &b.shots,
                resolve_video_model_spec(&input.dialect),
                input.format == "canvas",
            ) {
                err.message.push('\n');
                err.message.push_str(&issue);
            }
        }
        err
    })
}

#[path = "film_prompt.rs"]
mod prompt;
use prompt::format_prompt;

/// 从同一份只读计划生成所有任务。归档器不得再次通过自然语言猜测引用。
#[allow(clippy::too_many_arguments)]
pub(super) fn project(
    snapshot: &Snapshot,
    input: &FilmDeliveryInput,
    styled: &Value,
    voices: &Value,
    music: Option<&Value>,
    assets: &BuiltDramaAssets,
    mut plans: Vec<FramePlan>,
    warnings: &mut Vec<String>,
) -> AppResult<Value> {
    let spec = resolve_video_model_spec(&input.dialect);
    let board = snapshot
        .storyboard
        .as_ref()
        .ok_or_else(|| AppError::invalid("缺少分镜"))?;
    if input.voices {
        voice_plan::assign(&board.shots, &mut plans, assets, warnings)?;
    }
    // 明确的静态字卡在原生编辑器落版，保留原稿时码，不与实拍任务合并。
    if input.format == "canvas" {
        for (shot, plan) in board.shots.iter().zip(&mut plans) {
            plan.card = super::post::film::is_card(shot);
        }
        if plans.iter().all(|p| p.card) {
            return Err(AppError::invalid(
                "全片仅含文字卡，没有可锚定的画布视频节点，请选择通用交付包",
            ));
        }
    }
    let visual_style = styled["visual_style_anchor"].as_str().unwrap_or("").trim();
    let mut blocks = Vec::new();
    let mut spoken = false;
    for (i, task) in groups(&board.shots, &plans, spec, &snapshot.commission.content_language, visual_style)?
        .into_iter()
        .filter(|t| !plans[t.start].card)
        .enumerate()
    {
        let shots = &board.shots[task.start..task.end];
        let start = ms(shots[0].start_sec);
        let end = ms(shots.last().unwrap().end_sec);
        let target = sec(end - start);
        let dur = (target.ceil() as u32).max(spec.min_sec);
        let mut lines = Vec::new();
        let mut cameras = Vec::new();
        for (offset, s) in shots.iter().enumerate() {
            let mut speech = Vec::new();
            for d in &s.dialogue {
                lines.push(json!({"speaker":d.speaker,"line":d.line,"delivery":d.delivery,"vocal_bracket":d.vocal_note}));
                speech.push(json!({"speaker":d.speaker,"text":d.line,"delivery":d.delivery,"vocal_note":d.vocal_note}));
            }
            let shot_plan = &plans[task.start + offset];
            let shot_visual_tags: Vec<String> = shot_plan
                .declared_order
                .iter()
                .filter(|t| task.tags.iter().any(|u| u == *t))
                .cloned()
                .collect();
            cameras.push(json!({"id":s.shot_id,"start_ms":ms(s.start_sec)-start,"end_ms":ms(s.end_sec)-start,
                "frame":s.visual_action,"shot_size":s.shot_size,"camera":s.camera_movement,"voices":speech,
                "visual_tags":shot_visual_tags,"transition":s.transition,"sound":s.ambient_sfx,
                "music_cue":s.music_cue,"subtitle":s.subtitle_text}));
        }
        spoken |= !lines.is_empty();

        let mut block = json!({
            "block_index":i+1,"duration_sec":dur,"generation_duration_sec":dur,"target_duration_sec":target,
            "trim_hint":{"policy":if (dur as f64)>target {"trim_tail"}else{"keep_full"},"end_sec":target},
            "time_range":format!("{}–{}s",sec(start),sec(end)),"aspect_ratio":input.aspect,
            "camera_shots":cameras,"dialogue_lines":lines,"referenced_assets":task.tags,
            "reference_policy":"film_planned_v1","reference_audio_ms":task.audio_ms,"text_only_assets":task.text,
            "shot_size":shots[0].shot_size,"camera":shots[0].camera_movement,"beat_summary":shots[0].visual_action,
            "prompt_dialect":spec.id,"prompt":task.prompt,"no_sub_no_bgm_lock":true,
        });
        enforce_video_block_limits(&mut block, spec);
        if block.get("ref_limit_overflow").is_some()
            || block["prompt"].as_str().unwrap_or("").chars().count() > spec.max_prompt_chars
        {
            return Err(AppError::invalid(format!(
                "第 {} 段超过 {} 参考素材或提示词上限，请调整绑定或切分镜头",
                i + 1,
                spec.display_name
            )));
        }
        if !agrees(&block, block["prompt"].as_str().unwrap_or_default()) {
            return Err(AppError::invalid(format!(
                "第 {} 段的引用与交付清单不符，请将正文中的素材标签移到分镜的素材 ID 栏",
                i + 1
            )));
        }
        blocks.push(block);
    }
    let mut ep = json!({
        "episode_num":1,"title":board.title,"episode_script":snapshot.script.script_text,
        "target_video_model":spec.id,"video_15s_blocks":blocks,"aspect_ratio":input.aspect,
        "dialogue_mode":if spoken {"audio_video_sync"} else {"silent_story"},
        "adaptation_goal":snapshot.commission.delivery_goal,
    });
    sync_episode_derived_fields(&mut ep, styled, voices, music);
    ep["target_duration_sec"] = json!(board.shots.last().unwrap().end_sec.ceil() as u64);
    normalize_drama_pack(Some(
        json!({"episodes":[ep],"compile_config":{"noSubNoBgmLock":true},
        "source":{"type":"short_film","commissionRev":snapshot.commission.revision,
        "scriptRev":snapshot.script.script_rev,"storyboardRev":board.storyboard_rev}}),
    ))
    .ok_or_else(|| AppError::invalid("无法生成分镜包"))
}

fn agrees(block: &Value, prompt: &str) -> bool {
    agrees_with_refs(block, prompt, true)
}

fn agrees_with_refs(block: &Value, prompt: &str, include_voice: bool) -> bool {
    static TAG: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"@drama\{[^{}]+\}").unwrap());
    let mut seen = std::collections::HashSet::new();
    let actual = TAG
        .find_iter(prompt)
        .map(|m| m.as_str())
        .filter(|s| seen.insert(*s));
    actual.eq(block["referenced_assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|tag| include_voice || !tag.contains("#voice/")))
}

/// 最后一跳核对真正送入归档的生成节点，防止清理器把变体、音色等退化成纯文本。
pub(super) fn verify_canvas(
    pkg: &super::archive_v4::BuiltV4Package,
    blocks: &[Value],
    input: &FilmDeliveryInput,
) -> AppResult<()> {
    let raw = pkg
        .json_entries
        .iter()
        .find(|x| x.path == "canvases.json")
        .ok_or_else(|| AppError::archive("缺少短片画布"))?;
    let canvases: Vec<Value> =
        serde_json::from_slice(&raw.bytes).map_err(|_| AppError::archive("无法读取短片画布"))?;
    // 表格的 note 存视觉卡，音色只在实际视频节点提示词中。
    let mut rows = canvases
        .iter()
        .flat_map(|c| c["nodes"].as_array().into_iter().flatten())
        .filter(|n| n["type"] == "ai-shotlist")
        .flat_map(|n| n["data"]["shotlistRows"].as_array().into_iter().flatten());
    let mut nodes = canvases
        .iter()
        .flat_map(|c| c["nodes"].as_array().into_iter().flatten())
        .filter(|n| n["type"] == "ai-video");
    for (i, b) in blocks.iter().enumerate() {
        let resolution = input.resolution()?;
        let expected_prompt = b["prompt"].as_str().unwrap_or("").trim();
        let ok = nodes
            .next()
            .filter(|n| {
                n["data"]["seedanceResolution"] == resolution
                    && n["data"]["seedanceRatio"] == input.aspect
                    && n["data"]["seedanceDuration"] == b["generation_duration_sec"]
            })
            .and_then(|n| n["data"]["prompt"].as_str())
            .is_some_and(|p| agrees(b, p) && p.trim() == expected_prompt);
        let row_ok = rows
            .next()
            .and_then(|r| r["note"].as_str())
            .is_some_and(|p| agrees_with_refs(b, p, false));
        if !ok || !row_ok {
            return Err(AppError::archive(format!(
                "归档后第 {} 段的实际引用有变化，已阻止发布，请检查素材或音色绑定",
                i + 1
            )));
        }
    }
    if nodes.next().is_some() || rows.next().is_some() {
        return Err(AppError::archive("归档生成节点与短片任务数不符"));
    }
    Ok(())
}

/// 转写不许吞台词、改顺序、挪走引用，或把半截文本作为成品。
pub(super) fn check_adaptation(before: &Value, after: &Value, dialect: &str) -> AppResult<()> {
    let path = "/episodes/0/video_15s_blocks";
    let source = before
        .pointer(path)
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::invalid("缺少源分镜"))?;
    let output = after
        .pointer(path)
        .and_then(Value::as_array)
        .filter(|r| r.len() == source.len())
        .ok_or_else(|| AppError::llm("转写任务数不一致"))?;

    for (i, (a, b)) in source.iter().zip(output).enumerate() {
        let err = || {
            AppError::llm(format!(
                "转写后第 {} 段的台词、引用或长度不符，未发布。仍可本地导出",
                i + 1
            ))
        };
        let text = b["prompt"]
            .as_str()
            .filter(|s| {
                !s.trim().is_empty()
                    && s.chars().count() <= resolve_video_model_spec(dialect).max_prompt_chars
            })
            .ok_or_else(err)?;
        if !agrees(a, text)
            || a["referenced_assets"] != b["referenced_assets"]
            || b["reference_policy"] != a["reference_policy"]
        {
            return Err(err());
        }
        super::film_h3_contract::verify_adapted_block(i, a, text, dialect)?;
    }
    Ok(())
}
