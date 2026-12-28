//! 通用反例覆盖声桥、局部入画、漏句、预算与终审材料。禁止调用网络或写入项目。
use super::{
    tests::{kitchen, project},
    *,
};
use crate::drama::{
    video_prompt_adapter::resolve_video_model_spec, voice_requirements::VoiceRoster,
};

#[test]
fn distinguish_whole_episode_from_per_task_voice_cost() {
    let spec = resolve_video_model_spec("minimax_h3");
    let cast = json!({"characters":[{"name":"甲","character_id":"char-1"}]});
    let roster = VoiceRoster::new(&json!({}), &cast);
    let named = |name: &str| json!({"speaker":name,"voice_source_type":"named_offscreen"});
    let mut ep = json!({"video_15s_blocks":[
        {"dialogue_lines":[named("甲"),named("乙"),named("丙"),named("甲"),{"speaker":"无线电","voice_source_type":"anonymous_radio"}],
         "referenced_assets":["@drama{char-1#voice/clip-1:甲}"]},
        {"dialogue_lines":[named("丁")]}]});
    assert!(contract::check_budget(&ep, spec, &roster).is_ok());
    let t = &mut ep["video_15s_blocks"][0];
    t["dialogue_lines"]
        .as_array_mut()
        .unwrap()
        .push(named("丁"));
    assert!(contract::check_budget(&ep, spec, &roster)
        .unwrap_err()
        .contains("4/3"));
    let refs: Vec<_> = (0..9).map(|i| format!("@drama{{prop-{i}:物}}")).collect();
    ep["video_15s_blocks"][0] = json!({"referenced_assets":refs,"continuity_mode":"continue_tail"});
    assert!(contract::check_budget(&ep, spec, &roster)
        .unwrap_err()
        .contains("10/9"));
}

#[test]
fn find_missing_voice_at_origin_and_keep_real_text() {
    let (mut doc, mut p) = kitchen();
    for shot in p["tasks"][0]["camera_shots"].as_array_mut().unwrap() {
        shot["voices"] = json!([]);
    }
    let e = project(&doc, p).unwrap_err();
    assert!(e.contains("T01.C1") && e.contains("漏挂对白 1"));
    doc["beats"][0]["lines"][0]["vocal_bracket"] = json!("改为字幕呈现");
    assert!(script(&mut doc, "窗户", 18).is_err());
    let (doc, mut p) = kitchen();
    let frame = "/tasks/0/camera_shots/1/frame";
    for bad in ["人物靠相对时间字幕交代", "音乐急停，切入空镜"] {
        *p.pointer_mut(frame).unwrap() = json!(bad);
        assert!(project(&doc, p.clone()).is_err());
    }
    *p.pointer_mut(frame).unwrap() = json!("无字幕，账本签名可见");
    assert!(project(&doc, p).is_ok());
}

#[test]
fn same_voice_continues_over_a_partial_view() {
    let (doc, mut p) = kitchen();
    let shots = &mut p["tasks"][0]["camera_shots"];
    shots[0]["voices"][0] = json!({"line_id":1,"mode":"sync","through":"，"});
    shots[1]["visible"] = json!(["母亲", "女儿"]);
    shots[1]["frame"] = json!("母亲只露衣袖，女儿仰脸");
    shots[1]["voices"][0]["partial_view"] = json!("母亲只露衣袖");
    let (mut ep, _) = project(&doc, p.clone()).unwrap();
    ep["director_version"] = json!(VERSION);
    let t = &mut ep["video_15s_blocks"][0];
    let v = &t["camera_shots"][1]["voices"][0];
    assert_eq!(v["text"], "他把窗户擦了三遍。");
    assert_eq!(v["speaker_no"], 1);
    let prompt=native::expand(t,"detailed_description: [Shot 1] She talks. [[V1]] [Shot 2] a sleeve. [[V2]] [Shot 3] reaction.\noverall_soundscape: steam".into());
    assert!(prompt.contains("mouth out of view throughout"));
    t["prompt"] = json!(prompt);
    assert!(native::conflicts(&mut ep).is_empty());
    if std::env::var_os("NW_PRINT_TEST_FIXTURE").is_some() {
        println!("PARTIAL_BLOCK={}", ep["video_15s_blocks"][0]);
    }
    for (key, val) in [
        ("partial_view", json!("另一人")),
        ("reveal", json!({})),
        ("mode", json!("sync")),
    ] {
        let mut bad = p.clone();
        bad["tasks"][0]["camera_shots"][1]["voices"][0][key] = val;
        assert!(project(&doc, bad).is_err());
    }
    for rest in [
        "一个人，一个人，另一个人",
        "一个人,另一个人",
        "嗯，我知道了",
    ] {
        assert!(voice::prefix(rest, &json!({"through":"，"})).is_err());
    }
}

#[test]
fn exact_global_labels_only_before_expansion() {
    let (doc, p) = kitchen();
    let (mut ep, _) = project(&doc, p).unwrap();
    ep["director_version"] = json!(VERSION);
    let t = &mut ep["video_15s_blocks"][0];
    for (i, s) in t["camera_shots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        s["shot_id"] = json!(3 + i);
    }
    let raw="detailed_description: [Shot 3] She talks. [[V1]] [Shot 4] a bowl. [[V2]] [Shot 5] reaction.\noverall_soundscape: steam";
    for bad in [
        raw.replace("Shot 4", "Shot 5"),
        raw.replace("She", "At 00:08.400, the camera cuts to her. She"),
        raw.replace("She", "At 3s She"),
        raw.replace("bowl", "cut to bowl"),
        raw.replace("[[V2]]", "[[V1]]"),
    ] {
        assert!(labels::localize(t, &bad).is_none());
    }
    let mut ctx = json!({});
    add_context(t, &mut ctx);
    assert_eq!(ctx["camera_shots"][0]["shot_id"], 1);
    assert_eq!(t["camera_shots"][0]["shot_id"], 3);
    t["prompt"] = json!(native::expand(t, raw.into()));
    assert!(t["prompt"].as_str().unwrap().contains("[Shot 1] She"));
    assert!(native::conflicts(&mut ep).is_empty());
    ep["screenplay"]["source_conflict"] = json!("原文两个时间不同");
    assert!(native::conflicts(&mut ep)[0].contains("原文两个时间"));
}

#[test]
fn critic_receives_performance_first_without_giving_away_the_answer() {
    let mut blocks = vec![
        json!({"block_index":1,"prompt":"summary: 结论\ndetailed_description: 手指停下","beat_context":[{"audience":"解释","motive":"原因","withhold":"悬念"}]}),
    ];
    let first = audience_pass(&json!({"director_version":VERSION}), &mut blocks);
    assert!(first.contains("手指停下") && !first.contains("结论"));
    assert!(blocks[0].to_string().contains("悬念"));
    assert!(blocks[0]["beat_context"][0].get("audience").is_none());
    assert!(blocks[0].get("prompt").is_none());
    assert!(!contract::final_overlay(
        "<d>[English] Subtitles appear.</d>"
    ));
    assert!(contract::final_overlay("A timing overlay appears."));
}

#[test]
fn music_uses_task_ranges_never_camera_indices() {
    let (doc, p) = kitchen();
    let (mut ep, _) = project(&doc, p).unwrap();
    ep["bgm_cue_sheet"] = json!({"cues":[{"block_id":"T01"}]});
    timeline::align(&mut ep).unwrap();
    assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["block_id"], "S01");
    assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["time_range"], "00:00-00:12");
    for bad in ["T01-T02", "T01-S01", "C01", "T00"] {
        ep["bgm_cue_sheet"]["cues"][0]["block_id"] = json!(bad);
        assert!(timeline::align(&mut ep).is_err());
    }
}

#[test]
fn spoken_evidence_can_complete_on_the_listener() {
    let (mut doc, mut p) = kitchen();
    doc["beats"][0]["evidence"] = json!("那晚上，他把窗户");
    script(&mut doc, "窗户", 18).unwrap();
    for i in 0..3 {
        let mut sample = p.clone();
        sample["tasks"][0]["camera_shots"][i]["shows"] = json!([1]);
        assert_eq!(project(&doc, sample).is_ok(), i == 1);
    }
    p["tasks"][0]["camera_shots"][0]["frame"] = json!("收音机里的音乐急停，母亲回头");
    assert!(contract::planning(&doc, &p, true).is_ok());
}
