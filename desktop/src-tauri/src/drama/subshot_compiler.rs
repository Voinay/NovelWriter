//! Pass-2B 扁平动态时长镜头分批编译器（每批 4 镜，防截断 + 6 类可行性约束 + 主动施动者）。
//!
//! 职责：
//! 1. 为 `video_15s_blocks` 中每一个独立动态时长镜头（2s~15s）分批生成目标视频模型原生方言提示词；
//! 2. 导演版沿用已锁定时长与摄影机位，按观看理由选择表演细节；
//! 3. 对 `continue_tail` 镜头自动预留 1 个尾帧接力图槽位（`max_images - 1`），且严禁重复上游已完成动作；
//! 4. 任何批次失败均如实记录进 `SubshotCompileReport.failed_batches`，绝不静默吞错。

use serde_json::{json, Value};

pub(super) mod delivery;
use crate::drama::video_prompt_adapter::VideoModelSpec;
use crate::novel::llm::LLMClient;
use crate::response::AppResult;

/// Pass-2B 镜头分批编译执行报告（不静默吞错）。
#[derive(Debug, Default)]
pub struct SubshotCompileReport {
    pub expected_blocks: usize,
    pub completed_blocks: usize,
    pub failed_batches: Vec<String>,
}

fn batch_item(blocks: &[Value], i: usize, hint: Value) -> Value {
    super::staging::with_openings(blocks, i, build_pass2b_block_item(i, &blocks[i], hint))
}

fn build_pass2b_block_item(bi: usize, b: &Value, load_note: Value) -> Value {
    let mut item = super::director_payload::task(bi, b);
    if load_note.as_object().is_some_and(|o| !o.is_empty()) {
        item["local_plan_load_hint"] = load_note;
    }
    item
}

/// 分批编译整集扁平动态时长镜头的视频提示词（每批 4 镜，零 JSON 截断）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn compile_episode_shots_in_batches(
    client: &LLMClient,
    repairs: &mut super::screenplay::repair::Budget, chapter_text: &str,
    ep_num: u32,
    ep: &mut Value,
    director_plan: Option<&Value>,
    styled_assets: &Value,
    voice_cast: &Value,
    obj_speakers: &[String],
    asset_tokens: &[String],
    voice_tokens: &[String],
    model_directive: &str,
    translator_skills: &str,
    spec: VideoModelSpec,
    aspect_ratio: &str,
    no_sub_no_bgm_lock: bool,
    dialogue_mode: &str,
) -> AppResult<SubshotCompileReport> {
    let lighting_anchor = director_plan
        .and_then(|p| p.pointer("/lighting_color_bible/one_line_style_anchor"))
        .and_then(Value::as_str)
        .unwrap_or("沿用本场已确定的材质、画风和光源");

    let blocks = ep["video_15s_blocks"].as_array().map(Vec::as_slice).unwrap_or_default();
    let total = blocks.len();
    let mut report = SubshotCompileReport { expected_blocks: total, ..Default::default() };
    if total == 0 {
        return Ok(report);
    }

    let bgm_tail = if no_sub_no_bgm_lock {
        if spec.id == "minimax_h3" { "non_diegetic_music: N/A" } else { "无背景音乐，无字幕，无水印。" }
    } else {
        "无字幕，无水印。"
    };
    let voice_sec = if voice_tokens.is_empty() { "无".to_string() } else { voice_tokens.join(", ") };
    let relay_cap = spec.max_images.saturating_sub(1);
    let indices: Vec<usize> = (0..total).collect();

    // 按重排后的全体任务重算，避免把蓝图父镜的接力编号和负载带给拆分子镜。
    let local = super::prompt_load_guard::assess_blocks(
        blocks, spec.max_images, spec.max_audios, spec.max_total_refs,
    );
    for (batch_idx, chunk) in indices.chunks(4).enumerate() {
        let mut batch_items: Vec<Value> = Vec::new();
        if let Some(blks) = ep.get("video_15s_blocks").and_then(Value::as_array) {
            for &bi in chunk {
                let b = &blks[bi];
                let src = b["source_blueprint_index"].as_u64().unwrap_or((bi+1) as u64);
                let split = blks.iter().filter(|other| other["source_blueprint_index"].as_u64()==Some(src)).count()>1;
                let load_note = local["blocks"].as_array()
                    .and_then(|arr| arr.iter().find(|it| it["block_index"].as_u64()==Some((bi+1) as u64)))
                    .cloned().unwrap_or_else(|| if split {
                        super::production_guards::assess_task_overload(b, spec.max_images, spec.max_audios, spec.max_total_refs)
                    } else { json!({}) });
                batch_items.push(super::reference_review::add_budget(b, batch_item(blks, bi, load_note), spec));
            }
        }

        let voice_sec = super::screenplay::briefing::batch_voices(ep, &batch_items, &voice_sec);
        let rules = crate::drama::continuity::PROMPT_RULES;
        let staging = super::staging::DIRECTION;
        let is_v2 = ep["director_version"] == super::screenplay::VERSION_V2 && spec.id == "minimax_h3";
        let sys = if super::screenplay::is_supported_version(&ep["director_version"]) {
            let clock = super::director_payload::CLOCK;
            if is_v2 {
                format!("你是全题材分镜提示词编译器（Pass-2B v2）。按已锁导演稿输出结构化逐镜表达，由程序唯一拼装最终 H3 文本。\n{clock}\n{rules}\n{staging}\n接力任务预留首槽，最多 {relay_cap} 张视觉参考。结合本组 lighting 与光色基调 {lighting_anchor}。\n{}{translator_skills}", super::screenplay::h3_assembler::PASS2B_V2_SCHEMA)
            } else {
                format!(r#"你是全题材分镜提示词编译器（Pass-2B）。按已锁导演稿拍成一段段可见可听的表演，镜头和表演节奏由本场决定。
{clock}
{rules}
{staging}
接力任务预留首槽，最多 {relay_cap} 张视觉参考。接住已发生的结果，画外动机不塞进画面。结合本组 lighting 与光色基调 {lighting_anchor}。按需要保留 active_gear_states 的持有与状态，核对 local_plan_load_hint。把内部说明留在账本，画面只写可执行的行动与观察。一次性事件不得重演。
{model_directive}
输出单个 JSON 对象 {{"blocks":[{{"block_index":1,"referenced_assets":["@drama{{...}}"],"prompt":"..."}}]}}，逐项使用输入的 block_index，不返回时钟。"#)
            }
        } else { format!(
            "{rules}\n{staging}\n你是全题材动态时长分镜提示词编译器（Pass-2B）。为下列扁平独立视频镜头编译可直接送入 **{}**（画幅 `{aspect_ratio}`，对白模式 `{dialogue_mode}`）的原生方言 `prompt`。\n\
【硬性编译规则】：\n\
1. **内部导演信息与外部提示词分离 + 7 要素因果保护**：`entry_state/exit_state/local_plan_load_hint` 等属内部校核，**严禁原样抄入外部提示词**；事件只演一次，切镜后和受力变化时可简短确认仍在维持的接触；关键受险对象、危险来源、主动干预、接触方式、成败结果与选择代价**绝不可弱化成无主被动句或模糊地点词**；若标 `offscreen_entity_ids` 仅作画外动机，不机械塞图。\n\
2. **开场衔接区分（`opening_frame_mode`）**：`relay_tail`（`continue_tail` 镜头）视觉参考图严格 ≤ `{relay_cap}` 个（预留 1 号尾帧槽），正文必须顺接上一镜真实尾帧姿态并完成必要过渡动作，禁跳过过渡瞬移至中段；`in_medias_res` 独立镜直接切入运动中段并注明场景图仅作环境参考；仅 `establishing_empty` 使用空场起幅。\n\
3. **物理事件切镜保护（`physical_events`）与三态切点**：若标 `avoid_during_action`，预警切镜仅描写“运动前张力”（如松动/晃动/抬头发现），一旦开始运动则在单一连贯镜头内演完至终态；允许方向连续的 `allow_match_cut` 匹配剪辑；反应镜头放事件前或结束后。`camera_cut_points: []` 表示导演已确认单镜无切（一镜到底），勿擅自加切镜词。未给切点时按正文明确返回本任务内部实际剪辑的递增秒数，确认一镜到底写 []，任务首尾、动作阶段与运镜不算切镜。\n\
4. **意图驱动的运动设计（`motion_designs`）与空间可达（`spatial_interactions`）**：忠实还原角色 `intent`、`agency`、`emotional_motivation`、`speed_profile` 与自然 `follow_through`（区分主动放弃、迟疑、虚弱与意外错过，严禁套用统一动作模板）；确保前后方位、移动方向、高低位置与接触距离逻辑自洽；非常规物理运动通过轨迹、速度差、倾角与环境交互体现，避免凭空编造易字面僵硬化的发光绳/光柱。\n\
5. **活跃装备同步 + 槽位预算 + 声音来源**：若提供 `active_gear_states`，确保其 `prop_id` 挂入 `referenced_assets` 并在画面中匹配其 `holder/attachment/physical_state/condition`；严守 `local_plan_load_hint` 槽位预算（`continue_tail` 预留 1 槽），非必需变身镜避免同角色双形态并挂；匿名公共广播/群声/设备提示音在 `dialogue_lines` 标 `voice_source_type`（保留台词/扩音质感/无口型）；结合光色圣经 `{lighting_anchor}` 差异化写景别运镜；将负面禁令转译为正向可见画面；`trim_hint.policy == \"keep_tail\"` 把关键反应放后半段；末尾锁：`{bgm_tail}`。\n\
6. 严格遵守下方目标模型方言规范：\n{model_directive}\n\
严格输出单个 JSON Object：\n\
{{\"blocks\": [{{\"block_index\": 1, \"referenced_assets\": [\"@drama{{...}}\"], \"camera_cut_points\": [number], \"prompt\": str}}]}}",
            spec.display_name
        ) };

        let discovery = super::screenplay::briefing::discovery::translate(ep, &mut batch_items);
        let cast_hint = super::visual_review::cast_hint(&batch_items, styled_assets);
        let spatial = super::staging::visual::blocking_brief(director_plan, &batch_items);
        let user = format!(
            "{cast_hint}{spatial}【可用视觉 `@drama` 胶囊】：{}\n【可用音色 `@drama` 胶囊】：{voice_sec}\n\n【本批待编译镜头（共 {} 镜）】：\n{}",
            super::screenplay::scenes::tokens(asset_tokens,&batch_items),
            batch_items.len(),
            serde_json::to_string(&batch_items).unwrap_or_default()
        );

        let sys = sys + super::screenplay::native::instructions(ep,false) + discovery;
        let sys = format!("{sys}\n每任务交付预算 {} 字符（含声音、引用、切点模板），勿复读造型及状态说明，保留关键表演、因果、声画与段尾。",spec.max_prompt_chars);
        let checker: fn(&mut Value) -> Result<(), String> = if is_v2 && repairs.enabled() {
            super::screenplay::repair::translation_input
        } else if is_v2 {
            super::screenplay::v2_guard::validate_v2_batch_response
        } else {
            super::output_rows::prompts
        };
        let mut res = match repairs.draft(client, &format!("drama_ep{ep_num:02}_shots_b{}", batch_idx + 1),
            &sys, &user, chapter_text, 9000, crate::novel::llm::JsonPolicy::Checked(checker),
            |v|super::screenplay::repair::translator(v, ep["video_15s_blocks"].as_array()?, chunk, asset_tokens, voice_tokens))
            .await
        {
            Ok(v) => v,
            Err(e) => {
                report.failed_batches.push(format!("Batch {} 失败: {}", batch_idx + 1, e.message));
                continue;
            }
        };
        if is_v2 {
            if let Err(reason) = super::screenplay::v2_guard::validate_v2_batch_response(&mut res) {
                report.failed_batches.push(format!("Batch {} v2 校验失败: {reason}",batch_idx+1));
                continue;
            }
            let snap = ep["video_15s_blocks"].as_array().cloned().unwrap_or_default();
            match super::screenplay::v2_guard::assemble_v2_batch(&snap, chunk, &res, asset_tokens, voice_tokens) {
                Ok(assembled_rows) => {
                    if let Some(ep_blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
                        for (i, clean_row, prompt) in assembled_rows {
                            if let Some(target_blk) = ep_blks.get_mut(i) {
                                if delivery::apply(target_blk, &clean_row, &prompt, voice_cast, obj_speakers, spec) {
                                    report.completed_blocks += 1;
                                }
                            }
                        }
                    }
                }
                Err(errs) => {
                    report.failed_batches.push(format!("Batch {} v2 严格核验失败: {}", batch_idx + 1, errs.join("；")));
                }
            }
            continue;
        }

        let rows = match super::output_rows::ordered(&res, &batch_items, spec.id == "minimax_h3", 25) {
            Ok(rows) => rows,
            Err(e) => { report.failed_batches.push(format!("Batch {} 失败: {e}",batch_idx+1)); continue; }
        };
        if let Some(ep_blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
            for (&i,(ob,p)) in chunk.iter().zip(rows) {
                if let Some(target_blk) = ep_blks.get_mut(i) {
                    if delivery::apply(target_blk,ob,p,voice_cast,obj_speakers,spec) {
                        report.completed_blocks += 1;
                    }
                }
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_skeleton_restores_plan_before_prompt_and_keeps_split_local() {
        use crate::drama::{
            continuity::audit, director_plan::lint_and_enrich_episode_blocks,
            episode_verifier::assign_dynamic_clip_timings,
        };
        let plan = json!({"block_blueprints":[
            {"block_index":1,"must_keep_beats":["拉开门","递出信封"],
             "entry_state":{"characters":["访客在门外"]},"exit_state":{"completed_events":["信封已递出"]},
             "physical_events":[{"event_id":"open","start_sec":0,"end_sec":3,"camera_cut_policy":"avoid_during_action"}]},
            {"block_index":2,"continuity_mode":"continue_tail","relay_from_block_index":1,
             "target_duration_sec":6,"generation_duration_sec":6,
             "exit_state":{"completed_events":["信封已递出","访客离开"]},
             "physical_events":[{"event_id":"leave","start_sec":1,"end_sec":5,"camera_cut_policy":"avoid_during_action"}],
             "motion_designs":[{"intent":"主动离开"}],"spatial_interactions":[{"actor_node":"door","target_node":"street"}],
             "must_keep_beats":["转身离开"],"gear_states":[{"prop_id":"prop-017","holder":"收件人","visibility":"visible"}]},
            {"block_index":3,"entry_state":{"environment_damage":["楼梯断裂"]},
             "exit_state":{"characters":["访客停步"]},"target_duration_sec":2,"generation_duration_sec":4}
        ]});
        let mut ep = json!({"episode_num":1,"video_15s_blocks":[
            {"source_blueprint_index":1,"target_duration_sec":4,"source_beat_indices":[1],"source_gear_indices":[],
             "entry_state":{"characters":["访客在门外"]},"exit_state":{"completed_events":["门已开"]},
             "physical_events":[{"event_id":"open","start_sec":0,"end_sec":3,"camera_cut_policy":"avoid_during_action"}]},
            {"source_blueprint_index":1,"target_duration_sec":4,"source_beat_indices":[2],"source_gear_indices":[],
             "entry_state":{"completed_events":["门已开"]},"exit_state":{"completed_events":["信封已递出"]},"physical_events":[]},
            {"source_blueprint_index":2,"beat_summary":"访客转身离开"},
            {"source_blueprint_index":3,"beat_summary":"停在断阶前"}
        ]});
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
        let blocks = &ep["video_15s_blocks"];
        let source = &plan["block_blueprints"][1];
        let second = build_pass2b_block_item(1, &blocks[1], json!({}));
        assert!(second.get("physical_events").is_none());
        assert_eq!(second["must_keep_beats"], json!(["递出信封"]));
        let item = build_pass2b_block_item(2, &blocks[2], json!({}));
        assert_eq!(item["relay_from_block_key"], blocks[1]["row_id"]);
        assert_eq!(item["entry_state"], blocks[1]["exit_state"]);
        for k in [
            "exit_state",
            "physical_events",
            "motion_designs",
            "spatial_interactions",
            "must_keep_beats",
        ] {
            assert_eq!(item[k], source[k], "{k}");
        }
        assert_eq!(item["active_gear_states"][0]["prop_id"], "prop-017");
        let independent = build_pass2b_block_item(3, &blocks[3], json!({}));
        assert_eq!(
            independent["entry_state"],
            plan["block_blueprints"][2]["entry_state"]
        );
        assert_eq!(
            independent["exit_state"],
            plan["block_blueprints"][2]["exit_state"]
        );
        assert!(audit(&ep).is_empty(), "{:?}", audit(&ep));
        // 终审明确修订的局部结果不能在第二次补全时被原蓝图覆盖。
        let revised = json!({"completed_events":["访客离开并关门"]});
        ep["video_15s_blocks"][2]["exit_state"] = revised.clone();
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        assert_eq!(ep["video_15s_blocks"][2]["exit_state"], revised);
        ep["video_15s_blocks"][1]
            .as_object_mut()
            .unwrap()
            .remove("exit_state");
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        assert!(audit(&ep)
            .iter()
            .any(|issue| issue["kind"] == "invalid_storyboard_state"
                && issue["field"] == "exit_state"));
    }

    #[test]
    fn test_pass2b_preserves_empty_cut_points_and_offscreen_ids() {
        let blk_zero = json!({
            "camera_cut_points": [],
            "offscreen_entity_ids": ["char-005"],
            "physical_events": []
        });
        let item_zero = build_pass2b_block_item(0, &blk_zero, json!({}));
        assert_eq!(item_zero.get("camera_cut_points"), Some(&json!([])));
        assert_eq!(item_zero.get("offscreen_entity_ids"), Some(&json!(["char-005"])));
        assert!(item_zero.get("physical_events").is_none());

        let blk_unk = json!({"beat_summary": "test"});
        let item_unk = build_pass2b_block_item(1, &blk_unk, json!({}));
        assert!(item_unk.get("camera_cut_points").is_none());
        assert!(item_unk.get("offscreen_entity_ids").is_none());
    }

    #[test]
    fn staging_tests_relay_context_across_batches() {
        let blocks = json!([{}, {}, {}, {"row_id":"original","source_blueprint_index":2},
           {"relay_from_block_key":"original","continuity_mode":"continue_tail",
            "entry_state":{"characters":["访客握门把"],"completed_events":["事件历史"]},
            "camera":"平视侧面","prompt":"不要复述下镜正文"}]);
        let item = batch_item(blocks.as_array().unwrap(), 3, json!({}));
        let target = &item["relay_openings"][0];
        assert_eq!(target["block_index"],5);
        assert_eq!(target["characters"][0],"访客握门把");
        assert_eq!(target["camera"],"平视侧面");
        assert!(!target.to_string().contains("事件历史"));
        assert!(target.get("prompt").is_none());
    }
}

// 分镜只补齐未决的局部切点，绝不覆盖上游声明，也不从动作时间段推导切镜。
fn record_local_cuts(block: &mut Value, response: &Value) {
    if !block["camera_cut_points"].is_null() { return; }
    let Some(points) = response["camera_cut_points"].as_array() else { return };
    let Some(duration) = block["generation_duration_sec"].as_f64() else { return };
    let mut last = 0.0;
    for point in points {
        let Some(t) = point.as_f64() else { return };
        if t <= last || t >= duration { return; }
        last = t;
    }
    block["camera_cut_points"] = Value::Array(points.clone());
}

#[cfg(test)]
#[test]
fn only_explicit_valid_local_cuts_resolve_unknown() {
    let mut b = json!({"generation_duration_sec":6});
    for v in [
        json!(null),
        json!([-1]),
        json!([6]),
        json!([3, 1]),
        json!([2, 2]),
        json!(["4"]),
    ] {
        record_local_cuts(&mut b, &json!({"camera_cut_points":v}));
        assert!(b.get("camera_cut_points").is_none());
    }
    record_local_cuts(&mut b, &json!({"camera_cut_points":[]}));
    assert_eq!(b["camera_cut_points"], json!([]));
    record_local_cuts(&mut b, &json!({"camera_cut_points":[2]}));
    assert_eq!(b["camera_cut_points"], json!([]));
    b["camera_cut_points"] = Value::Null;
    record_local_cuts(&mut b, &json!({"camera_cut_points":[1.5,5]}));
    assert_eq!(b["camera_cut_points"], json!([1.5, 5]));
}
