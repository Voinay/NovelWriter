//! 编译链离线反例，覆盖证据、时钟、引用、声源和最终交付预算。
use super::{
    tests::{kitchen, project},
    *,
};
use crate::drama::{
    scene_state_guard::detect_categories, video_prompt_adapter as adapter, visual_review as visual,
};

#[test]
fn paragraph_boundaries_keep_exact_original_offsets() {
    let (source, span) = review::locate("😀回头。\r\n\n走了。", "回头。走了。").unwrap();
    assert_eq!(source, "回头。\r\n\n走了。");
    assert_eq!(span, json!([2, 11]));
    assert!(review::locate("回头。\n走了。回头。\n走了。", "回头。走了。").is_none());
    assert!(review::locate("回头。没说话。走了。", "回头。走了。").is_none());
    assert!(review::locate("a\nb", "ab").is_none());
    let mut doc = json!({"beats":[{"scene":"街道","source":"回头。","action":"回头。","audience":"察觉异样","evidence_from":"action"}]});
    script(&mut doc, "回头。", 18).unwrap();
    assert_eq!(doc["beats"][0]["evidence"], "回头。");
}
#[test]
fn negate_only_the_local_event_list() {
    for t in [
        "未发生桥面坍塌或封桥。",
        "无已完成的封桥或桁架坍塌；路面完好。",
        "尚未发生建筑烧毁和道路封闭",
    ] {
        assert!(detect_categories(t).is_empty(), "{t}")
    }
    for t in [
        "未发生封桥，但建筑已坍塌",
        "未封桥，楼板塌落",
        "未见伤亡，桁架坍塌",
    ] {
        assert!(detect_categories(t).contains("collapse"), "{t}")
    }
    assert!(detect_categories("桥未发生坍塌但已封桥").contains("closure"));
}
#[test]
fn costumes_do_not_write_the_story_or_renumber_cards() {
    let cards = json!({"character_sheets":[{"name":"客人","asset_id":"char-001","outfit_variants":[{"variant_name":"常服","outfit_prompt":"纱布缠手"},{"variant_name":"晚装","outfit_prompt":"银灰礼服"}]},{"name":"店长","asset_id":"char-002"}]});
    let all = crate::drama::shotlist_postprocess::collect_visual_asset_tokens(&cards);
    let filtered = visual::chapter_tokens(all.clone(), &cards, "客人进来，店长受伤。", true);
    assert!(!visual::writer_tokens(&filtered).contains("晚装"));
    let variants = visual::director_variants(&filtered, "客人进来。", None, &cards);
    assert!(!variants.contains("纱布") && variants.contains("char-001__outfit-02"));
    assert_eq!(
        visual::chapter_tokens(all.clone(), &cards, "客人手上缠着纱布。", true),
        all
    );
    assert_eq!(visual::chapter_tokens(all.clone(), &cards, "", false), all);
}
#[test]
fn unique_mapping_only_and_no_retiming_inside_actions() {
    let beats = [json!({"evidence":"甲"})];
    let mut tasks = [json!({"camera_shots":[{"beat_ids":[1]}]})];
    scheduling::locate(&beats, &mut tasks);
    assert_eq!(tasks[0]["camera_shots"][0]["shows"], json!([1]));
    let mut t = json!({"continuity_mode":"continue_tail","opening_frame_mode":"motion_continuous"});
    assert!(scheduling::relay(&mut t, 1).is_err());
    scheduling::relay(&mut t, 2).unwrap();
    assert_eq!(t["opening_frame_mode"], "relay_tail");
    t["relay_from_block_index"] = json!(2);
    assert!(scheduling::relay(&mut t, 2).is_err());
    let (doc, mut plan) = kitchen();
    plan["tasks"][0]["camera_shots"][2]["duration_ms"] = json!(1300);
    let (ep, _) = project(&doc, plan.clone()).unwrap();
    let b = &ep["video_15s_blocks"][0];
    assert_eq!(b["camera_cut_points"], json!([5.5, 10.5]));
    assert_eq!(b["final_hold_ms"], 200);
    plan["tasks"][0]["physical_events"] =
        json!([{"event_id":"throw","start_sec":10.5,"end_sec":11.8}]);
    assert!(project(&doc, plan).is_err());
}
#[test]
fn sparse_edits_preserve_the_other_shots_and_voice_bridge() {
    let (doc, plan) = kitchen();
    let (mut ep, _) = project(&doc, plan).unwrap();
    let b = &mut ep["video_15s_blocks"][0];
    let raw="retention_analysis: [[V1]] @drama{char-1#voice/ref:母亲}\ndetailed_description: [Shot 1] She stirs. [[V1]] [Shot 2] the bowl. [[V2]] [Shot 3] her eyes.\noverall_soundscape: wind.\nnon_diegetic_music: N/A";
    let original = native::expand(b, raw.into());
    b["prompt"] = json!(original);
    native::check(b).unwrap();
    let row = edits::materialize(
        b,
        &json!({"shot_edits":[{"shot":2,"body":"the spoon stops. [[V2]]"}]}),
    )
    .unwrap();
    assert_eq!(
        row["prompt"],
        original.replace("the bowl.", "the spoon stops.")
    );
    b["prompt"] = row["prompt"].clone();
    native::check(b).unwrap();
    for bad in [
        json!([{"shot":2,"body":"the spoon stops."}]),
        json!([{"shot":4,"body":"missing"}]),
        json!([{"shot":1,"body":"A"},{"shot":1,"body":"B"}]),
        json!([{"shot":2,"body":"[[V1]]"}]),
    ] {
        assert!(edits::materialize(b, &json!({"shot_edits":bad})).is_err())
    }
    for (stamp, passes) in [("05.500", true), ("05.400", false)] {
        let alias = original.replace("05.500, the camera cuts to", &format!("{stamp}, cut to"));
        b["prompt"] = edits::materialize(b, &json!({"prompt":alias})).unwrap()["prompt"].clone();
        assert_eq!(native::check(b).is_ok(), passes);
    }
}
#[test]
fn never_truncate_or_publish_oversize() {
    let spec = adapter::resolve_video_model_spec("minimax_h3");
    let p = format!(
        "detailed_description: [Shot 1] {}\noverall_soundscape: wind.\nnon_diegetic_music: N/A",
        "长".repeat(spec.max_prompt_chars)
    );
    let mut b = json!({"prompt":p,"camera_shots":[{"start_ms":0}],"camera_cut_points":[],"director_version":VERSION});
    adapter::enforce_video_block_limits(&mut b, spec);
    assert!(b["prompt"].as_str().unwrap().ends_with("N/A"));
    let mut ep = json!({"director_version":VERSION,"video_15s_blocks":[b]});
    assert_eq!(adapter::length_gaps(&ep, spec).len(), 1);
    ep["video_15s_blocks"][0]["prompt"] =
        json!("detailed_description: [Shot 1] Wind.\noverall_soundscape: wind.");
    let before = ep["video_15s_blocks"].clone();
    let row = json!({"block_index":1,"needs_rewrite":true,"prompt":p});
    assert_eq!(
        revisions::apply(
            &mut ep,
            &json!({}),
            &[row],
            &json!({}),
            &json!({}),
            &[],
            spec
        )
        .unwrap(),
        0
    );
    assert_eq!(ep["video_15s_blocks"], before);
    assert_eq!(
        ep["screenplay_review"]["revisions"]["rejected"][0]["prompt"],
        p
    );
    assert!(!native::conflicts(&mut ep).is_empty());
}

#[test]
fn scoped_shots_roundtrip_without_hidden_cuts_or_voice_moves() {
    let (doc, plan) = kitchen();
    let (mut ep, _) = project(&doc, plan).unwrap();
    let b = &mut ep["video_15s_blocks"][0];
    let raw = "subject_definitions: <Subject 1> is @drama{char-001:母亲}.\nsummary: Memory.\nretention_analysis: <Subject 1> (appears in [Shot 1]): partially_preserved - identity.\ndetailed_description: [Shot 1] <Subject 1> speaks. [[V1]][Shot 2] At 00:05.500, the camera cuts to a cup. [[V2]]\n[Shot 3] a glance.\noverall_soundscape: Steam.\nnon_diegetic_music: N/A";
    b["prompt"] = json!(native::expand(b, raw.into()));
    let spec = adapter::resolve_video_model_spec("minimax_h3");
    reference::complete(b, spec);
    native::check(b).unwrap();
    let p = b["prompt"].as_str().unwrap().to_owned();
    assert_eq!(p.lines().filter(|l| l.starts_with("[Shot ")).count(), 3);
    assert_eq!(p.matches("<scenetrans>").count(), 2);
    assert_eq!(p.matches("[reference generation]").count(), 1);
    let m = crate::drama::prompt_metrics::compute_prompt_metrics(&p, spec.id, 12);
    assert_eq!(m.prompt_cut_times, vec![5.5, 10.5]);
    assert_eq!(m.camera_cut_count, 2);
    assert!(m.section_tokens["detailed_description"].as_u64().unwrap() > 20);
    reference::complete(b, spec);
    assert_eq!(b["prompt"], p);
    assert!(reference::check(&p.replace("appears in [Shot 1]", "appears in [Shot 4]")).is_err());
    for bad in [
        raw.replace("05.500", "04.400"),
        raw.replace("[[V1]]", "[[V2]]"),
    ] {
        b["prompt"] = json!(native::expand(b, bad));
        assert!(native::check(b).is_err());
    }
}

#[test]
fn variants_keep_source_review_and_do_not_resign_edits() {
    let (doc, plan) = kitchen();
    let (mut ep, _) = project(&doc, plan).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["video_15s_blocks"][0]["row_id"] = json!("A");
    stamp(&mut ep, "original".into());
    let original = ep.clone();
    ep["video_15s_blocks"][0]["prompt_variants"] = json!({"happywan":"本镜同框"});
    refresh_variants(&mut ep, &original);
    invalidate_edits(&mut ep);
    assert_eq!(ep["director_review_tasks"], json!([]));
    let saved = ep.clone();
    ep["video_15s_blocks"][0]["prompt"] = json!("手工改稿");
    refresh_variants(&mut ep, &saved);
    invalidate_edits(&mut ep);
    assert_eq!(ep["director_review_tasks"], json!(["A"]));
    let stale = ep.clone();
    ep["video_15s_blocks"][0]["prompt_variants"]["seedance_2_0"] = json!("新版本");
    refresh_variants(&mut ep, &stale);
    invalidate_edits(&mut ep);
    assert_eq!(ep["director_review_tasks"], json!(["A"]));
}
