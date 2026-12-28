//! 离线编剧、导演、提示词及终审契约回归。不读取项目文件，不实例化网络客户端。
use super::*;
use crate::drama::{
    director_plan, episode_verifier, staging, video_prompt_adapter, video_prompt_dialects,
};

pub(super) fn kitchen() -> (Value, Value) {
    let mut doc = json!({"beats":[{"scene":"夜·厨房","source":"窗户","action":"母亲讲往事，女儿又擦了一遍","audience":"她没有回答","withhold":"原因",
      "lines":[{"speaker":"母亲","receiver":"女儿","voice_source_type":"named_character","line":"那晚上，他把窗户擦了三遍。"}]}]});
    let read = script(&mut doc, "他把窗户擦了三遍。", 18).unwrap();
    assert_eq!(read.matches("那晚上").count(), 1);
    let plan = json!({"lighting_color_bible":{"one_line_style_anchor":"暖光"},"tasks":[{
      "scene_type":"dialogue","shot_size":"中景","beat_goal":"听见旧事","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
      "entry_state":{"characters":["母女同框"]},"exit_state":{"characters":["女儿没说话"]},
      "camera_shots":[
         {"frame":"母女同框","purpose":"辨认声源","visible":["母亲","女儿"],"beat_ids":[1],"duration_ms":5500,"voices":[{"line_id":1,"part":"那晚上，","mode":"sync"}]},
         {"frame":"手擦碗沿","purpose":"听者反应","visible":["女儿"],"beat_ids":[1],"duration_ms":5000,"voices":[{"line_id":1,"mode":"offscreen"}]},
         {"frame":"抬眼","purpose":"停顿","visible":["女儿"],"beat_ids":[1],"duration_ms":1500}]
    }]});
    (doc, plan)
}
pub(super) fn project(doc: &Value, plan: Value) -> Result<(Value, Value), String> {
    projection::project(doc, plan, &ScriptCompileConfig::default(), 4, 15)
}

#[test]
fn kitchen_native_roundtrip_and_drift() {
    let (doc, plan) = kitchen();
    let (mut ep, bp) = project(&doc, plan).unwrap();
    ep["director_version"] = json!(VERSION);
    director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    assert_eq!(
        episode_verifier::assign_dynamic_clip_timings(&mut ep, 1, 4, 15),
        12.
    );
    let blocks = ep["video_15s_blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 1);
    let ctx = staging::with_openings(blocks, 0, json!({}));
    assert_eq!(ctx["beat_context"][0]["withhold"], "原因");
    assert_eq!(ctx["camera_shots"][1]["voices"][0]["mode"], "offscreen");
    assert_eq!(blocks[0]["dialogue_lines"].as_array().unwrap().len(), 1);
    assert_eq!(blocks[0]["camera_cut_points"], json!([5.5, 10.5]));
    let spec = video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    let raw="subject_definitions: <Subject 1> is @drama{char-001:母亲}. <Subject 2> is @drama{char-002:女儿}.\nsummary: A memory.\nretention_analysis: Warm lamp.\ndetailed_description: [Shot 1] <Subject 1> stirs. [[V1]] [Shot 2] the bowl. [[V2]] [Shot 3] a glance from <Subject 2>.\noverall_soundscape: Hiss.\nnon_diegetic_music: N/A";
    let p = native::expand(
        &blocks[0],
        video_prompt_dialects::sanitize_dialect_prompt(raw, spec),
    );
    assert_eq!(p.matches("<scenetrans>").count(), 2);
    let b = &mut ep["video_15s_blocks"][0];
    b["prompt"] = json!(p);
    video_prompt_adapter::enforce_video_block_limits(b, spec);
    director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    assert!(
        native::conflicts(&mut ep).is_empty(),
        "{:?}",
        ep["director_checks"]
    );
    let cast = json!({"characters":[{"name":"母亲","character_id":"char-001","local_reference_audio":{"rel_path":"drama/voices/stub.wav"}}]});
    let assets = json!({"character_sheets":[{"name":"母亲","asset_id":"char-001"},{"name":"女儿","asset_id":"char-002"}]});
    crate::drama::shotlist_postprocess::bind_block_voice_tokens(
        &mut ep["video_15s_blocks"][0],
        &cast,
        spec,
    );
    let report = episode_verifier::sync_and_verify_episode_refs(
        &mut ep,
        std::path::Path::new("tests/nonexistent_screenplay_project"),
        &assets,
        &cast,
        spec,
    );
    assert_eq!(report["technical_render_ready"], false);
    assert_eq!(report["director_issues"], json!([]));
    assert_eq!(ep["director_checks"]["passed"], true);
    if std::env::var_os("NW_PRINT_TEST_FIXTURE").is_some() {
        println!("SYNTHETIC_BLOCK={}", ep["video_15s_blocks"][0]);
    }
    for bad in [
        p.replace("05.500", "05.000"),
        p.replace("(S1)", "(S2)"),
        p.replace("三遍", "四遍"),
        p.replace("the bowl.", "the bowl. <d>Yes</d>"),
        p.replace("<scenetrans>", ""),
    ] {
        ep["video_15s_blocks"][0]["prompt"] = json!(bad);
        assert!(!native::conflicts(&mut ep).is_empty());
    }
    assert!(guard_revisions(&ep, &json!({}), &[json!({"camera_cut_points":[]})]).is_err());
    assert!(guard_revisions(&ep, &json!({}), &[json!({"prompt":"text"})]).is_ok());
    assert!(guard_revisions(&json!({}), &json!({}), &[json!({"camera_cut_points":[]})]).is_ok());
}

#[test]
fn no_cut_inside_forced_motion_or_half_line() {
    let (doc, plan) = kitchen();
    let mut p = plan.clone();
    p["tasks"][0]["physical_events"] = json!([{"event_id":"lift","start_sec":4,"end_sec":6,"camera_cut_policy":"avoid_during_action"}]);
    assert!(project(&doc, p.clone()).unwrap_err().contains("中途"));
    p["tasks"][0]["physical_events"][0]["end_sec"] = json!(5.5);
    assert!(project(&doc, p).is_ok());
    for (path, val) in [
        ("/tasks/0/camera_shots/0/visible", json!(["女儿"])),
        ("/tasks/0/camera_shots/1/voices", json!([])),
        ("/tasks/0/camera_shots/0/voices/0/part", json!("别的")),
        ("/tasks/0/camera_shots/1/voices/0/mode", json!("sync")),
        ("/tasks/0/camera_shots/2/duration_ms", json!(9000)),
        ("/tasks/0/camera_shots/2/beat_ids", json!([2])),
    ] {
        let mut p = plan.clone();
        *p.pointer_mut(path).unwrap() = val;
        assert!(project(&doc, p).is_err(), "{path}");
    }
    let mut p = plan;
    p["tasks"][0]["camera_shots"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    assert!(project(&doc, p).unwrap_err().contains("半句"));
}

#[test]
fn silent_long_take_then_short_independent_insert() {
    let (mut doc, mut plan) = kitchen();
    doc["beats"][0]["lines"] = json!([]);
    let b = json!({"scene":"塔","source":"针","action":"指针倒转","pov":"仅她所见","audience":"方向反常"});
    doc["beats"].as_array_mut().unwrap().push(b);
    assert!(script(&mut doc, "窗户", 18).is_err());
    script(&mut doc, "窗户与针", 18).unwrap();
    let mut task = plan["tasks"][0].clone();
    task["camera_shots"] =
        json!([{"duration_ms":12000,"frame":"注视","purpose":"等待","beat_ids":[1],"visible":[]}]);
    plan["tasks"][0] = task.clone();
    task["camera_shots"][0]["duration_ms"] = json!(2000);
    task["camera_shots"][0]["beat_ids"] = json!([1, 2]);
    plan["tasks"].as_array_mut().unwrap().push(task);
    plan["bgm_cue_sheet"] = json!({"cues":[{"block_id":"S02"}]});
    let (mut ep, bp) = project(&doc, plan).unwrap();
    timeline::align(&mut ep).unwrap();
    director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    assert_eq!(
        episode_verifier::assign_dynamic_clip_timings(&mut ep, 1, 4, 15),
        14.
    );
    assert_eq!(
        ep["bgm_cue_sheet"]["cues"][0]["block_keys"],
        json!(["shot-ep01-02"])
    );
    assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["time_range"], "00:12-00:14");
    let b = &ep["video_15s_blocks"][1];
    assert_eq!(b["camera_shots"][0]["episode_start_ms"], 12000);
    assert_eq!(b["generation_duration_sec"], 4);
    assert_eq!(b["trim_hint"]["policy"], "keep_head");
    assert_eq!(b["beat_context"][1]["pov"], "仅她所见");
    assert_eq!(b["source_blueprint_index"], 2);
    assert_eq!(b["dialogue_lines"], json!([]));
    assert_eq!(b["camera_cut_points"], json!([]));
}

#[test]
fn reuse_and_version_guards() {
    let mut eps =
        vec![json!({"episode_num":1,"compile_status":"completed","video_15s_blocks":[{}]})];
    assert!(reuse(&eps, 1, "key", true).is_err());
    eps[0]["director_version"] = json!(VERSION);
    stamp(&mut eps[0], "key".into());
    assert!(reuse(&eps, 1, "key", true).unwrap().is_some());
    assert!(reuse(&eps, 1, "other", true).is_err());
    eps[0]["episode_script"] = json!("修改");
    assert!(reuse(&eps, 1, "key", true).is_err());
    let mut cfg = ScriptCompileConfig::default();
    assert!(!cfg.screenplay_first);
    cfg.screenplay_first = true;
    cfg.dialogue_mode = "silent_post_dub".into();
    assert!(validate_config(&cfg).is_err());
}

#[test]
fn offscreen_memory_is_audio_only_and_stays_named() {
    let (mut doc, mut plan) = kitchen();
    doc["beats"][0]["lines"][0]["voice_source_type"] = json!("named_offscreen");
    doc["beats"][0]["lines"][0]["speaker"] = json!("长辈");
    plan["tasks"][0]["camera_shots"] = json!([{"duration_ms":6000,"beat_ids":[1],"visible":["听者"],"purpose":"下定决心","frame":"撕下告示","voices":[{"line_id":1,"mode":"memory"}]}]);
    let (mut ep, _) = project(&doc, plan).unwrap();
    let block = &mut ep["video_15s_blocks"][0];
    block["prompt"] = json!(native::expand(
        block,
        "detailed_description: [Shot 1] A notice tears. [[V1]]\noverall_soundscape: Paper.".into()
    ));
    let cast = json!({"characters":[{"name":"长辈","character_id":"char-007","local_reference_audio":{"rel_path":"drama/voices/test.wav"}}]});
    crate::drama::shotlist_postprocess::bind_block_voice_tokens(
        block,
        &cast,
        video_prompt_adapter::resolve_video_model_spec("minimax_h3"),
    );
    assert!(block["prompt"]
        .as_str()
        .unwrap()
        .contains("remembered voice only"));
    assert!(block["prompt"].as_str().unwrap().contains("char-007#voice"));
    assert!(!block["prompt"]
        .as_str()
        .unwrap()
        .contains("@drama{char-007:"));
}

#[test]
fn normalizer_preserves_review_and_manual_edits_invalidate_it() {
    let (doc, plan) = kitchen();
    let (mut ep, bp) = project(&doc, plan).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["episode_script"] = json!("厨房");
    ep["compile_status"] = json!("completed");
    ep["episode_num"] = json!(1);
    director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    episode_verifier::assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    stamp(&mut ep, "key".into());
    let mut pack =
        crate::drama::normalizer::normalize_drama_pack(Some(json!({"episodes":[ep]}))).unwrap();
    pack["episodes"][0]["video_15s_blocks"][0]["target_duration_sec"] = json!(12);
    let saved = pack["episodes"].as_array_mut().unwrap();
    assert!(reuse(saved, 1, "key", true).unwrap().is_some());
    saved[0]["episode_script"] = json!("剧本改动");
    invalidate_edits(&mut saved[0]);
    assert_eq!(saved[0]["director_review_required"], true);
}

#[test]
fn native_timing_recognizes_multiline_text_only_and_ignores_speech() {
    let p="integrated_multimodal_description: [Shot 1] <d>cut to a tower</d>\n[Shot 2] At 00:02.500, the camera cuts down over her shoulder.\n[Shot 3] At 00:10.500, the camera cuts to a bowl.\noverall_soundscape: Steam.";
    let m = crate::drama::prompt_metrics::compute_prompt_metrics(p, "minimax_h3", 12);
    assert_eq!(m.prompt_cut_times, vec![2.5, 10.5]);
    assert_eq!(m.prompt_explicit_cut_count, 2);
    assert_eq!(m.unique_action_segments, 0);
}

#[test]
fn edit_invalidates_only_relay_descendants() {
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[
        {"row_id":"a","prompt":"old"},{"row_id":"b","continuity_mode":"independent"},
        {"row_id":"c","continuity_mode":"continue_tail","relay_from_block_key":"a"},
        {"row_id":"d","continuity_mode":"continue_tail","relay_from_block_key":"c"}]});
    stamp(&mut ep, "key".into());
    ep["video_15s_blocks"][0]["prompt"] = json!("new");
    invalidate_edits(&mut ep);
    assert_eq!(ep["director_review_required"], false);
    assert_eq!(ep["director_review_tasks"], json!(["a", "c", "d"]));
}

#[test]
fn author_intent_is_part_of_episode_context_and_reuse_key() {
    let cast = "本集客串仅一次";
    assert_eq!(with_intent(&json!({}), cast.into()), cast);
    assert_eq!(with_intent(&json!({"creative_intent":" "}), String::new()), "");
    let bible = json!({"creative_intent":"只听见风声，不出现旁白"});
    let context = with_intent(&bible, cast.into());
    assert!(context.contains(cast) && context.contains("只听见风声"));
    let cfg = ScriptCompileConfig::default();
    let root = std::path::Path::new("tests/nonexistent_screenplay_project");
    let key = |hint| input_key(&cfg, hint, &[], &[], root, root);
    assert_ne!(key(&context), key(cast));
    let mut ep = json!({"episode_num":1,"video_15s_blocks":[{}]});
    stamp(&mut ep, key(&context));
    assert!(reuse(&[ep], 1, &key(cast), false).is_err());
}
