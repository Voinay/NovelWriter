//! 可选剧本先行流程。编剧只给戏，导演独占摄影与分组，按需加做动作对时。
use super::shotlist_compiler::{sha256_hex, ScriptCompileConfig};
use crate::novel::llm::LLMClient;
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};

pub(super) mod action_timing;
mod adaptation;
mod continuity_cues;
pub(super) mod source_scope;
#[cfg(test)] mod adaptation_tests;
pub(in crate::drama) mod rehearse_length;
mod cache;
pub(super) mod briefing;
pub(super) mod reference;
pub(super) mod causality;
#[cfg(test)]
mod causal_tests;
mod writer_input;
pub(in crate::drama) mod repair;
mod director_input;
mod direct;
pub(in crate::drama) mod contract;
#[cfg(test)]
mod contract_tests;
mod direction;
#[cfg(test)]
mod direction_tests;
mod grouping;
pub(super) mod boundaries;
mod edits;
pub(in crate::drama) mod cut_boundary;
mod shot_boundary_check;
pub(in crate::drama) mod shot_directives;
pub(in crate::drama) mod patch_format;
mod outcome;
mod evidence;
#[cfg(test)]
mod evidence_tests;
#[cfg(test)]
mod delivery_tests;
mod scheduling;
mod schedule_review;
mod split_guard;
pub(in crate::drama) mod h3_assembler;
pub(in crate::drama) mod stage_reuse;
pub(crate) mod subject_binding;
pub(in crate::drama) mod v2_guard;
pub(in crate::drama) use h3_assembler::{is_supported_version, target_version, unknown_version_error, VERSION_V2};
#[cfg(test)]
mod recovery_tests;
mod preflight;
pub(in crate::drama) mod pending;
mod labels;
#[cfg(test)]
mod rehearsal_tests;
#[cfg(test)]
mod history_tests;
mod viewing;
mod voice;
pub(super) use direction::{audience_pass, source_context};
pub(super) mod native;
mod performance;
#[cfg(test)] mod runtime_tests;
pub(super) mod runtime;
mod projection;
#[cfg(test)]
mod replay;
pub(super) mod review;
#[cfg(test)]
mod revision_tests;
pub(super) mod revisions;
pub(super) mod scenes;
#[cfg(test)]
mod tests;
mod timeline;
pub(super) use cache::{refresh_variants, input_key, invalidate_edits, preserve_unselected, reuse, stage_keys, stamp};
pub(super) use stage_reuse::{resolve_stage_reuse, StageReuse};

/// 作者意图与本集表演要求一起进入两条编导路径和输入指纹。无此字段时保持旧项目原样。
pub(super) fn with_intent(bible: &Value, mut acting: String) -> String {
    if let Some(note) = bible["creative_intent"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        acting.push_str(&format!(
            "\n【作者意图，仅用于理解本集】{note}\n以当集原文、最新改向及选角为准。保留适用的角色动机、行动结果和声画约束，不补演其他集情节，不将创作说明写入台词或视频提示词。\n"
        ));
    }
    acting
}

pub(super) const VERSION: &str = "screenplay/1";
mod writer_prompt;
#[cfg(test)]
mod adaptation_flow_tests;
#[cfg(test)]
use writer_prompt::WRITER;

fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("缺少 {key}"))
}

fn script(doc: &mut Value, source: &str, max_chars: usize) -> Result<String, String> {
    contract::writing(doc)?;
    let mut text = String::new();
    let mut scene = String::new();
    let mut id = 0;
    let mut warnings = Vec::new();
    let beats = doc
        .get_mut("beats")
        .and_then(Value::as_array_mut)
        .filter(|a| !a.is_empty())
        .ok_or("空剧本")?;
    for (i, b) in beats.iter_mut().enumerate() {
        let loc = required(b, "scene")?;
        if loc != scene {
            scene = loc.into();
            text.push_str(&format!("【{scene}】\n"));
        }
        let quote = required(b, "source")?;
        let (actual, range) = review::locate(source, quote)
            .ok_or_else(|| format!("节拍 {} 引文无法定位或引号归一后有歧义", i + 1))?;
        b["source"] = json!(actual);
        b["source_utf16"] = range;
        required(b, "audience")?;
        adaptation::normalize(b, source, i + 1)?;
        text.push_str(&format!("△ {}\n", required(b, "action")?));
        b["beat_id"] = json!(i + 1);
        if let Some(lines) = b.get_mut("lines") {
            for line in lines.as_array_mut().ok_or("lines 必须为数组")? {
                id += 1;
                let name = required(line, "speaker")?;
                required(line, "receiver")?;
                let words = required(line, "line")?;
                if words.contains(['<', '>', '\n', '\r'])
                    || words.contains("@drama")
                    || words.contains("[Shot")
                {
                    return Err(format!("台词 {id} 含非法控制符"));
                }
                let char_len = words.chars().count();
                if max_chars > 0 && char_len > max_chars {
                    warnings.push(format!("台词 {id} 长 {char_len} 字（参考建议 <= {max_chars} 字，已保留原声未拆改）"));
                }
                if !matches!(
                    required(line, "voice_source_type")?,
                    "named_character" | "named_offscreen" | "named_announcer"
                        | "anonymous_pa" | "anonymous_radio" | "crowd_ambience" | "device_prompt"
                ) {
                    return Err(format!("台词 {id} 声源类别未知"));
                }
                text.push_str(&format!("{name}（{}）{words}\n", line["vocal_bracket"].as_str().unwrap_or("自然")));
                line["line_id"] = json!(id);
            }
        }
        evidence::resolve(b, source, i + 1)?;
        direction::verify_beat(b, i + 1)?;
    }
    direction::check_setups(beats)?;
    if !warnings.is_empty() {
        doc["script_warnings"] = json!(warnings);
    }
    Ok(text)
}

/// 编导沿用 reasoning 槽位。仅新生成稿件可在集内额度下局部修订。
#[allow(clippy::too_many_arguments)]
pub(super) async fn compile(
    client: &LLMClient, repairs: &mut repair::Budget,
    ep: u32,
    chapter: &str,
    context: &str,
    voice_context: &str,
    music_brief: &str,
    tokens: &[String],
    roster: Option<&Value>,
    directives: &crate::drama::episode_context::RoleDirectiveBundle,
    cfg: &ScriptCompileConfig,
    min: u32,
    max: u32,
    spec: crate::drama::video_prompt_adapter::VideoModelSpec,
    styled: &Value,
    cast: &Value,
    drama_dir: &std::path::Path,
    input_key: &str,
    resume: Option<&pending::Resume>,
    pre_locked: Option<(Value, String)>,
) -> AppResult<(Value, Value)> {
    let limit = cfg.max_line_chars.clamp(10, 40);
    let writer = writer_prompt::build(cfg, directives, limit);
    let attempt = pending::Attempt::new(drama_dir,ep,input_key,cfg,&[&writer,context,voice_context,music_brief])?;
    let (original, proposal, doc, text) = if let Some((locked_sp, locked_text)) = pre_locked {
        stage_reuse::verify_locked_screenplay(&locked_sp, chapter).map_err(AppError::invalid)?;
        (locked_sp.clone(), None, locked_sp, locked_text)
    } else {
        let (orig, prop) = if let Some(req) = resume {
            attempt.restore(req)?
        } else {
            (repairs.draft(client,&format!("drama_screenplay_ep{ep:02}"),&writer,
                &format!("{context}\n{voice_context}"),chapter,16_384,crate::novel::llm::JsonPolicy::Checked(writer_input::prepare),
                |v|repair::writer(v,chapter,limit as usize,cfg)).await?, None)
        };
        let mut parsed = orig.clone();
        writer_input::prepare(&mut parsed).map_err(AppError::llm)?;
        let rendered = script(&mut parsed, chapter, limit as usize).map_err(AppError::llm)?;
        (orig, prop, parsed, rendered)
    };
    cfg.check_silence(&doc)?;
    let (images, audios) = (spec.max_images, spec.max_audios);
    let (brief, voices) = briefing::director(&doc, voice_context);
    let director=format!("{brief}\n{}\n{}画幅{}，每组目标1.5至{max}秒，请求{min}至{max}秒，每次生成最多{images}张图（接力占一张）、{audios}个不同具名声纹（含画外，重复只算一次），每组重新计算。超限则在自然停顿处分组，连续动作或半句内部不能拆。不得以字幕替换对白。{}",super::staging::PLAN,cfg.director_timing(),cfg.aspect_ratio,directives.director_skills);
    let director=format!("{director} 图与声纹合计上限{}。按每个机位入画的主体而非全场清单计图。先把每一句读完，再核算这一组。若接力，场景已占1图，则剩余{}图给不同形态、人物和物件。",spec.max_total_refs,images.saturating_sub(2));
    let timing = runtime::rehearsal(&doc,cfg,min) + &performance::brief(&doc) + &causality::sequence::rehearsal(&doc,cfg.screenplay_v2)
        + &outcome::brief(&doc, chapter)
        + &continuity_cues::brief(&doc)
        + &super::visual_review::director_variants(tokens,chapter,roster,styled)
        + &scenes::brief(styled, drama_dir)
        + &viewing::brief(&doc).map_err(AppError::llm)?;
    let mut locked=doc.clone();
    // 未分组前产生的配乐表还没有有效任务号，原稿留档，不能用作导演依据。
    locked.as_object_mut().unwrap().remove("bgm_cue_sheet");
    locked.as_object_mut().unwrap().remove("timing_note");
    let stage=direct::Stage{restored_voice:repairs.restored_voice(),cfg,min,max,spec,styled,cast,drama_dir};
    let plan = match proposal {
        Some(p)=>p,
        None=>repairs.draft(client,&format!("drama_ep{ep:02}"), &director,
            &format!("{context}\n{voices}\n{music_brief}\n锁定剧本 {locked}\n{timing}\n直接填入完整任务。交卷前按机位毫秒复算全片，时间紧时先收紧重复过场，保留关键反应、必要停顿与连续动作。每组镜长之和独立受限于 {} 毫秒，最终交付一个 JSON 对象。",max*1000),chapter,16_384,crate::novel::llm::JsonPolicy::Director(director_input::prepare,resume.is_some_and(|r|r.low)),|v|repair::director(&stage,&doc,v))
            .await.map_err(|e|if repairs.replaying(){e}else{attempt.failure(&original,None,e)})?,
    };
    let (mut episode,blueprint)=stage.project(&doc,&plan).map_err(|reason|{
        let candidate=stage.proposal(&doc,&plan);
        let reason=schedule_review::explain(&plan,max,reason);
        if repairs.replaying(){AppError::llm(reason)}else{attempt.failure(&original,candidate,AppError::llm(reason))}
    })?;
    if let Some(source)=blueprint.get("music_source_task") {
        episode["music_source_task"]=source.clone();
    }
    episode["episode_script"] = json!(text);
    episode["screenplay"] = doc;
    if let Some(note) = episode["screenplay"].as_object_mut().and_then(|o|o.remove("timing_note")) {
        episode["timing_note"] = note;
    }
    episode["director_target_sec"] = json!(cfg.target_episode_sec);
    episode["director_version"] = json!(target_version(cfg));
    Ok((episode, blueprint))
}

/// 本集角色方言和音色提示。
pub(super) fn build_voice_accent_guide(voice_cast: &Value) -> String {
    voice_cast
        .get("characters")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let nm = c.get("name")?.as_str()?;
                    let lang = c
                        .get("language_or_dialect")
                        .or_else(|| c.get("dialect_tag"))
                        .and_then(Value::as_str)
                        .unwrap_or("中文·普通话");
                    let sp: String = c
                        .get("voice_design_prompt")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .chars()
                        .take(42)
                        .collect();
                    Some(format!("- {nm}：强制口音/语种【{lang}】（声线：{sp}）"))
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// 不将 H3 的控制符透传给其他模型或后配音分支。
pub(super) fn validate_config(cfg: &ScriptCompileConfig) -> AppResult<()> {
    if cfg.duration_exact && cfg.duration_ceiling {return Err(AppError::invalid("成片上限和精确时长只能选一项"));}
    if (cfg.duration_ceiling || cfg.duration_exact) && cfg.target_episode_sec==0 {return Err(AppError::invalid("指定时长后请填写正整数秒数"));}
    if (cfg.action_timing || cfg.screenplay_v2) && !cfg.screenplay_first {
        return Err(AppError::invalid("动作对时或 v2 结构化编导需要开启剧本先行"));
    }
    if cfg.screenplay_first
        && (cfg.target_video_model != "minimax_h3" || cfg.dialogue_mode != "audio_video_sync")
    {
        return Err(AppError::invalid("剧本先行当前仅支持 H3 原生音画模式"));
    }
    Ok(())
}

/// 仅携带本任务覆盖的剧本事实和视听关系。
pub(super) fn add_context(block: &Value, item: &mut Value) {
    if is_supported_version(&block["director_version"]) {
        for k in [
            "camera_shots", "beat_context", "action_timing_notes", "dialogue_lines",
            "entry_scene_ids", "relay_reason", "relay_from_block_index", "missing_entry_scenes", "final_hold_ms",
        ] {
            if let Some(v) = block.get(k) { item[k] = v.clone(); }
        }
        for (i, shot) in item["camera_shots"].as_array_mut().into_iter().flatten().enumerate() {
            shot["shot_id"] = json!(i + 1);
            if let (Some(t), Some(ms)) = (shot["start_ms"].as_u64(), shot["duration_ms"].as_u64()) {
                shot["end_ms"] = json!(t.checked_add(ms));
            }
            if let Some(obj) = shot.as_object_mut() { obj.remove("episode_start_ms"); }
        }
        if let Some(notes) = block.get("direction_review") { item["direction_review"] = notes.clone(); }
    }
}

/// 全局冲突仍拒绝整批，带任务定位的冲突由 revisions 隔离。
pub(super) fn guard_revisions(ep: &Value, result: &Value, revisions: &[Value]) -> AppResult<()> {
    if let Some(err) = unknown_version_error(&ep["director_version"]) { return Err(AppError::invalid(err)); }
    if !is_supported_version(&ep["director_version"]) { return Ok(()); }
    if let Some(v) = result.get("director_conflicts").filter(|v| {
        !v.as_array().is_some_and(|items| {
            items.iter().all(|item| {
                item["block_index"].as_u64().is_some_and(|n| {
                    n > 0 && n <= ep["video_15s_blocks"].as_array().map_or(0, Vec::len) as u64
                }) && required(item, "reason").is_ok()
            })
        })
    }) {
        return Err(AppError::llm(format!("导演需复核 {v}")));
    }
    for r in revisions {
        for k in r.as_object().into_iter().flat_map(|o| o.keys()) {
            if !matches!(
                k.as_str(),
                "block_index" | "needs_rewrite" | "issues_fixed" | "shot_edits" | "prompt" | "referenced_assets"
            ) {
                return Err(AppError::llm(format!("终审不能修改导演决定 {k}")));
            }
        }
    }
    Ok(())
}

/// 按模型加载对应技能。
pub(super) fn model_skill_hints(m: &str) -> &'static [&'static str] {
    if m.contains("h3") {
        &["h3", "minimax", "storyboard"]
    } else if m.contains("happywan") {
        &["happywan", "wan", "storyboard"]
    } else {
        &["seedance", "storyboard"]
    }
}
