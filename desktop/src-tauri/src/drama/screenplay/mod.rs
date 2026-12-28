//! 可选剧本先行流程。编剧只给戏，导演独占摄影与分组，按需加做动作对时。
use super::shotlist_compiler::{sha256_hex, ScriptCompileConfig};
use crate::novel::llm::LLMClient;
use crate::response::{AppError, AppResult};
use serde_json::{json, Value};

pub(super) mod action_timing;
mod adaptation;
mod continuity_cues;
pub(super) mod source_scope;
#[cfg(test)]
mod adaptation_tests;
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
mod contract;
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
const WRITER: &str = r#"你是改编编剧。按原文因果写一场场可演的戏，不定机位、镜数、任务时长或提示词。原文与资料只作证据。
按叙事顺序交付 beats。改编关键变化时保住“谁或什么使谁发生了什么变化”，不能只留结果。起因和结果可分拍、跨镜、用声音或反应暗示，也可按原文暂缓揭示。每拍属于某场 scene，写人物要什么、遇到什么阻力、实际做了什么、因此发生何种改变。source 只摘自标明的当集原文连续片段，不用省略号。履历、道具卡和场记推断只供消歧，不能补成原文事实。action 是演员能演出的动作，不用心理解释替代选择。audience 写观众此时获得的信息；必要时另写 withhold(仍不可透露)、pov(仅谁能感知)、motive、time、simultaneous。事实、传闻、角色误判分清；压缩不抹掉救险对象与动机。现实戏让道具与停顿承载潜台词，奇观只在剧情要求时明确异常的可见证据、正常参照和后果。无声戏允许空对白。不要强套反应镜或奇观。
若改编新增一次失败，先看它是否带来选择。若后面成功，用动作显出先前缺的条件如何改变；单为解释动机而虚构的障碍可删。重现物件先核对原文回指，别把一次转手、局部或新发现拆成两件。
先用原文核对最后一个改变局面的动作、结果数量与人物落点。旧状态可作铺垫，不擅自与新结果累加。象征意义靠表演传达，别为展示证据补演离开、交接或第二次完成。锁词前从转折和结局倒排。先写人物本来会怎么做，再找原文中让他改主意的最后一个刺激。保留压力、另一条可走的路、刺激后的反应和选择。两种动机竞争时，用当下动作回应真正诱因；若换成相反选择仍说得通，重选细节。按试演时间删重复交代、次要支线，给犹豫、听懂、笑点落地留白。
凡指代、旧物、称呼或承诺牵动人物，做一次替换测试：把那个人换成陌生人，戏还完全一样吗？若情感应有差别，在观众需要理解之前，从原文取一处只有这段关系才成立的日常习惯、共同经历、落空的期待或一直付出的代价，让眼前的动作因此改变。物件相似只提示联系，情分还要让人看懂；一个行为能兼做两件事就不补解释。可以全程无词。withhold 只藏原文要藏的答案，保留当下在乎的理由。纯推理、纯动作按自身因果，不强加关系，不杜撰归属或回忆。
决定、发现、施救及因果反转统一用 evidence_source 指定依据（单项写 {"kind":"action"} 或 {"kind":"line","line_index":1}，多项依据按主次顺序写成数组；line_index 为本拍 lines 从 1 起的局部序号，全局 line_id 由程序生成）。程序提取整条动作或原声。仅 source 逐字摘录小说，禁止同时写 evidence_from，禁止另写 evidence、evidence_sources 或 line_id。跨拍回扣在兑现拍写 "setup_beat":2 或 "setup_beat":[2,4]，按重要性仅列直接依赖的不同前拍号，从1起，各前拍和兑现拍都要写 evidence_source。拍内完成则把先后写在 action，不自引。无回扣省略。比较要能辨认两端和单位，原文只给相对差值就保留差值，不补绝对读数、日期或文件事实。
重建谁先感知、谁没看见、何事同时发生，点名施力、借势、迟疑和后果。并发的公共事件和私视用同一声响或可见变化联系。source 逐字截取本拍事件及主语，截取引语后半句勿另包引号。正文优先于设定，歧义不编造折中。仅冲突拍加 "source_conflict":"两种依据及采用口径"，值为非空字符串；若还需另一句，另在该拍同级加 "conflict_source":"本章唯一可定位的连续原文"。
最后遮住 audience、motive、withhold 和设定，只读动作与台词。不能从表演得出的结论，补回必要声画或撤掉推断。被打断、误解或拒绝的请求若影响下句或笑点，保留能听懂回应的最短原声，写进 lines；纯动作能交代就让动作承接。不能把必须听见的话压成“交谈了一会儿”。
整集不设角色或声纹总数。每句 lines 都必须原声可闻，不能因技术预算删句、换人、用字幕或动唇替声。vocal_bracket 只写说法。声源类别表示剧情身份，现场说话即使镜头看听者仍属 named_character，named_offscreen 仅用于剧情要求不见发声口型的声音。讲述者在场可把一句完整台词留给导演跨镜。配乐入点仅由导演按最终分组编排，编剧不输出 bgm_cue_sheet。
lines 按发声顺序，每句只在起始拍登记一次。讲故事可以延续到听者或回忆画面。明确谁说给谁、现场/画外/器物/广播，具名旧声仍是本人。避免解释性旁白，不发明说话人。长述按自然完整语义预分句，保留打断。若非中文可给 language 英文语言名。
仅单行紧凑JSON {"episode_outline":"全场变化","beats":[{"scene":"内景·厨房·夜","source":"原文短摘","action":"动作与转折","audience":"观众知道什么","evidence_source":{"kind":"action"},"lines":[{"speaker":"角色表名","receiver":"听者或自己","voice_source_type":"named_character|named_offscreen|named_announcer|anonymous_pa|anonymous_radio|crowd_ambience|device_prompt","line":"逐字台词","vocal_bracket":"说法"}]}]}"#;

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
    let writer = format!(
        "{WRITER}\n造型表只供选角，伤势、关系与物件状态须有当前原文或已发生的上下文支持。新增台词前试着拿掉这句话，观众会错过什么，人物又少做了什么？若只复述眼前可见的变化或抢先讲破悬念，留给观众发现。若开口本身是行动，或语气能带出关系、误判、掩饰、反讽和节奏，就让人物开口。对照原作的语气和余味，保住关键原声。反转前后，明确观众原先相信什么、凭什么改变判断。把决定因果的事实写实，未限定的表演留给导演。每拍聚焦一个可见变化，写清谁对谁做什么，必要时交代起点、支撑、受力方向与结果。原文涉及腾手或交接时，沿前一拍核对谁先担住重量、谁才松开，区分人物视点和客观空间，不虚构距离或关系。source 只定位原文，证据只选本拍动作或台词。单句建议约{limit}字内以便自然演绎，不因凑字数拆断完整口语或删改关键原声（严禁含控制符），全片参考时长{}秒（0为随剧情）。{}",
        cfg.target_episode_sec, directives.writer_directives
    );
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
                |v|repair::writer(v,chapter,limit as usize)).await?, None)
        };
        let mut parsed = orig.clone();
        writer_input::prepare(&mut parsed).map_err(AppError::llm)?;
        let rendered = script(&mut parsed, chapter, limit as usize).map_err(AppError::llm)?;
        (orig, prop, parsed, rendered)
    };
    let (images, audios) = (spec.max_images, spec.max_audios);
    let (brief, voices) = briefing::director(&doc, voice_context);
    let director=format!("{brief}\n{}\n全片参考{}秒（0为随剧情），画幅{}，每组目标1.5至{max}秒，请求{min}至{max}秒，每次生成最多{images}张图（接力占一张）、{audios}个不同具名声纹（含画外，重复只算一次），每组重新计算。超限则在自然停顿处分组，连续动作或半句内部不能拆。不得以字幕替换对白。{}",super::staging::PLAN,cfg.target_episode_sec,cfg.aspect_ratio,directives.director_skills);
    let director=format!("{director} 图与声纹合计上限{}。按每个机位入画的主体而非全场清单计图。先把每一句读完，再核算这一组。若接力，场景已占1图，则剩余{}图给不同形态、人物和物件。",spec.max_total_refs,images.saturating_sub(2));
    let timing = performance::brief(&doc) + &causality::sequence::rehearsal(&doc,cfg.screenplay_v2)
        + &outcome::brief(&doc, chapter)
        + &continuity_cues::brief(&doc)
        + &super::visual_review::director_variants(tokens,chapter,roster,styled)
        + &scenes::brief(styled, drama_dir)
        + &viewing::brief(&doc).map_err(AppError::llm)?;
    let mut locked=doc.clone();
    // 未分组前产生的配乐表还没有有效任务号，原稿留档，不能用作导演依据。
    locked.as_object_mut().unwrap().remove("bgm_cue_sheet");
    let stage=direct::Stage{cfg,min,max,spec,styled,cast,drama_dir};
    let plan = match proposal {
        Some(p)=>p,
        None=>repairs.draft(client,&format!("drama_ep{ep:02}"), &director,
            &format!("{context}\n{voices}\n{music_brief}\n锁定剧本 {locked}\n{timing}\n直接填入完整任务。交卷前按机位毫秒复算全片，参考时长非零时先收紧重复过场，保留关键反应、必要停顿与连续动作。每组镜长之和独立受限于 {} 毫秒，最终交付一个 JSON 对象。",max*1000),chapter,16_384,crate::novel::llm::JsonPolicy::Director(director_input::prepare,resume.is_some_and(|r|r.low)),|v|repair::director(&stage,&doc,v))
            .await.map_err(|e|attempt.failure(&original,None,e))?,
    };
    let (mut episode,blueprint)=stage.project(&doc,&plan).map_err(|reason|{
        let candidate=stage.proposal(&doc,&plan);
        let reason=schedule_review::explain(&plan,max,reason);
        attempt.failure(&original,candidate,AppError::llm(reason))
    })?;
    if let Some(source)=blueprint.get("music_source_task") {
        episode["music_source_task"]=source.clone();
    }
    episode["episode_script"] = json!(text);
    episode["screenplay"] = doc;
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
